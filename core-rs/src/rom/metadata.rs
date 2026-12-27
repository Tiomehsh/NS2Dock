use super::{
    container::{field, u16_at, u32_at, u64_at, Container, Entry, Region, Table, HEADER_SIZE},
    crypto::{self, Header, Key, Keys, Ticket, Verifier},
};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{collections::HashMap, fs::File};

#[derive(Serialize, Debug)]
pub struct Title {
    pub title_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub version: u32,
    other_id: String,
    pub ncas: Vec<String>,
}
impl Title {
    fn parse(data: &[u8], name: &str) -> Result<Self> {
        let id = u64_at(data, 0)?;
        let version = u32_at(data, 8)?;
        let kind = match *data.get(12).context("CNMT 类型缺失")? {
            0x80 => "Application".into(),
            0x81 => "Patch".into(),
            0x82 => "AddOnContent".into(),
            0x83 => "Delta".into(),
            0x84 => "DataPatch".into(),
            v => format!("{v:#x}"),
        };
        let ext = u16_at(data, 14)? as usize;
        let count = u16_at(data, 16)? as usize;
        let base = 0x20 + ext;
        ensure!(
            count <= 4096 && base + count * 0x38 <= data.len(),
            "CNMT 内容表超出边界"
        );
        let other = if ext >= 8 { u64_at(data, 0x20)? } else { 0 };
        let mut ncas = vec![name.to_owned()];
        for i in 0..count {
            let at = base + 0x38 * i + 0x20;
            ncas.push(format!("{}.nca", hex::encode(&data[at..at + 16])));
        }
        Ok(Self {
            title_id: format!("{id:016X}"),
            kind,
            version,
            other_id: if other == 0 {
                String::new()
            } else {
                format!("{other:016X}")
            },
            ncas,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub cur_dist: u8,
    pub orig_dist: u8,
    pub cur_kg: u8,
    pub orig_kg: u8,
    pub summary: String,
}

#[derive(Debug)]
pub enum Check {
    Valid,
    Restorable(Plan),
    Invalid,
    Unknown(String),
}

/// Views into section 0 stay relative to the containing NCA even for
/// non-aligned fields and nested PFS0/RomFS directories.
struct Section<'a> {
    file: &'a File,
    nca: Region,
    data: Region,
    key: &'a Key,
    ctr: Option<[u8; 8]>,
    fs: &'a [u8],
}
impl<'a> Section<'a> {
    fn new(file: &'a File, nca: Region, h: &'a Header, key: &'a Key) -> Result<Self> {
        let start = u32_at(h, 0x240)? as u64 * 512;
        let end = u32_at(h, 0x244)? as u64 * 512;
        ensure!(start < end, "无 ExeFS 分区");
        let fs = &h[0x400..0x600];
        let ctr = match fs[4] {
            1 => None,
            3 => {
                let mut upper = field::<8>(fs, 0x140)?;
                upper.reverse();
                Some(upper)
            }
            v => anyhow::bail!("不支持的 ExeFS 加密类型 {v}"),
        };
        Ok(Self {
            file,
            nca,
            data: nca.sub(start, end - start)?,
            key,
            ctr,
            fs,
        })
    }

    fn read(&self, part: Region, at: u64, size: usize) -> Result<Vec<u8>> {
        let mut data = part.read(self.file, at, size)?;
        if let Some(counter) = self.ctr {
            crypto::ctr(
                self.key,
                counter,
                part.start - self.nca.start + at,
                &mut data,
            )?;
        }
        Ok(data)
    }

    fn pfs(&self) -> Result<Vec<Entry>> {
        let part = self
            .data
            .sub(u64_at(self.fs, 0x40)?, u64_at(self.fs, 0x48)?)?;
        Table::Pfs.read(part, |at, n| self.read(part, at, n))
    }
    fn titles(&self, name: &str) -> Result<Vec<Title>> {
        let mut titles = vec![];
        for item in self.pfs()? {
            if item.region.len > 4 * 1024 * 1024 {
                continue;
            }
            let data = self.read(item.region, 0, item.region.len as usize)?;
            if let Ok(t) = Title::parse(&data, name) {
                titles.push(t);
            }
        }
        Ok(titles)
    }

    fn control(&self, info: &mut Scan) -> Result<()> {
        let rom = self
            .data
            .sub(u64_at(self.fs, 0x90)?, u64_at(self.fs, 0x98)?)?;
        let hdr = self.read(rom, 0, 0x50)?;
        ensure!(u64_at(&hdr, 0)? == 0x50, "无效的 RomFS");
        let names = rom.sub(u64_at(&hdr, 0x38)?, u64_at(&hdr, 0x40)?)?;
        ensure!(names.len <= 2 * 1024 * 1024, "RomFS 文件表过大");
        let entries = self.read(names, 0, names.len as usize)?;
        let mut pos = 0;
        while pos + 32 <= entries.len() {
            let len = u32_at(&entries, pos + 28)? as usize;
            let name = entries
                .get(pos + 32..pos + 32 + len)
                .context("RomFS 文件名越界")?;
            if name == b"control.nacp" {
                let offset = u64_at(&hdr, 0x48)?
                    .checked_add(u64_at(&entries, pos + 8)?)
                    .context("NACP 偏移溢出")?;
                let data = rom.sub(offset, u64_at(&entries, pos + 16)?)?;
                let bytes = self.read(data, 0, 0x3070)?;
                let text = |buf: &[u8]| {
                    String::from_utf8_lossy(buf.split(|b| *b == 0).next().unwrap_or_default())
                        .trim()
                        .to_owned()
                };
                for (idx, lang) in [
                    (14, "zh-Hans"),
                    (15, "zh-Hant"),
                    (0, "en-US"),
                    (1, "en-GB"),
                    (2, "ja"),
                ] {
                    let start = idx * 0x300;
                    let title = text(&bytes[start..start + 0x200]);
                    if !title.is_empty() {
                        info.names.insert(lang, title);
                    }
                }
                let version = text(&bytes[0x3060..0x3070]);
                if !version.is_empty() {
                    info.display_version = version;
                }
                break;
            }
            pos += (32 + len).next_multiple_of(4);
        }
        Ok(())
    }
    fn verifier(&self) -> Result<Verifier> {
        let npdm = self
            .pfs()?
            .into_iter()
            .find(|e| e.name == "main.npdm")
            .context("ExeFS 中未找到 main.npdm")?
            .region;
        let hdr = self.read(npdm, 0, 0x80)?;
        ensure!(&hdr[..4] == b"META", "main.npdm 魔数异常");
        let acid = npdm.sub(u32_at(&hdr, 0x78)? as u64, u32_at(&hdr, 0x7c)? as u64)?;
        let bytes = self.read(acid, 0, 0x204)?;
        ensure!(&bytes[0x200..] == b"ACID", "main.npdm 缺少 ACID");
        Verifier::new(&bytes[0x100..0x200])
    }
}

fn original_metadata(h: &Header, keys: &Keys, verifier: &Verifier) -> Check {
    if verifier.valid(h) {
        return Check::Valid;
    }
    if crypto::has_rights(h) {
        return Check::Invalid;
    }
    // Verify the existing signature against documented header revisions only.
    // Both AES keys must already be available. No signing operation is performed.
    let cur_kg = crypto::generation(h);
    let cur_dist = h[0x204];
    for orig_kg in 0..22 {
        for orig_dist in [1, 0] {
            if (orig_kg, orig_dist) == (cur_kg, cur_dist) {
                continue;
            }
            let Some(candidate) = keys.revision(h, orig_dist, orig_kg) else {
                continue;
            };
            if verifier.valid(&candidate) {
                let mut reasons = vec![];
                if orig_kg != cur_kg {
                    reasons.push(format!("加密代数 kg {cur_kg}→{orig_kg}"));
                }
                if orig_dist != cur_dist {
                    reasons.push(format!("卡带标志 dist {cur_dist}→{orig_dist}"));
                }
                return Check::Restorable(Plan {
                    cur_dist,
                    orig_dist,
                    cur_kg,
                    orig_kg,
                    summary: reasons.join("、"),
                });
            }
        }
    }
    Check::Invalid
}

#[derive(Default)]
pub struct Scan {
    pub titles: Vec<Title>,
    pub names: HashMap<&'static str, String>,
    pub display_version: String,
    pub tickets: usize,
    pub certs: usize,
    pub has_rights: bool,
    pub has_cart: bool,
    pub programs: usize,
    pub unreadable_headers: usize,
    pub checks: Vec<(String, Check)>,
    pub issues: Vec<String>,
}
impl Scan {
    pub fn read(file: &File, container: &Container, keys: &Keys) -> Result<Self> {
        let xts = keys.xts().context("未找到有效的 prod.keys")?;
        let mut tickets = HashMap::new();
        let mut info = Scan::default();
        let mut personalized = false;
        for e in &container.entries {
            if e.name.ends_with(".cert") {
                info.certs += 1;
            }
            if e.name.ends_with(".tik") {
                let data = e.region.read(file, 0, e.region.len.min(4096) as usize)?;
                if let Some(t) = Ticket::parse(&data) {
                    personalized |= !t.common;
                    tickets.insert(t.id, t);
                }
            }
        }
        info.tickets = tickets.len();
        let mut nca_count = 0;
        for e in container
            .entries
            .iter()
            .filter(|e| e.name.ends_with(".nca"))
        {
            nca_count += 1;
            let header = e
                .region
                .array::<HEADER_SIZE>(file, 0)
                .and_then(|raw| crypto::decode(&xts, raw));
            let Ok(h) = header else {
                info.unreadable_headers += 1;
                continue;
            };
            info.has_rights |= crypto::has_rights(&h);
            info.has_cart |= h[0x204] == 1;
            let kind = h[0x205];
            if kind == 0 {
                info.programs += 1;
            }
            let key = match keys.body_key(&h, &tickets) {
                Ok(k) => k,
                Err(err) => {
                    if kind == 0 {
                        info.issues
                            .push(format!("Program NCA ({}) 解密失败：{err}", e.name));
                    }
                    continue;
                }
            };
            let section = Section::new(file, e.region, &h, &key);
            match kind {
                0 => {
                    let check = match section.and_then(|s| s.verifier()) {
                        Ok(verifier) => original_metadata(&h, keys, &verifier),
                        Err(err) => Check::Unknown(err.to_string()),
                    };
                    info.checks.push((e.name.clone(), check));
                }
                1 => {
                    if let Ok(parts) = section.and_then(|s| s.titles(&e.name)) {
                        info.titles.extend(parts);
                    }
                }
                2 => {
                    let _ = section.and_then(|s| s.control(&mut info));
                }
                _ => {}
            }
        }
        if nca_count == 0 {
            info.issues.push("容器内没有 NCA 文件".into());
        } else if info.unreadable_headers > 0 {
            info.issues.push(format!(
                "有 {} 个 NCA 头部无法读取，请检查文件完整性和 prod.keys",
                info.unreadable_headers
            ));
        }
        if personalized {
            info.issues
                .push("包含个性化 Ticket（非通用 Common Ticket），其他主机无法直接解密".into());
        }
        Ok(info)
    }
    pub fn plan(&self) -> Option<&Plan> {
        self.checks.iter().find_map(|(_, check)| {
            if let Check::Restorable(p) = check {
                Some(p)
            } else {
                None
            }
        })
    }
    pub fn signature(&self) -> (&'static str, String) {
        if self.checks.is_empty() {
            return ("none", "无 Program NCA（纯 DLC 或数据）".into());
        }
        if self.checks.iter().any(|(_, c)| matches!(c, Check::Invalid)) {
            return (
                "invalid",
                "原版 RSA-2048 签名已不可逆失效（正文魔改或 eShop 去票据重打包）".into(),
            );
        }
        if let Some(detail) = self.checks.iter().find_map(|(_, c)| match c {
            Check::Unknown(d) => Some(d),
            _ => None,
        }) {
            return ("unknown", detail.clone());
        }
        if let Some(plan) = self.plan() {
            return (
                "restorable",
                format!("可无损洗白还原原厂 RSA-2048 签名（{}）", plan.summary),
            );
        }
        (
            "valid",
            "全部 Program NCA 原版 RSA-2048 签名验证通过".into(),
        )
    }
    pub fn primary(&self) -> (Option<&Title>, u32, u8) {
        for (rank, kind) in ["Application", "Patch", "AddOnContent"].iter().enumerate() {
            if let Some(t) = self.titles.iter().find(|t| t.kind == *kind) {
                let mut version = t.version;
                if rank == 0 {
                    for other in self.titles.iter().filter(|t| t.kind == "Patch") {
                        version = version.max(other.version);
                    }
                }
                return (Some(t), version, rank as u8);
            }
        }
        (None, 0, 0)
    }
}
