mod manage;
mod package;
mod sd;
use crate::{cli::Cli, config};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Local};
pub use manage::{install, preview, uninstall};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

const CATALOG: &str = "https://raw.githubusercontent.com/HerXayah/brewstore-repo/main/catalog.json";
const RELEASE: &str = "https://api.github.com/repos/Hinoaaaaaf212/SeedSwap/releases?per_page=1";
const MAX_JSON: u64 = 32 * 1024 * 1024;

fn cache() -> Result<PathBuf> {
    let dir = config::home()?.join("Library/Caches/NS2RomTool");
    ensure!(!dir.is_symlink(), "缓存目录不能是符号链接");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
fn save(path: &Path, value: &Value) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().context("无效缓存路径")?)?;
    serde_json::to_writer(&mut temp, value)?;
    temp.persist(path)?;
    Ok(())
}
fn load(path: &Path) -> Result<Value> {
    ensure!(!path.is_symlink(), "不允许缓存符号链接");
    let file = fs::File::open(path)?;
    ensure!(file.metadata()?.len() <= MAX_JSON, "缓存文件过大");
    Ok(serde_json::from_reader(file)?)
}
pub fn favorite(name: &str, on: bool) -> Result<Value> {
    let dir = cache()?;
    let path = dir.join("store_favorites.json");
    let lock = fs::File::open(&dir)?;
    lock.lock()?;
    let mut favs: BTreeSet<String> = if path.try_exists()? {
        serde_json::from_value(load(&path)?)?
    } else {
        BTreeSet::new()
    };
    if on {
        favs.insert(name.into());
    } else {
        favs.remove(name);
    }
    save(&path, &json!(favs))?;
    Ok(json!({"ok":true,"name":name,"is_favorite":on}))
}
fn stats(dir: &Path) -> Result<(u64, u64)> {
    let mut bytes = 0;
    let mut files = 0;
    ensure!(!dir.is_symlink(), "不允许缓存符号链接");
    if dir.try_exists()? {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                let (b, n) = stats(&entry.path())?;
                bytes += b;
                files += n;
            } else if kind.is_file() {
                bytes += entry.metadata()?.len();
                files += 1;
            }
        }
    }
    Ok((bytes, files))
}
pub fn clear() -> Result<Value> {
    let cache = cache()?;
    let lock = fs::File::open(&cache)?;
    lock.lock()?;
    let dir = cache.join("store_downloads");
    let sources = cache.join("store_sources");
    ensure!(!sources.is_symlink(), "不允许缓存符号链接");
    let (bytes, count) = stats(&dir)?;
    if dir.try_exists()? {
        fs::remove_dir_all(dir)?;
    }
    if sources.try_exists()? {
        fs::remove_dir_all(sources)?;
    }
    Ok(json!({"ok":true,"freed_bytes":bytes,"removed_files":count}))
}
fn fetch(path: &Path, url: &str, refresh: bool) -> Result<Value> {
    let old = load(path).ok();
    if !refresh
        && path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() < 21600)
    {
        if let Some(v) = old.as_ref() {
            return Ok(v.clone());
        }
    }
    let request = || -> Result<Value> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("NS2Dock/1.0")
            .https_only(true)
            .timeout(Duration::from_secs(20))
            .build()?;
        let mut data = vec![];
        client
            .get(url)
            .send()?
            .error_for_status()?
            .take(MAX_JSON + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= MAX_JSON, "目录过大");
        let mut v: Value = serde_json::from_slice(&data)?;
        if url == RELEASE {
            v = v
                .as_array_mut()
                .and_then(|items| items.first_mut())
                .context("未找到 GitHub Release")?
                .take();
            ensure!(v.is_object(), "无效的 Release")
        } else {
            ensure!(
                v["packages"].as_array().is_some_and(|a| !a.is_empty()),
                "社区目录为空"
            );
        }
        save(path, &v)?;
        Ok(v)
    };
    request().or_else(|e| old.ok_or(e))
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn fallback<'a>(s: &'a str, other: &'a str) -> &'a str {
    if s.is_empty() {
        other
    } else {
        s
    }
}
fn number(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| text(v).parse().ok())
        .unwrap_or_default()
}
fn seed(release: &Value) -> Value {
    let stamp = text(&release["published_at"]);
    let ts = DateTime::parse_from_rfc3339(stamp)
        .map(|t| t.timestamp())
        .unwrap_or(0);
    let asset = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| text(&a["name"]).to_lowercase().contains("seedswap.nro"))
        .unwrap_or(&Value::Null);
    json!({
    "name":"seedswap","title":"SeedSwap","author":"Hinoaaaaaf212",
    "description":"Switch 1 / Switch 2 游戏 HOME 桌面直装与管理工具。",
    "version":fallback(text(&release["tag_name"]),"v1.13.0"),"category":"uti",
    "asset":"seedswap.nro","target":"sdmc:/switch","size":number(&asset["size"]),
    "release_sha256":text(&asset["digest"]).strip_prefix("sha256:").unwrap_or_default(),
    "published":ts,"published_str":stamp.chars().take(10).collect::<String>(),
    "url":"https://github.com/Hinoaaaaaf212/SeedSwap","download_url":text(&asset["browser_download_url"]),
    "changelog":text(&release["body"]).trim().lines().take(8).collect::<Vec<_>>().join("\n")
    })
}
fn target(raw: &str, name: &str) -> String {
    let t = raw.trim();
    let t = if t.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("sdmc:")) {
        &t[5..]
    } else {
        t
    };
    if t.is_empty() {
        format!("/switch/{name}")
    } else {
        format!("/{}", t.trim_matches('/'))
    }
}
pub fn catalog(cli: &Cli, refresh: bool, scan: bool) -> Result<Value> {
    let dir = cache()?;
    let mut raw = fetch(&dir.join("brewstore_catalog.json"), CATALOG, refresh)
        .context("无法获取 Brewstore 社区目录")?;
    let packages = raw["packages"].as_array_mut().context("社区目录格式无效")?;
    if !packages.iter().any(|p| p["name"] == "seedswap") {
        packages.push(seed(
            &fetch(&dir.join("seedswap_release.json"), RELEASE, refresh).unwrap_or_default(),
        ));
    }
    let favorites = load(&dir.join("store_favorites.json")).unwrap_or_default();
    let receipts = load(&dir.join("store_receipts.json")).unwrap_or_default();
    let zh: Value = serde_json::from_str(include_str!("../../core/store_zh_cn.json"))?;
    let downloads = dir.join("store_downloads");
    let (bytes, count) = stats(&downloads)?;
    let sd = if scan {
        sd::Card::read(cli).unwrap_or_default()
    } else {
        sd::Card::default()
    };
    let mut items = vec![];
    for p in packages {
        let name = text(&p["name"]);
        if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\']) {
            continue;
        }
        let asset = text(&p["asset"]);
        let ext = Path::new(asset)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let system = package::system(p);
        let auto = !system
            && !text(&p["download_url"]).is_empty()
            && matches!(ext.as_str(), "zip" | "nro" | "1" | "0");
        let file = Path::new(asset)
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| format!("{name}.bin").into());
        let cached = downloads.join(name).join(file).is_file();
        let receipt = &receipts[name];
        let dst = target(text(&p["target"]), name);
        let title = fallback(text(&p["title"]), name);
        let desc = text(&p["description"]);
        let ts = p["published"].as_f64().unwrap_or(0.0) as i64;
        let mut date = text(&p["published_str"]).to_owned();
        if date.is_empty() && ts > 0 {
            if let Some(dt) = DateTime::from_timestamp(ts, 0) {
                date = dt.with_timezone(&Local).format("%Y-%m-%d").to_string();
            }
        }
        let mut item = json!({
        "name":name,"title":fallback(text(&zh[name][0]),title),"orig_title":title,
        "author":text(&p["author"]),"description":fallback(text(&zh[name][1]),desc),"orig_description":desc,
        "version":text(&p["version"]),"category":fallback(text(&p["category"]),"app"),"asset":asset,
        "asset_type":match ext.as_str(){"zip"=>"zip","nro"=>"nro",_=>"other"},
        "target":dst,"size":number(&p["size"]),"sha256":text(&p["sha256"]).to_lowercase(),
        "published":date,"published_ts":ts,"url":text(&p["url"]),"download_url":text(&p["download_url"]),
        "icon":text(&p["icon"]),"changelog":text(&p["changelog"]),
        "depends":p["depends"].as_array().cloned().unwrap_or_default(),
        "is_system":system,"can_install":auto,
        "is_favorite":favorites.as_array().is_some_and(|a|a.iter().any(|v|v==name)),
        "is_cached":cached,"has_receipt":!receipt.is_null()
        });
        sd.annotate(&mut item, receipt);
        items.push(item);
    }
    Ok(
        json!({"ok":true,"ftp_connected":sd.connected(),"total_count":items.len(),"cache_bytes":bytes,
 "cache_files":count,"plugin_status":sd.plugins,"items":items}),
    )
}
