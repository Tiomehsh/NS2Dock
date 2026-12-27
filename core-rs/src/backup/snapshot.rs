use super::{progress, root, summaries, Entry, Manifest};
use crate::ftp;
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Local};
use rustix::fs::{renameat_with, RenameFlags, CWD};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
};
use suppaftp::FtpStream;
use tempfile::TempDir;

pub(super) struct Writer {
    parent: PathBuf,
    stage: TempDir,
    now: DateTime<Local>,
    files: Vec<Entry>,
}

impl Writer {
    pub(super) fn new(group: &str) -> Result<Self> {
        let parent = root()?.join(group);
        ensure!(!parent.is_symlink(), "备份目录不能是符号链接");
        fs::create_dir_all(&parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".partial-")
            .tempdir_in(&parent)?;
        Ok(Self {
            parent,
            stage,
            now: Local::now(),
            files: Vec::new(),
        })
    }

    pub(super) fn add(&mut self, f: &mut FtpStream, path: &str, size: u64) -> Result<()> {
        ensure!(
            ftp::normalize(path)? == path && path != "/" && size < 1 << 32,
            "快照路径或大小无效：{path}"
        );
        let rel_path = format!("files{path}");
        let dest = self.stage.path().join(&rel_path);
        fs::create_dir_all(dest.parent().context("备份路径无效")?)?;
        let mut local = File::create_new(&dest)?;
        let mut hash = Sha256::new();
        let stream = f
            .retr_as_stream(path)
            .with_context(|| format!("无法备份 {path}"))?;
        let mut source = stream.take(size + 1);
        let mut buffer = vec![0; 131072];
        let mut got = 0;
        loop {
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            got += n as u64;
            hash.update(&buffer[..n]);
            local.write_all(&buffer[..n])?;
        }
        ensure!(got == size, "备份长度不符：{path}");
        f.finalize_retr_stream(source.into_inner())?;
        local.sync_data()?;
        self.files.push(Entry {
            remote_path: path.into(),
            rel_path,
            size,
            sha256: format!("{:x}", hash.finalize()),
        });
        Ok(())
    }

    pub(super) fn publish(self, package: Option<(&str, &str, &str)>) -> Result<Manifest> {
        let created_at = self.now.format("%Y-%m-%d %H:%M").to_string();
        let stamp = self.now.format("%Y%m%d_%H%M%S");
        let (name, pkg_title, version) = package.unwrap_or_default();
        let (prefix, kind, title) = if package.is_some() {
            let safe = regex::Regex::new(r"[^A-Za-z0-9_.-]+")?
                .replace_all(name, "_")
                .replace("..", "_");
            (
                format!("rb_{safe}_{stamp}"),
                "rollback",
                pkg_title.to_string(),
            )
        } else {
            (
                format!("cfg_{stamp}"),
                "config",
                format!("配置快照 {created_at}"),
            )
        };
        let lock = File::open(&self.parent)?;
        lock.lock()?;
        let mut id = prefix.clone();
        let mut n = 1;
        while self.parent.join(&id).try_exists()? {
            id = format!("{prefix}_{n:04}");
            n += 1;
        }
        let m = Manifest {
            id,
            kind: kind.into(),
            title,
            pkg_name: name.into(),
            pkg_title: pkg_title.into(),
            version: version.into(),
            created_at,
            created_ts: self.now.timestamp(),
            file_count: self.files.len(),
            total_bytes: self.files.iter().map(|e| e.size).sum(),
            files: self.files,
        };
        let mut manifest = File::create_new(self.stage.path().join("manifest.json"))?;
        serde_json::to_writer_pretty(&mut manifest, &m)?;
        manifest.sync_all()?;
        renameat_with(
            CWD,
            self.stage.path(),
            CWD,
            self.parent.join(&m.id),
            RenameFlags::NOREPLACE,
        )
        .context("无法发布快照")?;
        Ok(m)
    }
}

pub(crate) fn rollback(
    f: &mut FtpStream,
    name: &str,
    title: &str,
    version: &str,
    existing: &[(&str, u64)],
) -> Result<String> {
    if existing.is_empty() {
        return Ok(String::new());
    }
    progress(format!("更新前正在备份旧版 {title}..."), 58.0)?;
    let mut writer = Writer::new("rollbacks")?;
    for &(path, size) in existing {
        writer.add(f, path, size)?;
    }
    let manifest = writer.publish(Some((name, title, version)))?;
    Ok(manifest.id)
}

// Retain the new rollback and the two most recent previous versions. Only
// prune after a successful install and receipt commit.
pub(crate) fn retain_rollbacks(name: &str, current: &str) -> Result<()> {
    if current.is_empty() {
        return Ok(());
    }
    let dir = root()?.join("rollbacks");
    let lock = File::open(&dir)?;
    lock.lock()?;
    let mut previous = summaries(&dir)?;
    previous.retain(|v| v["id"] != current && v["kind"] == "rollback" && v["pkg_name"] == name);
    previous.sort_by(|a, b| {
        b["created_ts"]
            .as_i64()
            .cmp(&a["created_ts"].as_i64())
            .then_with(|| b["id"].as_str().cmp(&a["id"].as_str()))
    });
    for entry in previous.iter().skip(2) {
        if let Some(id) = entry["id"].as_str().filter(|id| id.starts_with("rb_")) {
            fs::remove_dir_all(dir.join(id))?;
        }
    }
    Ok(())
}
