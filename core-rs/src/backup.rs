use crate::{cli::Cli, config, emit, ftp};
use anyhow::{bail, ensure, Context, Result};
mod snapshot;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub(crate) use snapshot::{retain_rollbacks, rollback};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};
use suppaftp::FtpStream;

const MAX_CONFIG: u64 = 10 * 1024 * 1024;
const GROUPS: [&str; 2] = ["configs", "rollbacks"];

#[derive(Serialize, Deserialize)]
struct Entry {
    remote_path: String,
    rel_path: String,
    size: u64,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    id: String,
    kind: String,
    title: String,
    pkg_name: String,
    #[serde(default)]
    pkg_title: String,
    version: String,
    created_at: String,
    created_ts: i64,
    file_count: usize,
    total_bytes: u64,
    files: Vec<Entry>,
}

fn root() -> Result<PathBuf> {
    let path = config::home()?.join("Library/Application Support/NS2RomTool/backups");
    ensure!(!path.is_symlink(), "备份目录不能是符号链接");
    Ok(path)
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && !id.contains("..") && !id.contains(['/', '\\', '\0'])
}
fn find(id: &str) -> Result<PathBuf> {
    ensure!(valid_id(id), "无效的备份编号");
    for group in GROUPS {
        let parent = root()?.join(group);
        let dir = parent.join(id);
        let manifest = dir.join("manifest.json");
        if !parent.is_symlink() && !dir.is_symlink() && !manifest.is_symlink() && manifest.is_file()
        {
            let metadata: Value = serde_json::from_reader(File::open(manifest)?)?;
            ensure!(metadata["id"] == id, "备份编号不匹配");
            return Ok(dir);
        }
    }
    bail!("找不到备份：{id}")
}
fn summaries(dir: &Path) -> Result<Vec<Value>> {
    let mut result = vec![];
    if !dir.is_dir() || dir.is_symlink() {
        return Ok(result);
    }
    for item in fs::read_dir(dir)? {
        let item = item?;
        let id = item.file_name();
        let Some(id) = id.to_str() else { continue };
        if !valid_id(id) || !item.file_type()?.is_dir() {
            continue;
        }
        let path = item.path().join("manifest.json");
        if path.is_symlink() || !path.is_file() {
            continue;
        }
        let Ok(data) = fs::read(path) else { continue };
        let Ok(m) = serde_json::from_slice::<Value>(&data) else {
            continue;
        };
        if m["id"] != id {
            continue;
        }
        let text = |k: &str| m[k].as_str().unwrap_or_default();
        let paths: Vec<_> = m["files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| e["remote_path"].as_str().unwrap_or(""))
            .collect();
        let title = if text("title").is_empty() {
            id
        } else {
            text("title")
        };
        let kind = if text("kind").is_empty() {
            "config"
        } else {
            text("kind")
        };
        result.push(json!({"id":id,"kind":kind,"title":title,"pkg_name":text("pkg_name"),
 "version":text("version"),"created_at":text("created_at"),"created_ts":m["created_ts"].as_i64().unwrap_or(0),
 "file_count":m["file_count"].as_u64().filter(|n|*n!=0).unwrap_or(paths.len() as u64),
 "total_bytes":m["total_bytes"].as_u64().unwrap_or(0),"paths":paths}));
    }
    result.sort_by_key(|e| std::cmp::Reverse(e["created_ts"].as_i64()));
    Ok(result)
}
pub fn list() -> Result<Value> {
    let base = root()?;
    fs::create_dir_all(&base)?;
    Ok(
        json!({"ok":true,"backup_root":base,"configs":summaries(&base.join("configs"))?,"rollbacks":summaries(&base.join("rollbacks"))?}),
    )
}
pub fn delete(id: &str) -> Result<Value> {
    let path = find(id)?;
    fs::remove_dir_all(path)?;
    Ok(json!({"ok":true,"deleted":id}))
}

fn scan(f: &mut FtpStream, dir: &str, depth: u32, files: &mut Vec<(String, u64)>) -> Result<()> {
    ensure!(depth < 128, "目录过深");
    let entries = if depth == 0 {
        ftp::optional_list(f, dir)?
    } else {
        ftp::list(f, dir)?
    };
    for entry in entries {
        let name = entry["name"].as_str().context("缺少文件名")?;
        if crate::rom::junk(name) {
            continue;
        }
        let path = ftp::child(dir, name);
        if entry["is_dir"] == true {
            if dir == "/switch" || dir == "/config" || dir.starts_with("/config/") {
                scan(f, &path, depth + 1, files)?
            }
            continue;
        }
        if dir == "/switch" {
            continue;
        }
        let size = entry["size"].as_u64().context("缺少文件大小")?;
        let ext = Path::new(name)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if size <= MAX_CONFIG
            && (dir == "/config"
                || dir.starts_with("/config/")
                || matches!(
                    ext.as_str(),
                    "ini" | "cfg" | "conf" | "json" | "toml" | "yaml" | "yml" | "txt" | "xml"
                ))
        {
            files.push((path, size));
        }
    }
    Ok(())
}
fn progress(step: String, pct: f64) -> Result<()> {
    emit(&json!({"event":"progress","step":step,"pct":(pct*10.0).round_ties_even()/10.0}))
}
fn done(m: &Manifest) -> Value {
    json!({"event":"done","ok":true,"id":m.id,"written":m.file_count,"total_bytes":m.total_bytes})
}

pub fn create(cli: &Cli) -> Result<Value> {
    let mut f = ftp::connect(cli, 15)?;
    progress("正在扫描主机配置文件...".into(), 5.0)?;
    let mut targets = vec![];
    for dir in ["/config", "/kaihen", "/switch"] {
        scan(&mut f, dir, 0, &mut targets)?;
    }
    let mut seen = HashSet::new();
    targets.retain(|(path, _)| seen.insert(path.clone()));
    let total = targets.len();
    ensure!(
        total > 0,
        "未在主机 /config 或 /kaihen 中找到可备份的配置文件"
    );
    let mut snap = snapshot::Writer::new("configs")?;
    for (n, (remote_path, size)) in targets.into_iter().enumerate() {
        let idx = n + 1;
        progress(
            format!("[{idx}/{total}] 正在备份 {remote_path}..."),
            10.0 + idx as f64 * 85.0 / total as f64,
        )?;
        snap.add(&mut f, &remote_path, size)?;
    }
    Ok(done(&snap.publish(None)?))
}

// Stage verified bytes in an anonymous file so the FTP pass never reopens mutable sources.
fn verify(dir: &Path, m: &Manifest) -> Result<File> {
    ensure!(
        m.file_count == m.files.len() && !m.files.is_empty(),
        "备份清单为空或数量不符"
    );
    let mut spool = tempfile::tempfile()?;
    let mut seen = HashSet::new();
    let mut buf = vec![0; 131072];
    for item in &m.files {
        let rp = &item.remote_path;
        ensure!(
            ftp::normalize(rp)? == *rp
                && rp != "/"
                && seen.insert(rp.to_lowercase())
                && item.rel_path == format!("files{rp}"),
            "无效的快照路径：{rp}"
        );
        ensure!(item.size < 1 << 32, "FAT32 卡无法写入：{rp}");
        let mut path = dir.to_path_buf();
        for component in item.rel_path.split('/') {
            path.push(component);
            ensure!(!path.is_symlink(), "不允许快照符号链接");
        }
        ensure!(path.is_file(), "备份文件缺失：{}", item.rel_path);
        let mut file = File::open(path)?.take(item.size + 1);
        let mut digest = Sha256::new();
        let mut size = 0;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
            spool.write_all(&buf[..n])?;
            size += n as u64;
        }
        ensure!(
            size == item.size && format!("{:x}", digest.finalize()) == item.sha256,
            "SHA-256 校验失败，已中止恢复：{rp}"
        );
    }
    ensure!(
        spool.stream_position()? == m.total_bytes,
        "快照总字节数不符"
    );
    spool.rewind()?;
    Ok(spool)
}
pub fn restore(cli: &Cli, id: &str) -> Result<Value> {
    let dir = find(id)?;
    let m: Manifest = serde_json::from_reader(File::open(dir.join("manifest.json"))?)?;
    ensure!(m.id == id, "备份编号不匹配");
    progress("正在校验本地快照 SHA-256...".into(), 10.0)?;
    let mut spool = verify(&dir, &m)?;
    let mut f = ftp::connect(cli, 15)?;
    let total = m.file_count;
    let mut dirs = HashSet::new();
    for (n, item) in m.files.iter().enumerate() {
        let rp = &item.remote_path;
        let idx = n + 1;
        progress(
            format!("[{idx}/{total}] 正在恢复 {rp}..."),
            15.0 + idx as f64 * 80.0 / total as f64,
        )?;
        let parent = rp.rsplit_once('/').unwrap().0;
        if dirs.insert(parent) {
            ftp::ensure_dir(&mut f, parent)?;
        }
        let written = f.put_file(rp, &mut (&mut spool).take(item.size))?;
        let size = f.size(rp)? as u64;
        ensure!(
            written == item.size && size == item.size,
            "写回校验失败 {rp}: local={} remote={size}",
            item.size
        );
    }
    Ok(done(&m))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksum_and_immutable_restore_source() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("files/config/test");
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(&file, b"abc")?;
        let mut m: Manifest = serde_json::from_value(json!({
        "id":"cfg_test","kind":"config","title":"sample","pkg_name":"","version":"",
        "created_at":"","created_ts":0,"file_count":1,"total_bytes":3,
        "files":[{"remote_path":"/config/test","rel_path":"files/config/test","size":3,
        "sha256":format!("{:x}",Sha256::digest(b"abc"))}]
        }))?;
        let mut verified = verify(dir.path(), &m)?;
        fs::write(&file, b"xyz")?;
        let mut data = vec![];
        verified.read_to_end(&mut data)?;
        assert_eq!(data, b"abc");
        assert!(verify(dir.path(), &m).is_err());
        fs::write(&file, b"abc")?;
        m.files[0].sha256.clear();
        assert!(verify(dir.path(), &m).is_err());
        Ok(())
    }
    #[test]
    fn reject_bad_snapshot_ids() {
        for id in [".", "..", "/", "../configs", "a/b", ".partial-test", ""] {
            assert!(!valid_id(id))
        }
        assert!(valid_id("rb_demo_20260101_000000"));
    }
}
