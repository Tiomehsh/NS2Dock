use crate::config;
use anyhow::{ensure, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::{cell::OnceCell, fs::File, io::Read, path::Path, time::Duration};

const VERSIONS: &str = "https://raw.githubusercontent.com/blawar/titledb/master/versions.json";
const MAX_DB: u64 = 128 * 1024 * 1024;

#[derive(Default)]
pub struct Database {
    versions: OnceCell<Value>,
    client: OnceCell<reqwest::blocking::Client>,
}

fn load(path: &Path) -> Option<Value> {
    let f = File::open(path).ok()?;
    if path.is_symlink() || f.metadata().ok()?.len() > MAX_DB {
        return None;
    }
    serde_json::from_reader(std::io::BufReader::new(f)).ok()
}
fn save(path: &Path, data: &Value) -> Result<()> {
    let parent = path.parent().unwrap();
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut f, data)?;
    f.persist(path)?;
    Ok(())
}
impl Database {
    fn get(&self, url: &str, timeout: u64) -> Result<reqwest::blocking::Response> {
        if self.client.get().is_none() {
            let client = reqwest::blocking::Client::builder()
                .https_only(true)
                .user_agent("NS2Dock/1.0")
                .build()?;
            let _ = self.client.set(client);
        }
        Ok(self
            .client
            .get()
            .unwrap()
            .get(url)
            .timeout(Duration::from_secs(timeout))
            .send()?
            .error_for_status()?)
    }

    fn versions(&self, path: &Path) -> Value {
        let fresh = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() < 86400);
        if !fresh {
            let fetch = || -> Result<Value> {
                let mut data = Vec::new();
                self.get(VERSIONS, 10)?
                    .take(MAX_DB + 1)
                    .read_to_end(&mut data)?;
                ensure!(
                    data.len() > 10000 && (data.len() as u64) <= MAX_DB,
                    "无效的 TitleDB 大小"
                );
                let db: Value = serde_json::from_slice(&data)?;
                ensure!(db.is_object(), "TitleDB 格式无效");
                let _ = save(path, &db);
                Ok(db)
            };
            if let Ok(db) = fetch() {
                return db;
            }
        }
        load(path).unwrap_or_default()
    }

    fn name(&self, path: &Path, tid: &str, base: &str) -> Result<String> {
        if let Some(data) = load(path) {
            if let Some(name) = data[tid].as_str() {
                return Ok(name.into());
            }
        }
        let title = Regex::new(r"(?s)<title>\s*(.*?)\s*</title>")?;
        for id in [tid, base] {
            let mut data = Vec::new();
            self.get(&format!("https://tinfoil.io/Title/{id}"), 5)?
                .take(16384)
                .read_to_end(&mut data)?;
            let html = String::from_utf8_lossy(&data);
            if let Some(m) = title.captures(&html) {
                let name = m[1].trim();
                if !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "" | "tinfoil" | "not found" | "error" | "404"
                ) {
                    let cache = || -> Result<()> {
                        let lock = File::open(path.parent().unwrap())?;
                        lock.lock()?;
                        let mut current = load(path)
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({}));
                        current[tid] = json!(name);
                        save(path, &current)
                    };
                    let _ = cache();
                    return Ok(name.into());
                }
            }
            if base == tid {
                break;
            }
        }
        Ok(String::new())
    }

    pub fn lookup(&self, tid: &str) -> Result<(String, Option<u64>)> {
        if tid.is_empty() {
            return Ok((String::new(), None));
        }
        ensure!(tid.len() == 16, "标题编号无效");
        let base = format!("{:016X}", u64::from_str_radix(tid, 16)? & !0xfff);
        let dir = config::home()?.join("Library/Caches/NS2RomTool");
        ensure!(!dir.is_symlink(), "缓存目录不能是符号链接");
        std::fs::create_dir_all(&dir)?;
        let versions = self
            .versions
            .get_or_init(|| self.versions(&dir.join("versions.json")));
        let version = [&base, tid]
            .into_iter()
            .find_map(|id| {
                versions[id.to_ascii_lowercase()]
                    .as_object()
                    .filter(|m| !m.is_empty())
            })
            .and_then(|m| m.keys().filter_map(|k| k.parse::<u64>().ok()).max());
        let name = self
            .name(&dir.join("titles_cache.json"), tid, &base)
            .unwrap_or_default();
        Ok((name, version))
    }
}
