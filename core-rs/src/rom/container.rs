//! All container offsets are relative to a checked, bounded parent region.
use anyhow::{bail, ensure, Context, Result};
use std::{fs::File, os::unix::fs::FileExt};

pub const HEADER_SIZE: usize = 0xc00;
pub const CHUNK: usize = 4 * 1024 * 1024;

pub fn field<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N]> {
    bytes
        .get(at..)
        .and_then(|b| b.get(..N))
        .context("文件结构不完整")?
        .try_into()
        .context("字段长度无效")
}
pub fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(field(b, at)?))
}
pub fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(field(b, at)?))
}
pub fn u64_at(b: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(field(b, at)?))
}

#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub start: u64,
    pub len: u64,
}
impl Region {
    pub fn file(f: &File) -> Result<Self> {
        Ok(Self {
            start: 0,
            len: f.metadata()?.len(),
        })
    }
    pub fn sub(self, start: u64, len: u64) -> Result<Self> {
        ensure!(
            start <= self.len && len <= self.len - start,
            "容器内文件超出边界"
        );
        Ok(Self {
            start: self.start.checked_add(start).context("偏移溢出")?,
            len,
        })
    }
    pub fn read(self, f: &File, at: u64, len: usize) -> Result<Vec<u8>> {
        let offset = self.sub(at, len as u64)?.start;
        ensure!(len <= 32 * 1024 * 1024, "元数据块过大");
        let mut data = vec![0; len];
        f.read_exact_at(&mut data, offset)?;
        Ok(data)
    }
    pub fn array<const N: usize>(self, f: &File, at: u64) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        f.read_exact_at(&mut bytes, self.sub(at, N as u64)?.start)?;
        Ok(bytes)
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub region: Region,
    /// Position of the HFS0 entry digest, and length of its hashed prefix.
    pub digest_at: u64,
    pub hash_len: u64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Table {
    Pfs,
    Hfs,
}
impl Table {
    fn dimensions(self, header: &[u8]) -> Result<(usize, usize, usize)> {
        let (magic, stride) = match self {
            Self::Pfs => (b"PFS0", 24),
            Self::Hfs => (b"HFS0", 64),
        };
        ensure!(header.starts_with(magic), "文件系统标识无效");
        let count = u32_at(header, 4)? as usize;
        let strings = u32_at(header, 8)? as usize;
        ensure!(count <= 4096 && strings <= 1024 * 1024, "容器文件表过大");
        Ok((count, stride, 16 + count * stride + strings))
    }

    pub fn parse(self, container: Region, header: &[u8]) -> Result<Vec<Entry>> {
        let (count, stride, len) = self.dimensions(header)?;
        ensure!(
            len as u64 <= container.len && len <= header.len(),
            "容器文件表不完整"
        );
        let strings = &header[16 + count * stride..len];
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let at = 16 + stride * i;
            let off = u64_at(header, at)?
                .checked_add(len as u64)
                .context("容器偏移溢出")?;
            let size = u64_at(header, at + 8)?;
            let str_at = u32_at(header, at + 16)? as usize;
            let tail = strings.get(str_at..).context("文件名超出字符串表")?;
            let name = String::from_utf8_lossy(tail.split(|b| *b == 0).next().unwrap_or_default())
                .into_owned();
            let hash_len = if self == Self::Hfs {
                u32_at(header, at + 20)? as u64
            } else {
                0
            };
            ensure!(hash_len <= size, "HFS0 校验长度无效");
            entries.push(Entry {
                name,
                region: container.sub(off, size)?,
                digest_at: container.start + at as u64 + 32,
                hash_len,
            });
        }
        Ok(entries)
    }

    pub fn read(
        self,
        region: Region,
        mut read: impl FnMut(u64, usize) -> Result<Vec<u8>>,
    ) -> Result<Vec<Entry>> {
        let first = read(0, 16)?;
        let (_, _, len) = self.dimensions(&first)?;
        ensure!(len as u64 <= region.len, "容器文件表超出边界");
        self.parse(region, &read(0, len)?)
    }

    fn plain(self, file: &File, region: Region) -> Result<Vec<Entry>> {
        self.read(region, |at, size| region.read(file, at, size))
    }
}

pub struct Xci {
    pub root_header: Region,
    pub secure: Entry,
}
pub struct Container {
    pub entries: Vec<Entry>,
    pub xci: Option<Xci>,
}
impl Container {
    pub fn read(file: &File) -> Result<Self> {
        let all = Region::file(file)?;
        let (entries, xci) = if all.array::<4>(file, 0)? == *b"PFS0" {
            (Table::Pfs.plain(file, all)?, None)
        } else if all.array::<4>(file, 0x100)? == *b"HEAD" {
            let root = u64::from_le_bytes(all.array(file, 0x130)?);
            let size = u64::from_le_bytes(all.array(file, 0x138)?);
            let root_header = all.sub(root, size)?;
            let root = all.sub(root, all.len - root)?;
            let secure = Table::Hfs
                .plain(file, root)?
                .into_iter()
                .find(|e| e.name == "secure")
                .context("XCI 缺少 secure 分区")?;
            (
                Table::Hfs.plain(file, secure.region)?,
                Some(Xci {
                    root_header,
                    secure,
                }),
            )
        } else {
            bail!("无法识别的 ROM 容器或文件已损坏")
        };
        ensure!(!entries.is_empty(), "无法读取容器条目");
        Ok(Self { entries, xci })
    }
    pub fn format(&self) -> &'static str {
        if self.xci.is_some() {
            "xci"
        } else {
            "nsp"
        }
    }
}

pub fn pfs_header(entries: &[&Entry]) -> Result<Vec<u8>> {
    ensure!(entries.len() <= 4096, "文件条目过多");
    let table_size = 16 + 24 * entries.len();
    let mut table = vec![0u8; table_size];
    table[..4].copy_from_slice(b"PFS0");
    table[4..8].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut offset = 0u64;
    for (i, e) in entries.iter().enumerate() {
        let at = 16 + i * 24;
        let name_offset = (table.len() - table_size) as u32;
        table[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        table[at + 8..at + 16].copy_from_slice(&e.region.len.to_le_bytes());
        table[at + 16..at + 20].copy_from_slice(&name_offset.to_le_bytes());
        table.extend_from_slice(e.name.as_bytes());
        table.push(0);
        offset = offset
            .checked_add(e.region.len)
            .context("拆分数据长度溢出")?;
    }
    table.resize(table.len().next_multiple_of(16), 0);
    let size = table.len() - table_size;
    ensure!(size <= 1024 * 1024, "字符串表过大");
    table[8..12].copy_from_slice(&(size as u32).to_le_bytes());
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_roundtrip_and_reject_overlap_with_eof() -> Result<()> {
        let entry = Entry {
            name: "demo".into(),
            region: Region { start: 0, len: 12 },
            hash_len: 0,
            digest_at: 0,
        };
        let mut table = pfs_header(&[&entry])?;
        assert_eq!(table.len() % 16, 0);
        let region = Region {
            start: 123,
            len: table.len() as u64 + 12,
        };
        let items = Table::Pfs.parse(region, &table)?;
        assert_eq!(items[0].name, "demo");
        assert_eq!(items[0].region.start, 123 + table.len() as u64);
        table[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(Table::Pfs.parse(region, &table).is_err());
        assert!(Table::Pfs.parse(region, &table[..12]).is_err());
        Ok(())
    }
}
