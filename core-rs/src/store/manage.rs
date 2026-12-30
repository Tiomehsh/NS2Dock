use super::{
    cache, fallback, load,
    package::{progress, safe_path, Package},
    save,
    sd::{is_kaihen_v1_or_newer, plugin_alt, plugin_subfolder},
    text,
};
use crate::{backup, cli::Cli, ftp};
use anyhow::{bail, ensure, Context, Result};
use chrono::Local;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashSet},
    fs::File,
    path::Path,
};
use suppaftp::FtpStream;

fn sync_hbmenu(f: &mut FtpStream) -> Result<bool> {
    let config = "/config/sphaira/config.ini";
    if ftp::optional_size(f, config)?.is_some_and(|size| size <= 1024 * 1024) {
        let data = ftp::read_limited(f, config, 1024 * 1024)?;
        if String::from_utf8_lossy(&data).lines().any(|s| {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "replace_hbmenu=1" | "replace_hbmenu = 1"
            )
        }) {
            return Ok(true);
        }
    }
    let Some(size) = ftp::optional_size(f, "/hbmenu.nro")?.filter(|n| *n > 0) else {
        return Ok(false);
    };
    if ftp::optional_size(f, "/switch/sphaira/sphaira.nro")? == Some(size) {
        return Ok(true);
    }
    if size >= 10 * 1024 * 1024 {
        return Ok(false);
    }
    let data = ftp::read_limited(f, "/hbmenu.nro", 10 * 1024 * 1024)?;
    Ok(regex::bytes::Regex::new(r"sphaira v[0-9]+\.[0-9]+")?.is_match(&data))
}

fn uses_plugin_subfolders(f: &mut FtpStream) -> bool {
    if let Ok(data) = ftp::optional_read(f, "/kaihen/system.json", 1048576) {
        if let Ok(v) = serde_json::from_slice::<Value>(&data) {
            if is_kaihen_v1_or_newer(text(&v["version"])) {
                return true;
            }
        }
    }
    false
}

fn remap_plugin_paths(f: Option<&mut FtpStream>, files: &mut [super::package::Payload]) {
    let Some(f) = f else { return };
    let v1 = uses_plugin_subfolders(f);
    for item in files {
        if let Some(sub) = plugin_subfolder(&item.path) {
            if v1 || ftp::optional_size(f, &sub).ok().flatten().is_some() {
                item.path = sub;
            }
        }
    }
}

fn receipts(path: &Path) -> Result<Value> {
    if !path.try_exists()? {
        return Ok(json!({}));
    }
    let data = load(path)?;
    ensure!(data.is_object(), "无效的安装记录");
    Ok(data)
}

pub fn preview(cli: &Cli, name: &str) -> Result<Value> {
    let pkg = Package::find(name)?;
    ensure!(
        !pkg.system,
        "{} 属于底层系统组件，为安全起见不支持自动写入，请点击 GitHub 主页核对说明后手动安装。",
        pkg.title
    );
    let asset = pkg.download()?;
    let mut ftp = ftp::connect(cli, 4).ok();
    progress("正在解析安装包目录结构...", 70.0)?;
    let sync = name == "sphaira"
        && ftp
            .as_mut()
            .is_some_and(|f| sync_hbmenu(f).unwrap_or(false));
    let mut staged = pkg.stage(asset, sync)?;
    remap_plugin_paths(ftp.as_mut(), &mut staged.files);
    progress("正在对比主机 SD 卡已有文件...", 85.0)?;
    let mut files = vec![];
    let (mut add, mut replace, mut protect, mut total) = (0, 0, 0, 0);
    for item in &staged.files {
        let size = ftp.as_mut().and_then(|f| f.size(&item.path).ok());
        let action = match size {
            None => {
                add += 1;
                "add"
            }
            Some(_) if item.protected() => {
                protect += 1;
                "protect"
            }
            Some(_) => {
                replace += 1;
                "replace"
            }
        };
        total += item.size;
        files.push(json!({"path":item.path,"size":item.size,"remote_size":size.unwrap_or(0),"action":action}));
    }
    Ok(json!({
        "event":"done", "ok":true,"name":name,"title":pkg.title,"version":pkg.version,
        "sha256":staged.sha,"from_cache":staged.cached,"ftp_connected":ftp.is_some(),
        "files":files,"add_count":add,"replace_count":replace,"protect_count":protect,"total_bytes":total
    }))
}

pub fn install(cli: &Cli, name: &str, overwrite: bool) -> Result<Value> {
    let pkg = Package::find(name)?;
    ensure!(
        !pkg.system,
        "{} 属于底层系统组件，禁止自动覆盖。",
        pkg.title
    );
    let dir = cache()?;
    let lock = File::open(&dir)?;
    lock.lock()?;
    let path = dir.join("store_receipts.json");
    let mut records = receipts(&path)?;
    let prev = fallback(text(&records[name]["version"]), "旧版");
    let asset = pkg.download()?;
    let mut f = ftp::connect(cli, 15)?;
    let sync = name == "sphaira" && sync_hbmenu(&mut f)?;
    let mut staged = pkg.stage(asset, sync)?;
    remap_plugin_paths(Some(&mut f), &mut staged.files);
    let mut existing = vec![];
    let mut skip = HashSet::new();
    for item in &staged.files {
        if let Some(len) = ftp::optional_size(&mut f, &item.path)? {
            if !overwrite && item.protected() {
                skip.insert(&item.path);
            } else {
                existing.push((item.path.as_str(), len));
            }
        }
    }
    let rollback = backup::rollback(&mut f, name, &pkg.title, prev, &existing)?;
    let mut dirs = HashSet::new();
    let mut written = vec![];
    let total = staged.files.len();
    for (n, item) in staged.files.iter().enumerate() {
        let remote = &item.path;
        if skip.contains(remote) {
            continue;
        }
        let idx = n + 1;
        progress(
            format!("[{idx}/{total}] 正在写入 {remote}..."),
            60.0 + idx as f64 * 35.0 / total as f64,
        )?;
        let parent = remote.rsplit_once('/').context("无效的文件路径")?.0;
        if dirs.insert(parent) {
            ftp::ensure_dir(&mut f, parent)?;
        }
        let sent = f.put_file(remote, &mut item.open(&mut staged.reader)?)?;
        let size = f.size(remote)? as u64;
        ensure!(
            sent == item.size && size == item.size,
            "上传校验失败 {remote}: local={} remote={size}",
            item.size
        );
        written.push(remote);
    }
    let all: BTreeSet<_> = staged.files.iter().map(|e| &e.path).collect();
    let nro: Vec<_> = all
        .iter()
        .filter(|p| p.to_ascii_lowercase().ends_with(".nro"))
        .collect();
    records[name] = json!({
        "name":name,"title":pkg.title,"version":pkg.version,"sha256":staged.sha,
        "installed_at":Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),"files":all,"nro_files":nro
    });
    save(&path, &records)?;
    backup::retain_rollbacks(name, &rollback)?;
    Ok(json!({
        "event":"done","ok":true,"name":name,"version":pkg.version,"written":written.len(),
        "protected_skipped":skip.len(),"rollback_id":rollback,"files":written
    }))
}

fn without_receipt(f: &mut FtpStream, pkg: &Package, only: bool) -> Result<Vec<String>> {
    if !pkg.asset.to_ascii_lowercase().ends_with(".zip") {
        return Ok(vec![ftp::child(&pkg.target, &pkg.asset)]);
    }
    // Shared directories contain unrelated apps. Scope deletion to archive members.
    if matches!(
        pkg.target.to_ascii_lowercase().as_str(),
        "/" | "/switch" | "/kaihen" | "/kaihen/bin" | "/kaihen/lib" | "/kaihen/plugins" | "/config"
    ) {
        let stage = pkg.stage(pkg.download()?, false)?;
        return Ok(stage
            .files
            .into_iter()
            .map(|e| e.path)
            .filter(|s| !only || s.to_ascii_lowercase().ends_with(".nro"))
            .collect());
    }
    Ok(ftp::list(f, &pkg.target)?
        .into_iter()
        .filter(|e| {
            e["is_dir"] == false
                && (!only || text(&e["name"]).to_ascii_lowercase().ends_with(".nro"))
        })
        .map(|e| ftp::child(&pkg.target, text(&e["name"])))
        .collect())
}

pub fn uninstall(cli: &Cli, name: &str, nro_only: bool) -> Result<Value> {
    if matches!(
        name.to_ascii_lowercase().as_str(),
        "sphaira" | "kaihen" | "kaihen-libs" | "okaihen"
    ) {
        bail!("为防止丢失桌面菜单或越狱环境，不允许自动卸载核心组件 {name}。");
    }
    let dir = cache()?;
    let lock = File::open(&dir)?;
    lock.lock()?;
    let path = dir.join("store_receipts.json");
    let mut records = receipts(&path)?;
    let rec = &records[name];
    let has_record = rec.is_object();
    let mut f = ftp::connect(cli, 10)?;
    let targets = if has_record {
        let key = if nro_only { "nro_files" } else { "files" };
        rec[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    } else {
        without_receipt(&mut f, &Package::find(name)?, nro_only)?
    };
    ensure!(!targets.is_empty(), "未找到可卸载的主机文件记录");
    for rp in &targets {
        safe_path(rp)?;
    }
    let mut deleted = vec![];
    let mut failed = vec![];
    for rp in &targets {
        let low = rp.to_ascii_lowercase();
        if low == "/hbmenu.nro"
            || low.starts_with("/kaihen/bin")
            || (nro_only && !low.ends_with(".nro"))
        {
            continue;
        }
        if f.rm(rp).is_ok() {
            deleted.push(rp);
        } else if let Some(alt) = plugin_alt(rp).filter(|alt| f.rm(alt).is_ok()) {
            // Also clean kaiHEN 1.0.0's auto-generated <plugin>.nsp alongside migrated .nso.
            if let Some(nsp) = alt.strip_suffix(".nso").map(|s| format!("{s}.nsp")) {
                let _ = f.rm(&nsp);
            }
            deleted.push(rp);
        } else {
            failed.push(rp);
        }
    }
    if has_record {
        let rem: Vec<_> = rec["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|p| !deleted.iter().any(|d| d.as_str() == *p))
            .map(str::to_owned)
            .collect();
        if rem.is_empty() || (!nro_only && failed.is_empty()) {
            records.as_object_mut().unwrap().remove(name);
        } else {
            let nro: Vec<_> = rem
                .iter()
                .filter(|p| p.to_ascii_lowercase().ends_with(".nro"))
                .collect();
            records[name]["nro_files"] = json!(nro);
            records[name]["files"] = json!(rem);
        }
        save(&path, &records)?;
    }
    if let Some(first) = failed.first() {
        bail!("无法删除 {first}，已保留未删除文件的安装记录")
    }
    Ok(json!({"ok":true,"name":name,"deleted":deleted,"nro_only":nro_only}))
}
