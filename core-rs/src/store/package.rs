use super::{cache, fallback, fetch, load, number, save, seed, target, text, CATALOG, RELEASE};
use crate::{emit, ftp, rom::junk};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zip::ZipArchive;

pub(super) fn system(pkg: &Value) -> bool {
    pkg["system"] == true
        || matches!(
            text(&pkg["name"]),
            "kaihen" | "kaihen-libs" | "okaihen" | "chlorine"
        )
}

pub(super) fn progress(step: impl AsRef<str>, pct: f64) -> Result<()> {
    emit(
        &json!({"event":"progress", "step":step.as_ref(), "pct":(pct * 10.0).round_ties_even() / 10.0}),
    )
}

fn component(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
}

pub(super) fn safe_path(path: &str) -> Result<()> {
    ensure!(
        path.starts_with('/')
            && path[1..].split('/').all(component)
            && ftp::normalize(path)? == path,
        "无效的 SD 文件路径：{path}"
    );
    Ok(())
}

pub(super) struct Package {
    pub name: String,
    pub title: String,
    pub version: String,
    pub asset: String,
    pub target: String,
    pub system: bool,
    raw: Value,
}

impl Package {
    pub fn find(name: &str) -> Result<Self> {
        ensure!(component(name), "无效的软件包名称");
        let dir = cache()?;
        let raw = if name == "seedswap" {
            seed(&fetch(&dir.join("seedswap_release.json"), RELEASE, false).unwrap_or_default())
        } else {
            let mut catalog = fetch(&dir.join("brewstore_catalog.json"), CATALOG, false)
                .context("无法获取 Brewstore 社区目录")?;
            catalog["packages"]
                .as_array_mut()
                .and_then(|items| items.iter_mut().find(|p| p["name"] == name))
                .with_context(|| format!("商店目录中未找到软件包：{name}"))?
                .take()
        };
        let asset = Path::new(text(&raw["asset"]))
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name}.bin"));
        ensure!(component(&asset), "无效的资源名称");
        let target = target(text(&raw["target"]), name);
        if target != "/" {
            safe_path(&target)?;
        }
        Ok(Self {
            name: name.into(),
            title: fallback(text(&raw["title"]), name).into(),
            version: text(&raw["version"]).into(),
            asset,
            target,
            system: system(&raw),
            raw,
        })
    }

    // Releases without a published digest may reuse an asset name across
    // versions. Pin the cache to this exact release and to the downloaded
    // bytes. Keep these records outside the user-visible download counts.
    fn source_record(&self, cache: &Path) -> Result<PathBuf> {
        let dir = cache.join("store_sources");
        ensure!(!dir.is_symlink(), "不允许缓存符号链接");
        let id = Sha256::digest(self.name.as_bytes());
        Ok(dir.join(format!("{id:x}.json")))
    }

    fn source_matches(&self, cache: &Path, sha: &str) -> Result<bool> {
        let record = self.source_record(cache)?;
        Ok(load(&record).is_ok_and(|data| data == self.source(sha)))
    }

    fn source(&self, sha: &str) -> Value {
        let url = text(&self.raw["download_url"]);
        json!({
            "version":self.version,"asset":self.asset,"sha256":sha,
            "size":number(&self.raw["size"]),
            "url_sha256":format!("{:x}", Sha256::digest(url.as_bytes()))
        })
    }

    pub fn download(&self) -> Result<Asset> {
        let url = text(&self.raw["download_url"]);
        ensure!(
            !url.is_empty(),
            "{} 没有直接下载链接，请打开 GitHub 主页手动安装",
            self.title
        );
        let expected = if self.name == "seedswap" {
            text(&self.raw["release_sha256"])
        } else {
            text(&self.raw["sha256"])
        }
        .to_ascii_lowercase();
        ensure!(
            expected.is_empty()
                || (expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit())),
            "软件包 SHA-256 格式无效"
        );
        let cache = cache()?;
        let dir = cache.join("store_downloads");
        let sub = dir.join(&self.name);
        let path = sub.join(&self.asset);
        ensure!(
            !dir.is_symlink() && !sub.is_symlink() && !path.is_symlink(),
            "不允许缓存符号链接"
        );
        fs::create_dir_all(&sub)?;
        if path.is_file() {
            progress("命中 Mac 本地缓存，正在校验 SHA-256...", 20.0)?;
            let mut file = File::open(&path)?;
            let mut hash = Sha256::new();
            io::copy(&mut file, &mut hash)?;
            let sha = format!("{:x}", hash.finalize());
            if expected == sha || (expected.is_empty() && self.source_matches(&cache, &sha)?) {
                file.rewind()?;
                return Ok(Asset {
                    file,
                    sha,
                    cached: true,
                });
            }
        }
        progress(format!("正在从 GitHub 下载 {}...", self.asset), 15.0)?;
        let client = reqwest::blocking::Client::builder()
            .user_agent("NS2Dock/1.0")
            .https_only(expected.is_empty())
            .timeout(Duration::from_secs(120))
            .build()?;
        let mut response = client.get(url).send()?.error_for_status()?;
        let total = response
            .content_length()
            .unwrap_or_else(|| number(&self.raw["size"]).max(0) as u64);
        let is_zip = self.asset.to_ascii_lowercase().ends_with(".zip");
        ensure!(
            is_zip || total < 1 << 32,
            "{} 超过 4 GiB，FAT32 卡无法写入",
            self.asset
        );
        let mut temp = tempfile::NamedTempFile::new_in(&sub)?;
        let mut hash = Sha256::new();
        let mut buf = vec![0; 256 * 1024];
        let mut got = 0;
        let mut last: Option<Instant> = None;
        loop {
            let n = response.read(&mut buf)?;
            if n == 0 {
                break;
            }
            got += n as u64;
            ensure!(
                is_zip || got < 1 << 32,
                "{} 超过 4 GiB，FAT32 卡无法写入",
                self.asset
            );
            hash.update(&buf[..n]);
            temp.write_all(&buf[..n])?;
            if last.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
                last = Some(Instant::now());
                let pct = if total == 0 {
                    35.0
                } else {
                    15.0 + 45.0 * got as f64 / total as f64
                };
                progress(
                    format!(
                        "正在下载 {} ({:.1} MiB)...",
                        self.asset,
                        got as f64 / 1048576.0
                    ),
                    pct.min(60.0),
                )?;
            }
        }
        let sha = format!("{:x}", hash.finalize());
        let advertised = number(&self.raw["size"]);
        ensure!(
            got > 0 && (advertised <= 0 || !expected.is_empty() || got == advertised as u64),
            "下载文件长度与发布记录不符"
        );
        if !expected.is_empty() && expected != sha {
            bail!("SHA-256 校验失败！官方期望 {}...，实际下载 {}...（文件可能已更新或损坏，请刷新商店目录）",
                &expected[..16],&sha[..16]);
        }
        temp.rewind()?;
        let file = temp.persist(path)?;
        if expected.is_empty() {
            let record = self.source_record(&cache)?;
            fs::create_dir_all(record.parent().context("缓存目录无效")?)?;
            save(&record, &self.source(&sha))?;
        }
        Ok(Asset {
            file,
            sha,
            cached: false,
        })
    }

    fn zip_path(&self, name: &str, raw_root: bool) -> Option<String> {
        let mut rel = name.trim_start_matches('/');
        if rel.split('/').any(|part| !component(part) || junk(part)) {
            return None;
        }
        let strip = text(&self.raw["stripPrefix"]).trim_start_matches('/');
        rel = rel.strip_prefix(strip)?.trim_start_matches('/');
        if rel.is_empty() || !rel.is_ascii() || rel.split('/').any(|part| !component(part)) {
            return None;
        }
        if let Some(only) = self.raw["extractOnly"].as_array() {
            if !only.is_empty()
                && !only
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|part| rel.starts_with(part))
            {
                return None;
            }
        }
        let root = if raw_root && text(&self.raw["target"]).trim().is_empty() {
            "/"
        } else {
            &self.target
        };
        Some(ftp::child(root, rel))
    }

    pub fn stage(&self, asset: Asset, sync_hb: bool) -> Result<Stage> {
        let Asset {
            mut file,
            sha,
            cached,
        } = asset;
        let mut files = vec![];
        let lower = self.asset.to_ascii_lowercase();
        if !lower.ends_with(".zip") {
            let size = file.metadata()?.len();
            if lower.ends_with(".nro") {
                let mut buf = [0; 64];
                ensure!(
                    size >= 0x1000
                        && file.read_exact(&mut buf).is_ok()
                        && buf.windows(4).any(|w| w == b"NRO0"),
                    "下载的 NRO 文件头校验失败（非合法 NRO0）"
                );
            }
            ensure!(
                size < 1 << 32,
                "{} 超过 4 GiB，FAT32 卡无法写入",
                self.asset
            );
            files.push(Payload {
                path: ftp::child(&self.target, &self.asset),
                size,
                offset: 0,
            });
        } else {
            let mut zip = ZipArchive::new(file)?;
            let raw_root = zip.file_names().any(|name| {
                let path = name.trim_start_matches('/');
                !name.ends_with('/') && (path.starts_with("switch/") || path.starts_with("kaihen/"))
            });
            let mut spool = tempfile::tempfile()?;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i)?;
                if !entry.is_file() || entry.is_symlink() {
                    continue;
                }
                let Some(path) = self.zip_path(entry.name(), raw_root) else {
                    continue;
                };
                let size = entry.size();
                ensure!(size < 1 << 32, "{path} 超过 4 GiB，FAT32 卡无法写入");
                let offset = spool.stream_position()?;
                let copied = io::copy(&mut (&mut entry).take(size + 1), &mut spool)?;
                ensure!(copied == size, "ZIP 文件长度不符：{path}");
                files.push(Payload { path, size, offset });
            }
            ensure!(
                !files.is_empty(),
                "ZIP 压缩包内未匹配到可安装的 Switch 文件"
            );
            if sync_hb && self.name == "sphaira" {
                if let Some(item) = files
                    .iter()
                    .find(|e| e.path.to_ascii_lowercase().ends_with("/sphaira.nro"))
                {
                    let item = Payload {
                        path: "/hbmenu.nro".into(),
                        ..item.clone()
                    };
                    files.retain(|e| !e.path.eq_ignore_ascii_case("/hbmenu.nro"));
                    files.push(item);
                }
            }
            file = spool;
        }
        let mut unique = HashSet::new();
        for item in &files {
            safe_path(&item.path)?;
            ensure!(
                unique.insert(item.path.to_ascii_lowercase()),
                "安装包内有重复路径：{}",
                item.path
            );
        }
        Ok(Stage {
            sha,
            cached,
            files,
            reader: file,
        })
    }
}

pub(super) struct Asset {
    file: File,
    sha: String,
    cached: bool,
}
pub(super) struct Stage {
    pub sha: String,
    pub cached: bool,
    pub files: Vec<Payload>,
    pub reader: File,
}
#[derive(Clone)]
pub(super) struct Payload {
    pub path: String,
    pub size: u64,
    offset: u64,
}
impl Payload {
    pub fn protected(&self) -> bool {
        let ext = Path::new(&self.path)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        matches!(
            ext.as_str(),
            "ini"
                | "cfg"
                | "conf"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "sav"
                | "dat"
                | "txt"
                | "db"
                | "sqlite"
        )
    }
    pub fn open<'a>(&self, reader: &'a mut File) -> Result<impl Read + 'a> {
        reader.seek(SeekFrom::Start(self.offset))?;
        Ok(reader.take(self.size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_without_published_digest_is_release_specific() -> Result<()> {
        let cache = tempfile::tempdir()?;
        let mut pkg = Package {
            name: "demo".into(),
            title: "Demo".into(),
            version: "v1".into(),
            asset: "demo.nro".into(),
            target: "/switch/demo".into(),
            system: false,
            raw: json!({"download_url":"https://example.invalid/demo.nro","size":123}),
        };
        let digest = format!("{:x}", Sha256::digest(b"example"));
        assert!(!pkg.source_matches(cache.path(), &digest)?);
        let record = pkg.source_record(cache.path())?;
        fs::create_dir_all(record.parent().unwrap())?;
        save(&record, &pkg.source(&digest))?;
        assert!(pkg.source_matches(cache.path(), &digest)?);
        assert!(!pkg.source_matches(cache.path(), "changed")?);
        pkg.version = "v2".into();
        assert!(!pkg.source_matches(cache.path(), &digest)?);
        pkg.version = "v1".into();
        pkg.raw["download_url"] = json!("https://example.invalid/next/demo.nro");
        assert!(!pkg.source_matches(cache.path(), &digest)?);
        Ok(())
    }
}
