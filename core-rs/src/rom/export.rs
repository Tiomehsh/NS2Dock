//! Streaming exports are built in the selected directory. The input is opened
//! read-only and final names are reserved exclusively at publication.
use super::{
    ascii_or,
    container::{self, Container, Entry, Region, Xci, CHUNK, HEADER_SIZE},
    crypto::{self, Header, Keys},
    metadata::{Check, Plan, Scan},
    recommended, Inspector,
};
use crate::{cli::Cli, emit};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Split { restore: bool },
    Normalize,
    Fat32,
}

struct Progress<'a> {
    name: &'a str,
    last: Option<Instant>,
    sent: u64,
    total: u64,
    copy_xci: bool,
}
impl<'a> Progress<'a> {
    fn new(name: &'a str, total: u64, copy_xci: bool) -> Self {
        Self {
            name,
            last: None,
            sent: 0,
            total,
            copy_xci,
        }
    }
    fn record(&mut self, bytes: usize) -> Result<()> {
        self.sent += bytes as u64;
        if self.sent >= self.total
            || self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
        {
            self.last = Some(Instant::now());
            let weight = if self.copy_xci { 70.0 } else { 100.0 };
            let pct = round1(self.sent as f64 * weight / self.total.max(1) as f64);
            let mut v = json!({"event":"progress","file":self.name,"sent":self.sent,"total":self.total,"pct":pct});
            if self.copy_xci {
                v["step"] = json!(format!("正在写入规范包 {}...", self.name));
            }
            emit(&v)?;
        }
        Ok(())
    }
}
fn round1(v: f64) -> f64 {
    (v * 10.0).round_ties_even() / 10.0
}

fn copy(
    src: &mut File,
    region: Region,
    out: &mut File,
    buf: &mut [u8],
    progress: &mut Progress,
) -> Result<()> {
    src.seek(SeekFrom::Start(region.start))?;
    let mut left = region.len;
    while left != 0 {
        let n = left.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..n])?;
        out.write_all(&buf[..n])?;
        left -= n as u64;
        progress.record(n)?;
    }
    Ok(())
}

fn hash(file: &File, region: Region, buf: &mut [u8]) -> Result<[u8; 32]> {
    let mut digest = Sha256::new();
    let mut done = 0;
    while done < region.len {
        let n = (region.len - done).min(buf.len() as u64) as usize;
        file.read_exact_at(&mut buf[..n], region.start + done)?;
        digest.update(&buf[..n]);
        done += n as u64;
    }
    Ok(digest.finalize().into())
}

fn publish(temp: NamedTempFile, dst: &Path) -> Result<()> {
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dst)
        .with_context(|| format!("无法保存输出文件：{}", dst.display()))?;
    Ok(())
}
fn temp_for(dir: &Path, name: &str) -> Result<(PathBuf, NamedTempFile)> {
    let path = dir.join(name);
    ensure!(
        !path.is_symlink() && !path.try_exists()?,
        "目标文件已存在：{name}"
    );
    let tmp = tempfile::Builder::new()
        .prefix(".ns2dock-")
        .tempfile_in(dir)?;
    Ok((path, tmp))
}

struct Source<'a> {
    file: File,
    inspector: &'a Inspector,
    keys: &'a Keys,
    container: Container,
    scan: Scan,
    info: Value,
}
impl Source<'_> {
    fn restored_header(&self, entry: &Entry, plan: &Plan) -> Result<Option<Header>> {
        let xts = self.keys.xts().context("未找到有效的 prod.keys")?;
        let raw = entry.region.array(&self.file, 0)?;
        let header = crypto::decode(&xts, raw)?;
        if crypto::has_rights(&header) {
            return Ok(None);
        }
        // Never change a valid program or reuse one program's result for a different one.
        let original = if header[0x205] == 0 {
            match self
                .scan
                .checks
                .iter()
                .find(|(name, _)| name == &entry.name)
                .map(|(_, v)| v)
            {
                Some(Check::Restorable(p)) => p,
                Some(Check::Valid) => return Ok(None),
                _ => bail!("缺少可验证的原始签名：{}", entry.name),
            }
        } else {
            plan
        };
        if header[0x204] == original.orig_dist && crypto::generation(&header) == original.orig_kg {
            return Ok(None);
        }
        let restored = self
            .keys
            .revision(&header, original.orig_dist, original.orig_kg)
            .context("缺少原始版本对应的密钥，无法还原")?;
        ensure!(restored[..0x200] == header[..0x200], "签名发生变化，已中止");
        Ok(Some(crypto::encode(&xts, restored)))
    }

    fn recheck(
        &self,
        file: &File,
        dst: &Path,
        changed_program: bool,
        normalize: bool,
    ) -> Result<Value> {
        let container = Container::read(file)?;
        let scan = Scan::read(file, &container, self.keys)?;
        if normalize {
            ensure!(
                scan.unreadable_headers == 0,
                "输出文件 NCA 头部复检失败，未发布文件"
            );
        }
        if changed_program || (normalize && scan.programs > 0) {
            ensure!(
                scan.programs > 0
                    && scan.programs == scan.checks.len()
                    && scan.signature().0 == "valid",
                "输出文件 RSA-2048 复检失败，未发布文件"
            );
        }
        Ok(self.inspector.describe(
            &std::path::absolute(dst)?,
            container.format(),
            file.metadata()?.len(),
            &scan,
        ))
    }

    fn restore_xci(&mut self, dir: &Path, plan: &Plan, layout: &Xci) -> Result<Value> {
        let name = self.info["recommended_name"]
            .as_str()
            .context("无法生成规范文件名")?;
        let (path, mut temp) = temp_for(dir, name)?;
        let all = Region::file(&self.file)?;
        emit(
            &json!({"event":"start","file":name,"step":format!("正在无损洗白 {name}（{}）...",plan.summary)}),
        )?;
        let mut buf = vec![0; CHUNK];
        let output = temp.as_file_mut();
        copy(
            &mut self.file,
            all,
            output,
            &mut buf,
            &mut Progress::new(name, all.len, true),
        )?;
        let secure = layout.secure.region.sub(0, layout.secure.hash_len)?;
        let mut checked = vec![];
        for (index, entry) in self.container.entries.iter().enumerate() {
            if !entry.name.ends_with(".nca") {
                continue;
            }
            if let Some(replacement) = self.restored_header(entry, plan)? {
                ensure!(
                    entry.digest_at >= secure.start
                        && entry.digest_at + 32 <= secure.start + secure.len,
                    "HFS0 校验字段越界"
                );
                output.write_all_at(&replacement, entry.region.start)?;
                let digest = hash(output, entry.region.sub(0, entry.hash_len)?, &mut buf)?;
                output.write_all_at(&digest, entry.digest_at)?;
            }
            let total = self.container.entries.len();
            emit(
                &json!({"event":"progress","file":name,"pct":round1(70.0+(index+1) as f64*25.0/total as f64),
                "step":format!("正在逐比特校验原厂 SHA-256 ({}/{total})：{}",index+1,entry.name)}),
            )?;
            let digest = hex::encode(hash(output, entry.region, &mut buf)?);
            let cid = entry
                .name
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            ensure!(
                cid.len() == 32 && digest.starts_with(&cid),
                "NCA 内容 ID 复检失败：{}",
                entry.name
            );
            checked.push(json!({"name":entry.name,"sha256":digest,"bit_exact":true}));
        }
        ensure!(
            layout.secure.digest_at >= layout.root_header.start
                && layout.secure.digest_at + 32
                    <= layout.root_header.start + layout.root_header.len,
            "XCI 校验字段越界"
        );
        let hash_secure = hash(output, secure, &mut buf)?;
        output.write_all_at(&hash_secure, layout.secure.digest_at)?;
        let hash_root = hash(output, layout.root_header, &mut buf)?;
        output.write_all_at(&hash_root, 0x140)?;
        emit(
            &json!({"event":"progress","file":name,"pct":98.0,"step":"正在对洗白结果复检 RSA-2048 签名..."}),
        )?;
        let inspect = self.recheck(output, &path, true, true)?;
        publish(temp, &path)?;
        Ok(json!({"event":"done","ok":true,"outputs":[{
            "path":path,"name":name,"type":self.info["primary_kind"],"size":all.len,
            "restored_dist1":plan.orig_dist==1&&plan.cur_dist==0,
            "restored_sig_valid":true,"all_bit_exact":true,"verified_ncas":checked,"inspect":inspect
        }]}))
    }

    fn split(&mut self, dir: &Path, mode: Mode) -> Result<Value> {
        let total = self.scan.titles.len();
        if total == 0 {
            if mode == Mode::Normalize {
                bail!("未解析到 CNMT 内容，无法规范化")
            }
            bail!("未在包内解析到任何 CNMT 内容列表，无法拆分")
        }
        let ascii = self.info["ascii_name"]
            .as_str()
            .context("无法生成规范文件名")?;
        let by_name: HashMap<_, _> = self
            .container
            .entries
            .iter()
            .map(|e| (e.name.to_ascii_lowercase(), e))
            .collect();
        ensure!(
            by_name.len() == self.container.entries.len(),
            "容器内有同名条目"
        );
        let mut names = HashSet::new();
        let mut pending = vec![];
        let mut buf = vec![0; CHUNK];
        for (index, t) in self.scan.titles.iter().enumerate() {
            let name = recommended(ascii, &t.title_id, t.version, "nsp");
            ensure!(
                names.insert(name.clone()),
                "同一容器内输出文件名冲突：{name}"
            );
            let (path, mut temp) = temp_for(dir, &name)?;
            let mut specs = vec![];
            for nca in &t.ncas {
                if let Some(entry) = by_name.get(&nca.to_ascii_lowercase()) {
                    specs.push(*entry);
                } else if mode == Mode::Normalize {
                    bail!("缺少 CNMT 引用的文件：{nca}");
                }
            }
            let id = t.title_id.to_ascii_lowercase();
            specs.extend(self.container.entries.iter().filter(|e| {
                let lower = e.name.to_ascii_lowercase();
                lower.starts_with(&id) && (lower.ends_with(".tik") || lower.ends_with(".cert"))
            }));
            let plan = match mode {
                Mode::Normalize => self.scan.plan(),
                Mode::Split { restore: true } if t.kind == "Application" => self
                    .scan
                    .plan()
                    .filter(|p| p.cur_dist == 0 && p.orig_dist == 1 && p.cur_kg == p.orig_kg),
                _ => None,
            };
            emit(
                &json!({"event":"split_start","index":index+1,"total":total,"name":name,"type":t.kind}),
            )?;
            let out = temp.as_file_mut();
            out.write_all(&container::pfs_header(&specs)?)?;
            let total_bytes = specs
                .iter()
                .try_fold(0u64, |n, e| n.checked_add(e.region.len))
                .context("拆分长度溢出")?;
            let mut progress = Progress::new(&name, total_bytes, false);
            let mut restored = false;
            let mut changed_program = false;
            for item in &specs {
                let mut region = item.region;
                let mut check_start = None;
                if let Some(p) = plan.filter(|_| item.name.ends_with(".nca")) {
                    if let Some(header) = self.restored_header(item, p)? {
                        check_start = Some(out.stream_position()?);
                        changed_program |= self.scan.checks.iter().any(|(s, _)| s == &item.name);
                        restored = true;
                        out.write_all(&header)?;
                        let n = HEADER_SIZE as u64;
                        region = region.sub(n, region.len - n)?;
                        progress.record(HEADER_SIZE)?;
                    }
                }
                copy(&mut self.file, region, out, &mut buf, &mut progress)?;
                if let Some(start) = check_start {
                    let cid = item
                        .name
                        .split('.')
                        .next()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let digest = hex::encode(hash(
                        out,
                        Region {
                            start,
                            len: item.region.len,
                        },
                        &mut buf,
                    )?);
                    ensure!(
                        cid.len() == 32 && digest.starts_with(&cid),
                        "NCA 内容 ID 复检失败：{}",
                        item.name
                    );
                }
            }
            let inspect = self.recheck(out, &path, changed_program, mode == Mode::Normalize)?;
            let valid =
                inspect["rsa_status"] == "valid" && (mode == Mode::Normalize || changed_program);
            let cart = restored && plan.is_some_and(|p| p.orig_dist == 1);
            let result = json!({"path":path,"name":name,"type":t.kind,"size":out.metadata()?.len(),
                "restored_dist1":cart,"restored_sig_valid":valid,"inspect":inspect});
            pending.push((temp, path, result));
        }
        let mut outputs = vec![];
        for (temp, path, info) in pending {
            publish(temp, &path)?;
            outputs.push(info);
        }
        let mut done = json!({"event":"done","outputs":outputs});
        if mode == Mode::Normalize {
            done["ok"] = json!(true)
        }
        Ok(done)
    }
}

pub fn run(cli: &Cli, path: &Path, dir: &Path, mode: Mode) -> Result<Value> {
    let inspector = Inspector::new(cli);
    if mode == Mode::Fat32 {
        return fat32(&inspector, path, dir, 0xffff_0000);
    }
    let file = File::open(path)?;
    let keys = inspector.keys()?;
    ensure!(keys.xts().is_some(), "未找到有效的 prod.keys");
    let container =
        Container::read(&file).with_context(|| format!("无法读取容器条目：{}", path.display()))?;
    let scan = Scan::read(&file, &container, keys)?;
    let info = inspector.describe(
        &std::path::absolute(path)?,
        container.format(),
        file.metadata()?.len(),
        &scan,
    );
    if mode == Mode::Normalize && info["rsa_status"] == "invalid" {
        bail!("该包原厂 RSA-2048 签名已不可逆失效（正文被魔改或 eShop 去票据重打包），无法无损洗白，请换原版干净包。");
    }
    if mode == Mode::Normalize {
        ensure!(
            scan.unreadable_headers == 0,
            "无法读取全部 NCA 头部，已中止规范化"
        );
    }
    fs::create_dir_all(dir)?;
    let mut source = Source {
        file,
        inspector: &inspector,
        keys,
        container,
        scan,
        info,
    };
    if mode == Mode::Normalize && source.scan.titles.len() <= 1 {
        if let (Some(layout), Some(plan)) =
            (source.container.xci.take(), source.scan.plan().cloned())
        {
            return source.restore_xci(dir, &plan, &layout);
        }
    }
    source.split(dir, mode)
}

fn fat32(inspector: &Inspector, path: &Path, dir: &Path, limit: u64) -> Result<Value> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    ensure!(size > 0, "不能分卷空文件");
    let info = inspector.inspect(path)?;
    let fallback = ascii_or(
        &path.file_stem().unwrap_or_default().to_string_lossy(),
        "Game",
    );
    let base = info["recommended_name"]
        .as_str()
        .filter(|s| !s.is_empty() && s.is_ascii())
        .unwrap_or(&fallback);
    let count = size.div_ceil(limit);
    fs::create_dir_all(dir)?;
    let mut buf = vec![0; CHUNK];
    let width = count.saturating_sub(1).to_string().len().max(2);
    let name_for = |part| format!("{base}.{part:0width$}");
    // Fail on a collision in any part before copying the first byte.
    for part in 0..count {
        let name = name_for(part);
        let dst = dir.join(&name);
        ensure!(
            !dst.is_symlink() && !dst.try_exists()?,
            "目标文件已存在：{name}"
        );
    }
    let mut pending = vec![];
    let mut outputs = vec![];
    for part in 0..count {
        let name = name_for(part);
        let (dst, mut temp) = temp_for(dir, &name)?;
        let start = part * limit;
        let len = limit.min(size - start);
        emit(
            &json!({"event":"split_start","index":part+1,"total":count,"name":name,"type":"Part"}),
        )?;
        copy(
            &mut f,
            Region { start, len },
            temp.as_file_mut(),
            &mut buf,
            &mut Progress::new(&name, len, false),
        )?;
        let inspect = super::error(
            &std::path::absolute(&dst)?,
            len,
            "part",
            "FAT32 分卷",
            "分卷不能单独安装",
        );
        temp.as_file().sync_all()?;
        pending.push((temp.into_temp_path(), dst.clone()));
        outputs.push(json!({"path":dst,"name":name,"size":len,"type":"Part","inspect":inspect}));
    }
    for (temp, dst) in pending {
        temp.persist_noclobber(&dst)
            .with_context(|| format!("无法保存输出文件：{}", dst.display()))?;
    }
    Ok(json!({"event":"done","outputs":outputs}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_bytes_and_reassemble() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("Sample[0100000000000000][v0].nsz");
        let data = (0..99).collect::<Vec<u8>>();
        fs::write(&file, &data)?;
        let conflict = tmp.path().join("Sample[0100000000000000][v0].nsz.03");
        fs::write(&conflict, b"previous")?;
        assert!(fat32(&Inspector::default(), &file, tmp.path(), 32).is_err());
        assert_eq!(fs::read(&conflict)?, b"previous");
        assert_eq!(fs::read_dir(tmp.path())?.count(), 2);
        fs::remove_file(conflict)?;
        let parts = fat32(&Inspector::default(), &file, tmp.path(), 32)?;
        let mut combined = vec![];
        for part in parts["outputs"].as_array().unwrap() {
            let bytes = fs::read(part["path"].as_str().unwrap())?;
            assert!(bytes.len() <= 32);
            combined.extend(bytes);
        }
        assert_eq!(combined, data);
        assert!(fat32(&Inspector::default(), &file, tmp.path(), 32).is_err());
        Ok(())
    }
}
