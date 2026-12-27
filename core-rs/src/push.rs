pub(crate) mod mtp;
pub(crate) mod usb;

use crate::{cli::Cli, emit, ftp, rom::Inspector};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

const NSP_DIR: &str = "/switch/seedswap/nsp";

#[derive(Serialize)]
struct Item {
    local: PathBuf,
    remote: String,
    size: u64,
}
impl Item {
    fn open(&self) -> Result<File> {
        let f = File::open(&self.local)?;
        let metadata = f.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() == self.size,
            "文件大小已变化：{}",
            self.remote
        );
        Ok(f)
    }
}
struct Queue {
    items: Vec<Item>,
    total: u64,
}
impl Queue {
    fn prepare(cli: &Cli, storage: &str, force: bool, paths: &[PathBuf]) -> Result<Self> {
        let inspector = Inspector::new(cli);
        let mut queue = vec![];
        let mut total = 0u64;
        let mut bad = vec![];
        for path in paths {
            let info = inspector.inspect(path)?;
            if info["status"] == "error" {
                bad.push(format!(
                    "{}: {}",
                    info["filename"].as_str().unwrap_or_default(),
                    info["verdict"].as_str().unwrap_or_default()
                ));
            }
            let local = PathBuf::from(info["path"].as_str().context("无效文件路径")?);
            let remote = info["recommended_name"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let size = info["size"].as_u64().context("文件长度无效")?;
            total = total.checked_add(size).context("文件总长度溢出")?;
            let order = (info["push_rank"].as_u64(), info["primary_version"].as_u64());
            queue.push((
                order,
                Item {
                    local,
                    remote,
                    size,
                },
            ));
        }
        ensure!(
            force || bad.is_empty(),
            "体检拦截了 {} 个高风险包（如需强推请勾选强制模式）：{}",
            bad.len(),
            bad.join("; ")
        );
        queue.sort_by_key(|(rank, _)| *rank);
        let items: Vec<_> = queue.into_iter().map(|(_, item)| item).collect();
        for item in &items {
            let name = &item.remote;
            ensure!(
                !name.is_empty()
                    && !name.contains(['/', '\\', '\r', '\n', '\0'])
                    && name != "."
                    && name != "..",
                "无法生成规范文件名"
            );
            ensure!(name.is_ascii(), "规范文件名包含非 ASCII 字符：{name}");
            if matches!(storage, "ftp_nsp" | "mtp_nsp") {
                ensure!(item.size < 1 << 32, "{name} 超过 4 GiB，FAT32 卡无法写入");
            }
            item.open()?;
        }
        Ok(Self { items, total })
    }

    fn start(&self, target: &str, free: u64) -> Result<()> {
        emit(
            &json!({"event":"start","target":target,"free_bytes":free,"total_files":self.items.len(),
                     "total_bytes":self.total,"queue":self.items}),
        )
    }
    fn file_start(&self, index: usize, item: &Item) -> Result<()> {
        emit(
            &json!({"event":"file_start","index":index+1,"total":self.items.len(),"file":item.remote,"size":item.size}),
        )
    }
}

fn round1(n: f64) -> f64 {
    (n * 10.0).round_ties_even() / 10.0
}
struct Meter<'a> {
    item: &'a Item,
    start: Instant,
    last: Instant,
    sent: u64,
}
impl<'a> Meter<'a> {
    fn new(item: &'a Item) -> Self {
        let now = Instant::now();
        Self {
            item,
            start: now,
            last: now,
            sent: 0,
        }
    }
    fn advance(&mut self, len: usize) -> Result<()> {
        self.sent += len as u64;
        if self.last.elapsed() >= Duration::from_millis(400) || self.sent == self.item.size {
            let elapsed = self.start.elapsed().as_secs_f64().max(1e-6);
            self.last = Instant::now();
            emit(
                &json!({"event":"progress","file":self.item.remote,"sent":self.sent,
                "total":self.item.size,"pct":round1(self.sent as f64*100.0/self.item.size.max(1) as f64),
                "speed_mibs":round1(self.sent as f64/1048576.0/elapsed),"elapsed":round1(elapsed)}),
            )?;
        }
        Ok(())
    }
    fn waiting(&self) -> Result<()> {
        ensure!(self.sent == self.item.size, "发送长度不符");
        emit(&json!({"event":"waiting_ok","file":self.item.remote}))
    }
    fn finish(self) -> Result<()> {
        let elapsed = self.start.elapsed().as_secs_f64().max(1e-6);
        emit(
            &json!({"event":"file_done","file":self.item.remote,"size":self.item.size,
            "elapsed":round1(elapsed),"avg_mibs":round1(self.item.size as f64/1048576.0/elapsed)}),
        )
    }
}

fn send_ftp(cli: &Cli, queue: &Queue) -> Result<()> {
    let mut f = ftp::connect(cli, 15)?;
    ftp::ensure_dir(&mut f, NSP_DIR)?;
    queue.start(
        &format!("无线 FTP ({}:{}) → {NSP_DIR}/", cli.ip, cli.port),
        0,
    )?;
    let mut buf = vec![0; 262144];
    for (index, item) in queue.items.iter().enumerate() {
        let mut input = item.open()?;
        queue.file_start(index, item)?;
        let path = ftp::child(NSP_DIR, &item.remote);
        let mut meter = Meter::new(item);
        let mut output = f.put_with_stream(&path)?;
        while meter.sent < item.size {
            let count = (item.size - meter.sent).min(buf.len() as u64) as usize;
            input.read_exact(&mut buf[..count])?;
            output.write_all(&buf[..count])?;
            meter.advance(count)?;
        }
        f.finalize_put_stream(output)?;
        meter.waiting()?;
        let size = f.size(&path)? as u64;
        ensure!(size==item.size,"FTP 写入大小不一致 ({})：本地 {} B，远端 {size} B（若使用 FAT32 卡且文件 ≥4 GiB，请改用 SeedSwap USB 直推机身）",item.remote,item.size);
        meter.finish()?;
    }
    let _ = f.quit();
    Ok(())
}

pub fn run(cli: &Cli, storage: &str, force: bool, paths: &[PathBuf]) -> Result<Value> {
    let queue = Queue::prepare(cli, storage, force, paths)?;
    if storage == "ftp_nsp" {
        send_ftp(cli, &queue)?;
    } else {
        let mut session = mtp::Session::open(usb::Device::open()?)?;
        session.send(storage, &queue)?;
    }
    Ok(json!({"event":"done","ok":true,"count":queue.items.len()}))
}
