use super::{Item, Meter, Queue, NSP_DIR};
use anyhow::{ensure, Context, Result};
use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};

const OPEN: u16 = 0x1002;
const CLOSE: u16 = 0x1003;
const STORAGE_IDS: u16 = 0x1004;
const STORAGE_INFO: u16 = 0x1005;
const HANDLES: u16 = 0x1007;
const OBJECT_INFO: u16 = 0x1008;
const GET_OBJECT: u16 = 0x1009;
const GET_THUMB: u16 = 0x100a;
const SEND_INFO: u16 = 0x100c;
const SEND_OBJECT: u16 = 0x100d;
const GET_PROP_VALUE: u16 = 0x9803;
const SEND_PROPERTIES: u16 = 0x9808;
const OK: u16 = 0x2001;
pub(crate) const FOLDER: u16 = 0x3001;
pub(crate) const ROOT: u32 = u32::MAX;
const CHUNK: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) trait Link {
    fn packet_size(&self) -> usize;
    fn send(&mut self, data: &[u8], timeout: Duration) -> Result<()>;
    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>>;
}

fn le<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    data.get(at..at + N)
        .context("MTP 数据包过短")?
        .try_into()
        .context("MTP 字段长度错误")
}
fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(le(data, at)?))
}
fn array(data: &[u8]) -> Result<Vec<u32>> {
    let n = u32_at(data, 0)? as usize;
    ensure!(n <= (data.len() - 4) / 4, "MTP 列表长度无效");
    (0..n).map(|i| u32_at(data, i * 4 + 4)).collect()
}
fn words(params: &[u32]) -> Vec<u8> {
    params.iter().flat_map(|p| p.to_le_bytes()).collect()
}
fn string(s: &str) -> Result<Vec<u8>> {
    let units: Vec<_> = s.encode_utf16().chain([0]).collect();
    let mut data = vec![u8::try_from(units.len()).context("MTP 文件名过长")?];
    data.extend(units.iter().flat_map(|n| n.to_le_bytes()));
    Ok(data)
}
fn read_string_next(data: &[u8], at: usize) -> Result<(String, usize)> {
    let len = *data.get(at).context("MTP 字符串缺失")? as usize;
    let end = at + 1 + len * 2;
    let bytes = data.get(at + 1..end).context("MTP 字符串不完整")?;
    let units = bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|v| *v != 0)
        .collect::<Vec<_>>();
    Ok((String::from_utf16_lossy(&units), end))
}
fn read_string(data: &[u8], at: usize) -> Result<String> {
    Ok(read_string_next(data, at)?.0)
}

fn header(kind: u16, code: u16, tx: u32, size: u64) -> [u8; 12] {
    let length = size.saturating_add(12).min(u32::MAX as u64) as u32;
    let mut bytes = [0; 12];
    bytes[..4].copy_from_slice(&length.to_le_bytes());
    bytes[4..6].copy_from_slice(&kind.to_le_bytes());
    bytes[6..8].copy_from_slice(&code.to_le_bytes());
    bytes[8..].copy_from_slice(&tx.to_le_bytes());
    bytes
}
fn packet(kind: u16, code: u16, tx: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = header(kind, code, tx, data.len() as u64).to_vec();
    bytes.extend_from_slice(data);
    bytes
}

struct Frame {
    kind: u16,
    code: u16,
    payload: Vec<u8>,
}
struct Reply {
    code: u16,
    data: Vec<u8>,
    params: Vec<u8>,
}
#[derive(Clone, Debug)]
pub(crate) struct Storage {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) free: u64,
    pub(crate) access_cap: u16,
}
impl Storage {
    pub(crate) fn deletable(&self) -> bool {
        self.access_cap == 0 || self.access_cap == 2
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ObjectInfo {
    pub(crate) format: u16,
    pub(crate) size: u64,
    pub(crate) thumb_size: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) name: String,
    pub(crate) capture_date: String,
}
impl ObjectInfo {
    pub(crate) fn is_dir(&self) -> bool {
        self.format == FOLDER
    }
}

pub(crate) struct Session<L: Link> {
    link: L,
    next: u32,
    open: bool,
    pending: Vec<u8>,
}
impl<L: Link> Session<L> {
    pub(crate) fn open(link: L) -> Result<Self> {
        let mut session = Self {
            link,
            next: 0,
            open: false,
            pending: vec![],
        };
        let reply = session.command(OPEN, &[1], None)?;
        ensure!(
            matches!(reply.code, OK | 0x201e),
            "OpenSession 失败: 0x{:04x}",
            reply.code
        );
        session.open = true;
        Ok(session)
    }

    fn send_command(&mut self, op: u16, args: &[u32], timeout: Duration) -> Result<u32> {
        let tx = self.next;
        self.next = self.next.wrapping_add(1);
        self.link.send(&packet(1, op, tx, &words(args)), timeout)?;
        Ok(tx)
    }

    // A USB transfer can end in the middle of a container or contain the
    // following response. Only consume bytes covered by the current length.
    fn frame(&mut self, tx: u32, timeout: Duration) -> Result<Frame> {
        let started = Instant::now();
        loop {
            if self.pending.len() >= 12 {
                let len = u32_at(&self.pending, 0)? as usize;
                ensure!(
                    (12..=32 * 1024 * 1024).contains(&len),
                    "MTP 响应长度无效：{len}"
                );
                if self.pending.len() >= len {
                    let kind = u16::from_le_bytes(le(&self.pending, 4)?);
                    let code = u16::from_le_bytes(le(&self.pending, 6)?);
                    ensure!(u32_at(&self.pending, 8)? == tx, "MTP 事务编号不匹配");
                    let payload = self.pending[12..len].to_vec();
                    self.pending.drain(..len);
                    return Ok(Frame {
                        kind,
                        code,
                        payload,
                    });
                }
            }
            let remaining = timeout
                .checked_sub(started.elapsed())
                .context("MTP 响应超时")?;
            let bytes = self.link.receive(remaining)?;
            self.pending.extend_from_slice(&bytes);
        }
    }
    fn command(&mut self, op: u16, args: &[u32], send: Option<&[u8]>) -> Result<Reply> {
        let timeout = if op == CLOSE {
            Duration::from_secs(3)
        } else {
            TIMEOUT
        };
        let tx = self.send_command(op, args, timeout)?;
        if let Some(bytes) = send {
            self.link.send(&packet(2, op, tx, bytes), timeout)?;
        }
        let mut frame = self.frame(tx, timeout)?;
        let mut data = vec![];
        if frame.kind == 2 {
            ensure!(frame.code == op, "MTP 数据操作码不匹配");
            data = frame.payload;
            frame = self.frame(tx, timeout)?;
        }
        ensure!(
            frame.kind == 3,
            "MTP 异常响应 type={} code=0x{:04x}",
            frame.kind,
            frame.code
        );
        Ok(Reply {
            code: frame.code,
            data,
            params: frame.payload,
        })
    }

    pub(crate) fn storages(&mut self) -> Result<Vec<Storage>> {
        let ids = self.command(STORAGE_IDS, &[], None)?;
        if ids.code != OK || ids.data.is_empty() {
            return Ok(vec![]);
        }
        let mut result = vec![];
        for id in array(&ids.data)? {
            let reply = self.command(STORAGE_INFO, &[id], None)?;
            if reply.code != OK || reply.data.len() < 27 {
                continue;
            }
            let access_cap = u16::from_le_bytes(le(&reply.data, 4)?);
            let free = u64::from_le_bytes(le(&reply.data, 14)?);
            let name = read_string(&reply.data, 26)?;
            result.push(Storage {
                id,
                name,
                free,
                access_cap,
            });
        }
        Ok(result)
    }

    pub(crate) fn handles(&mut self, storage: u32, parent: u32) -> Result<Vec<u32>> {
        let reply = self.command(HANDLES, &[storage, 0, parent], None)?;
        if reply.code != OK || reply.data.is_empty() {
            return Ok(vec![]);
        }
        array(&reply.data)
    }

    pub(crate) fn object_info(&mut self, handle: u32) -> Result<Option<ObjectInfo>> {
        let reply = self.command(OBJECT_INFO, &[handle], None)?;
        if reply.code != OK || reply.data.len() < 53 {
            return Ok(None);
        }
        let format = u16::from_le_bytes(le(&reply.data, 4)?);
        let size32 = u32_at(&reply.data, 8)?;
        let thumb_size = u32_at(&reply.data, 14)?;
        let width = u32_at(&reply.data, 26)?;
        let height = u32_at(&reply.data, 30)?;
        let (name, next_pos) = read_string_next(&reply.data, 52)?;
        let capture_date = read_string(&reply.data, next_pos).unwrap_or_default();
        let size = if size32 == u32::MAX {
            self.object_size_u64(handle)?.unwrap_or(size32 as u64)
        } else {
            size32 as u64
        };
        Ok(Some(ObjectInfo {
            format,
            size,
            thumb_size,
            width,
            height,
            name,
            capture_date,
        }))
    }

    fn object_size_u64(&mut self, handle: u32) -> Result<Option<u64>> {
        let reply = self.command(GET_PROP_VALUE, &[handle, 0xdc04], None)?;
        if reply.code == OK && reply.data.len() >= 8 {
            Ok(Some(u64::from_le_bytes(le(&reply.data, 0)?)))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn get_thumb(&mut self, handle: u32) -> Result<Option<Vec<u8>>> {
        let reply = self.command(GET_THUMB, &[handle], None)?;
        if reply.code == OK && !reply.data.is_empty() {
            Ok(Some(reply.data))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn get_object<W, F>(
        &mut self,
        handle: u32,
        expected_size: u64,
        out: &mut W,
        mut on_progress: F,
    ) -> Result<u64>
    where
        W: Write,
        F: FnMut(u64) -> Result<()>,
    {
        let tx = self.send_command(GET_OBJECT, &[handle], TIMEOUT)?;
        let read_timeout = Duration::from_secs(60);
        let started = Instant::now();
        while self.pending.len() < 12 {
            let remaining = read_timeout
                .checked_sub(started.elapsed())
                .context("MTP 读取对象超时")?;
            let bytes = self.link.receive(remaining)?;
            self.pending.extend_from_slice(&bytes);
        }
        let container_len = u32_at(&self.pending, 0)?;
        let kind = u16::from_le_bytes(le(&self.pending, 4)?);
        let code = u16::from_le_bytes(le(&self.pending, 6)?);
        ensure!(u32_at(&self.pending, 8)? == tx, "MTP 事务编号不匹配");

        if kind == 3 {
            let len = container_len as usize;
            while self.pending.len() < len {
                let bytes = self.link.receive(TIMEOUT)?;
                self.pending.extend_from_slice(&bytes);
            }
            self.pending.drain(..len);
            anyhow::bail!("MTP 读取对象失败: 0x{code:04x}");
        }
        ensure!(kind == 2 && code == GET_OBJECT, "MTP 对象数据头异常");

        let payload_len = if container_len == u32::MAX {
            expected_size
        } else {
            ensure!(container_len >= 12, "MTP 对象长度无效：{container_len}");
            (container_len - 12) as u64
        };

        self.pending.drain(..12);
        let mut received = 0u64;
        while received < payload_len {
            if self.pending.is_empty() {
                let bytes = self.link.receive(Duration::from_secs(120))?;
                ensure!(!bytes.is_empty(), "MTP 读取对象意外中断");
                self.pending.extend_from_slice(&bytes);
            }
            let take = (payload_len - received).min(self.pending.len() as u64) as usize;
            out.write_all(&self.pending[..take])?;
            self.pending.drain(..take);
            received += take as u64;
            on_progress(received)?;
        }

        let ack = self.frame(tx, Duration::from_secs(60))?;
        ensure!(
            ack.kind == 3 && ack.code == OK,
            "MTP 读取对象确认失败: 0x{:04x}",
            ack.code
        );
        Ok(received)
    }

    pub(crate) fn resolve_path(
        &mut self,
        storage: u32,
        path: &str,
    ) -> Result<Option<(u32, ObjectInfo)>> {
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return Ok(None);
        }
        let mut parent = ROOT;
        let mut current: Option<(u32, ObjectInfo)> = None;
        for (idx, part) in parts.iter().enumerate() {
            let is_last = idx + 1 == parts.len();
            let mut found = None;
            for handle in self.handles(storage, parent)? {
                if let Some(info) = self.object_info(handle)? {
                    if info.name.eq_ignore_ascii_case(part) && (is_last || info.is_dir()) {
                        found = Some((handle, info));
                        break;
                    }
                }
            }
            let Some((h, info)) = found else {
                return Ok(None);
            };
            parent = h;
            current = Some((h, info));
        }
        Ok(current)
    }

    fn folder(&mut self, storage: u32, parent: u32, name: &str) -> Result<u32> {
        let children = self.command(HANDLES, &[storage, 0, parent], None)?;
        if children.code == OK && !children.data.is_empty() {
            for handle in array(&children.data)? {
                let child = self.command(OBJECT_INFO, &[handle], None)?;
                if child.code == OK
                    && u16::from_le_bytes(le(&child.data, 4)?) == FOLDER
                    && read_string(&child.data, 52)?.eq_ignore_ascii_case(name)
                {
                    return Ok(handle);
                }
            }
        }
        let mut data = vec![0; 52];
        data[..4].copy_from_slice(&storage.to_le_bytes());
        data[4..6].copy_from_slice(&FOLDER.to_le_bytes());
        data[38..42].copy_from_slice(&parent.to_le_bytes());
        data[42..44].copy_from_slice(&1u16.to_le_bytes());
        data.extend(string(name)?);
        data.extend([0; 3]);
        let reply = self.command(SEND_INFO, &[storage, parent], Some(&data))?;
        ensure!(
            reply.code == OK && reply.params.len() >= 12,
            "MTP 创建目录 {name} 失败: 0x{:04x}",
            reply.code
        );
        u32_at(&reply.params, 8)
    }

    fn send_file(&mut self, storage: u32, parent: u32, item: &Item) -> Result<()> {
        let mut file = item.open()?;
        let mut properties = words(&[1, 0, 0xffff_dc07]);
        properties.extend(string(&item.remote)?);
        let params = [
            storage,
            parent,
            0x3000,
            (item.size >> 32) as u32,
            item.size as u32,
        ];
        let reply = self.command(SEND_PROPERTIES, &params, Some(&properties))?;
        ensure!(
            reply.code == OK,
            "SendObjectPropList 被拒绝 ({}): 0x{:04x}",
            item.remote,
            reply.code
        );
        let tx = self.send_command(SEND_OBJECT, &[], Duration::from_secs(60))?;
        let mut buf = vec![0; CHUNK];
        buf[..12].copy_from_slice(&header(2, SEND_OBJECT, tx, item.size));
        let mut meter = Meter::new(item);
        let mut prefix = 12;
        loop {
            let n = (item.size - meter.sent).min((CHUNK - prefix) as u64) as usize;
            file.read_exact(&mut buf[prefix..prefix + n])?;
            self.link
                .send(&buf[..prefix + n], Duration::from_secs(180))?;
            meter.advance(n)?;
            if meter.sent == item.size {
                break;
            }
            prefix = 0;
        }
        if (12 + item.size).is_multiple_of(self.link.packet_size() as u64) {
            self.link.send(&[], TIMEOUT)?;
        }
        meter.waiting()?;
        let ack = self.frame(tx, Duration::from_secs(300))?;
        ensure!(
            ack.kind == 3 && ack.code == OK,
            "SendObject 确认失败 ({}): 0x{:04x}",
            item.remote,
            ack.code
        );
        meter.finish()
    }

    pub(super) fn send(&mut self, mode: &str, queue: &Queue) -> Result<()> {
        let storages = self.storages()?;
        let names = if storages.is_empty() {
            "无".to_string()
        } else {
            storages
                .iter()
                .map(|s| format!("{}(0x{:08X})", s.name, s.id))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut parent = ROOT;
        let (target, label) = if mode == "mtp_nsp" {
            let mut sd = storages
                .iter()
                .filter(|s| !s.name.to_ascii_lowercase().contains("add home"));
            let card=sd.clone().find(|s|{
                let n=s.name.to_ascii_lowercase();n.contains("sd")||n.contains("card")
            }).or_else(||sd.next()).with_context(||format!("当前 USB 设备不是 SD 卡 MTP 模式（已发现：{names}）。请在 Switch 2 打开 Sphaira MTP / OunceMTP，或改选「SeedSwap USB」直推！"))?;
            ensure!(
                card.free == 0 || card.free >= queue.total,
                "TF 卡剩余空间不足：需要 {:.2} GiB，仅剩 {:.2} GiB",
                gib(queue.total),
                gib(card.free)
            );
            for part in NSP_DIR[1..].split('/') {
                parent = self.folder(card.id, parent, part)?;
            }
            (card, format!("USB MTP ({}) → {NSP_DIR}/", card.name))
        } else {
            let id = if mode == "nand" {
                0xffff_fffd
            } else {
                0xffff_fffe
            };
            let device=storages.iter().find(|s|s.id==id).with_context(||format!(
                "当前 USB 设备不是 SeedSwap Add Home 模式（已发现存储：{names}），请先在 Switch 2 打开 SeedSwap → USB → 按 A"))?;
            ensure!(device.name.to_ascii_lowercase().contains("add home"),
                "当前连接的是 {}，请在 Switch 2 切换到 SeedSwap → USB → 按 A（或把底部目标改成「USB MTP → SD 待装目录」）",device.name);
            ensure!(
                device.free >= queue.total,
                "目标空间不足：需要 {:.2} GiB，仅剩 {:.2} GiB",
                gib(queue.total),
                gib(device.free)
            );
            (device, device.name.clone())
        };
        queue.start(&label, target.free)?;
        for (i, item) in queue.items.iter().enumerate() {
            queue.file_start(i, item)?;
            self.send_file(target.id, parent, item)?;
        }
        Ok(())
    }
}
fn gib(bytes: u64) -> f64 {
    bytes as f64 / 1073741824.0
}
impl<L: Link> Drop for Session<L> {
    fn drop(&mut self) {
        if self.open {
            let _ = self.command(CLOSE, &[], None);
        }
    }
}

#[cfg(test)]
mod tests;
