use super::{child, connect, list, normalize, Cli, FtpStream};
use crate::{emit, rom::junk};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Item {
    local: PathBuf,
    remote: String,
    size: u64,
}
#[derive(Default)]
struct Plan {
    files: Vec<Item>,
    dirs: Vec<String>,
    skipped: usize,
}

impl Plan {
    fn add_local(&mut self, src: &Path, parent: &str) -> Result<()> {
        let name = src
            .file_name()
            .and_then(|s| s.to_str())
            .context("无效的文件名")?;
        let meta = src.symlink_metadata()?;
        if junk(name) || meta.is_symlink() {
            self.skipped += 1;
            return Ok(());
        }
        let remote = normalize(&child(parent, name))?;
        if meta.is_file() {
            ensure!(meta.len() < 1 << 32, "{name} 超过 4 GiB，FAT32 卡无法写入");
            self.files.push(Item {
                local: src.into(),
                remote,
                size: meta.len(),
            });
        } else if meta.is_dir() {
            self.dirs.push(remote.clone());
            let mut entries = fs::read_dir(src)?.collect::<std::io::Result<Vec<_>>>()?;
            entries.sort_by_key(|e| (e.path().is_dir(), e.file_name()));
            for entry in entries {
                self.add_local(&entry.path(), &remote)?;
            }
        }
        Ok(())
    }
    fn add_remote(&mut self, f: &mut FtpStream, src: &str, dir: &Path, depth: u32) -> Result<()> {
        ensure!(depth < 128, "目录过深");
        if dir.try_exists()? {
            ensure!(dir.symlink_metadata()?.is_dir(), "目标目录不可用")
        } else {
            fs::create_dir_all(dir)?
        }
        for e in list(f, src)? {
            let name = e["name"].as_str().unwrap();
            let remote = child(src, name);
            let local = dir.join(name);
            if e["is_dir"] == true {
                self.add_remote(f, &remote, &local, depth + 1)?
            } else {
                self.files.push(Item {
                    remote,
                    local,
                    size: e["size"].as_u64().unwrap(),
                });
            }
        }
        Ok(())
    }
    fn total(&self) -> u64 {
        self.files.iter().map(|i| i.size).sum()
    }
}

struct Progress {
    start: Instant,
    last: Option<Instant>,
    sent: u64,
    total: u64,
    count: usize,
}
impl Progress {
    fn new(plan: &Plan) -> Self {
        Self {
            start: Instant::now(),
            last: None,
            sent: 0,
            total: plan.total(),
            count: plan.files.len(),
        }
    }
    fn copy(
        &mut self,
        mut input: impl Read,
        mut output: impl Write,
        item: &Item,
        index: usize,
    ) -> Result<u64> {
        let before = self.sent;
        let mut buf = vec![0; 131072];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            self.sent += n as u64;
            if self.sent >= self.total
                || self
                    .last
                    .is_none_or(|last| last.elapsed() >= Duration::from_millis(120))
            {
                self.last = Some(Instant::now());
                let pct = if self.total == 0 {
                    100.0
                } else {
                    (self.sent as f64 * 1000.0 / self.total as f64).round() / 10.0
                };
                let speed =
                    self.sent as f64 / 1048576.0 / self.start.elapsed().as_secs_f64().max(0.001);
                emit(
                    &json!({"event":"progress","file":item.remote.rsplit('/').next(),"index":index+1,"total_files":self.count,"pct":pct.min(100.0),"speed_mibs":(speed*100.0).round()/100.0}),
                )?;
            }
        }
        Ok(self.sent - before)
    }
}

pub fn upload(cli: &Cli, remote_dir: &str, paths: &[PathBuf]) -> Result<Value> {
    let root = normalize(remote_dir)?;
    let mut plan = Plan::default();
    for path in paths {
        plan.add_local(path, &root)?;
    }
    ensure!(
        !plan.files.is_empty() || !plan.dirs.is_empty(),
        "没有可上传的有效文件或文件夹"
    );
    emit(
        &json!({"event":"start","total_files":plan.files.len(),"total_bytes":plan.total(),"skipped":plan.skipped}),
    )?;
    let mut f = connect(cli, 20)?;
    super::ensure_dir(&mut f, &root)?;
    for dir in &plan.dirs {
        if f.mkdir(dir).is_err() {
            f.cwd(dir)?;
        }
    }
    let mut progress = Progress::new(&plan);
    for (idx, item) in plan.files.iter().enumerate() {
        let file = File::open(&item.local)?;
        ensure!(file.metadata()?.len() == item.size, "上传文件大小已变化");
        let mut stream = f.put_with_stream(&item.remote)?;
        let n = progress.copy(file.take(item.size), &mut stream, item, idx)?;
        f.finalize_put_stream(stream)?;
        ensure!(n == item.size, "上传文件大小已变化");
    }
    Ok(json!({"ok":true,"event":"done","uploaded":plan.files.len(),"total_bytes":progress.sent}))
}

pub fn download(cli: &Cli, remote: &str, local: &Path, dir: bool) -> Result<Value> {
    let remote = normalize(remote)?;
    let name = if remote == "/" {
        ensure!(dir, "下载根目录需指定 --dir");
        "sd_root"
    } else {
        remote.rsplit('/').next().unwrap()
    };
    let local = std::path::absolute(local)?;
    ensure!(!local.is_symlink(), "目标不能是符号链接");
    let mut f = connect(cli, 20)?;
    let mut plan = Plan::default();
    let dest = if local.is_dir() {
        local.join(name)
    } else {
        local
    };
    let mut size_known = true;
    if dir {
        plan.add_remote(&mut f, &remote, &dest, 0)?
    } else {
        let size = f.size(&remote).ok();
        size_known = size.is_some();
        plan.files.push(Item {
            remote,
            local: dest.clone(),
            size: size.unwrap_or(0) as u64,
        });
    }
    emit(&json!({"event":"start","total_files":plan.files.len(),"total_bytes":plan.total()}))?;
    let mut progress = Progress::new(&plan);
    for (idx, item) in plan.files.iter().enumerate() {
        let parent = item.local.parent().context("下载路径无效")?;
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut stream = f.retr_as_stream(&item.remote)?;
        let n = progress.copy(&mut stream, &mut temp, item, idx)?;
        f.finalize_retr_stream(stream)?;
        ensure!(!size_known || item.size == n, "下载长度不符");
        // The save panel already confirms replacement. Keep the old file
        // intact until a complete transfer and positive FTP reply arrive.
        ensure!(!item.local.is_symlink(), "目标文件不能是符号链接");
        temp.persist(&item.local)?;
    }
    Ok(
        json!({"ok":true,"event":"done","downloaded":plan.files.len(),"local_path":dest,"total_bytes":progress.sent}),
    )
}

fn mod_children(dir: &Path) -> Result<Vec<PathBuf>> {
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "本地目录不存在：{}",
        dir.display()
    );
    let mut entries = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.retain(|p| !junk(&p.file_name().unwrap().to_string_lossy()) && !p.is_symlink());
    Ok(entries)
}
pub fn upload_mod(cli: &Cli, tid: &str, dir: &Path) -> Result<Value> {
    let tid = tid.trim().to_ascii_lowercase();
    ensure!(
        tid.len() == 16 && tid.bytes().all(|b| b.is_ascii_hexdigit()),
        "Title ID 必须是 16 位十六进制（收到：{tid}）"
    );
    let mut base = dir.to_path_buf();
    let mut entries = mod_children(&base)?;
    if let [only] = entries.as_slice() {
        let name = only
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        if only.is_dir() && (name == tid || name == "contents") {
            base = only.clone();
            entries = mod_children(&base)?;
        }
    }
    let mut root = format!("/kaihen/contents/{tid}");
    if !entries.iter().any(|p| {
        matches!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "romfs" | "exefs" | "cheats"
        )
    }) {
        root.push_str("/romfs");
    }
    let mut plan = Plan::default();
    for entry in fs::read_dir(&base)? {
        plan.add_local(&entry?.path(), &root)?;
    }
    ensure!(!plan.files.is_empty(), "目录内没有可上传的有效文件");
    for item in &plan.files {
        let rel = item.local.strip_prefix(&base)?.to_string_lossy();
        ensure!(
            rel.is_ascii(),
            "Mod 内包含非 ASCII 路径，Switch 2 无法识别：{rel}"
        );
    }
    let total = plan.total();
    let count = plan.files.len();
    emit(
        &json!({"event":"start","remote_root":root,"total_files":count,"total_bytes":total,"skipped_junk":plan.skipped}),
    )?;
    let mut f = connect(cli, 15)?;
    super::ensure_dir(&mut f, &root)?;
    for dir in &plan.dirs {
        if f.mkdir(dir).is_err() {
            f.cwd(dir)?;
        }
    }
    let mut sent = 0;
    for (idx, item) in plan.files.iter().enumerate() {
        let file = File::open(&item.local)?;
        ensure!(file.metadata()?.len() == item.size, "上传文件大小已变化");
        let written = f.put_file(&item.remote, &mut file.take(item.size))?;
        let size = f.size(&item.remote)? as u64;
        ensure!(
            written == item.size && size == item.size,
            "校验失败 {}: local={} remote={size}",
            item.remote,
            item.size
        );
        sent += size;
        let pct = (sent as f64 * 1000.0 / total.max(1) as f64).round() / 10.0;
        emit(
            &json!({"event":"progress","index":idx+1,"total_files":count,"file":item.remote.rsplit('/').next(),"sent":sent,"total":total,"pct":pct}),
        )?;
    }
    Ok(
        json!({"event":"done","ok":true,"uploaded":count,"skipped_junk":plan.skipped,"remote_root":root}),
    )
}
