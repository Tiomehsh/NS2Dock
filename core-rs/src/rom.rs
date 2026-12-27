mod container;
mod crypto;
pub mod export;
mod metadata;
mod nup;
mod titledb;

use crate::{cli::Cli, config};
use anyhow::{ensure, Result};
use container::Container;
use crypto::Keys;
use metadata::{Check, Scan};
use regex::Regex;
use serde_json::{json, Value};
use std::{
    cell::OnceCell,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::LazyLock,
};

static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]").unwrap());
static PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)").unwrap());
static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([a-fA-F0-9]{16})\]").unwrap());
static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[v([0-9]+)\]").unwrap());

fn ascii_or(raw: &str, fallback: &str) -> String {
    let untagged = TAGS.replace_all(raw, " ");
    let bare = PARENS.replace_all(&untagged, " ");
    let mut out = String::new();
    for part in bare
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        out.push_str(&part[..1].to_ascii_uppercase());
        out.push_str(&part[1..]);
        if out.len() >= 48 {
            out.truncate(48);
            break;
        }
    }
    if out.is_empty() {
        fallback.into()
    } else {
        out
    }
}

pub fn junk(name: &str) -> bool {
    name.starts_with("._") || matches!(name, ".DS_Store" | "__MACOSX" | "Thumbs.db" | "desktop.ini")
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn tags(name: &str) -> Result<(String, i64)> {
    let tid = ID
        .captures(name)
        .map(|c| c[1].to_ascii_uppercase())
        .unwrap_or_default();
    let version = VERSION
        .captures(name)
        .map(|c| c[1].parse::<i64>())
        .transpose()?
        .unwrap_or(0);
    Ok((tid, version))
}

fn recommended(ascii: &str, tid: &str, version: impl std::fmt::Display, ext: &str) -> String {
    if tid.is_empty() {
        format!("{ascii}.{ext}")
    } else {
        format!("{ascii}[{tid}][v{version}].{ext}")
    }
}

// Keep Swift's non-optional fields present on every error item, so a bad file
// does not hide the rest of a batch.
fn error(path: &Path, size: u64, ext: &str, verdict: &str, reason: &str) -> Value {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    json!({
        "path":path,"filename":name,"size":size,"format":ext,"game_name":name,
        "display_version":"","primary_title_id":"","primary_version":0,"primary_kind":"",
        "status":"error","verdict":verdict,"issues":[reason],"warnings":[],"titles":[],
        "recommended_name":"","push_rank":0
    })
}

fn compressed(path: &Path, ext: &str, size: u64) -> Result<Value> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let title = ascii_or(
        &path.file_stem().unwrap_or_default().to_string_lossy(),
        "Game",
    );
    let (tid, version) = tags(&name)?;
    let rec = recommended(&title, &tid, version, ext);
    let rank = match u64::from_str_radix(&tid, 16).unwrap_or_default() & 0xfff {
        0 => 0,
        0x800 => 1,
        _ => 2,
    };
    let fmt = format!(".{}", ext.to_ascii_uppercase());
    let mut warnings = vec![format!(
        "{fmt} 为压缩格式，暂不深度解密 NCA；请确保来源为原版带 Ticket 压缩包"
    )];
    if name != rec {
        warnings.push(format!("建议规范名：{rec}"))
    }
    Ok(json!({
        "path":path,"filename":name,"size":size,"format":ext,
        "game_name":title,"display_version":"","primary_title_id":tid,"primary_version":version,
        "primary_kind":(["Application","Patch","AddOnContent"][rank]),
        "has_ticket":null,"rsa_status":"skipped","rsa_detail":"压缩格式跳过深度验签",
        "restorable_with_dist1":false,"multi_content":false,"has_bundled_dlc":false,
        "status":"warn","verdict":format!("{fmt} 压缩包（可直推，但未验内部签名）"),
        "issues":[],"titles":[],"warnings":warnings,"recommended_name":rec,"push_rank":rank
    }))
}

#[derive(Default)]
pub struct Inspector {
    key_path: Option<PathBuf>,
    keys: OnceCell<Keys>,
    db: titledb::Database,
}

impl Inspector {
    pub fn new(cli: &Cli) -> Self {
        Self {
            key_path: config::keys(cli),
            ..Self::default()
        }
    }
    fn keys(&self) -> Result<&Keys> {
        if self.keys.get().is_none() {
            let _ = self.keys.set(Keys::load(self.key_path.as_deref())?);
        }
        Ok(self.keys.get().unwrap())
    }
    fn describe(&self, path: &Path, fmt: &str, size: u64, info: &Scan) -> Value {
        let basename = path.file_name().unwrap_or_default().to_string_lossy();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (primary, version, rank) = info.primary();
        let tid = primary.map_or("", |t| t.title_id.as_str());
        let kind = primary.map_or("Unknown", |t| t.kind.as_str());
        let (title_db, latest) = self.db.lookup(tid).unwrap_or_default();
        let name = |key: &str| info.names.get(key).map(String::as_str).unwrap_or_default();
        let first = |items: &[&str]| {
            items
                .iter()
                .find(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        let display = first(&[
            name("zh-Hans"),
            name("zh-Hant"),
            name("en-US"),
            name("en-GB"),
            &title_db,
            name("ja"),
            &stem,
        ]);
        let ascii_title = if title_db.is_ascii() { &title_db } else { "" };
        let ascii = ascii_or(
            &first(&[name("en-US"), name("en-GB"), ascii_title, &stem]),
            "SwitchGame",
        );
        let rec = recommended(&ascii, tid, version, fmt);
        let mut issues = info.issues.clone();
        let mut warnings = vec![];
        let (rsa, detail) = info.signature();
        let plan = info.plan();
        let summary = plan.map_or("", |p| p.summary.as_str());
        let restore_dist = info
            .checks
            .iter()
            .any(|(_, v)| matches!(v,Check::Restorable(p) if p.orig_dist==1&&p.cur_dist==0));
        let count = |k: &str| info.titles.iter().filter(|t| t.kind == k).count();
        let app = count("Application") > 0;
        let dlc = count("AddOnContent");
        let bundled = app && dlc > 0;
        let multi = info.titles.len() > 1;
        if rsa == "restorable" {
            issues.push(format!("当前 NCA 头部已被修改导致原厂 RSA 签名失效（{summary}），直接推送会无法启动；但正文完好，点击「一键无损洗白」即可 100% 还原为任天堂原厂签名通过的规范包！"));
        } else if info.programs > 0 && !info.has_rights && !info.has_cart {
            issues.push("致命坑包（无 Ticket + dist=0 + 原签名失效）：SeedSwap Add Home 会跳过 codeinfo（code_infos=0），安装后桌面必报「无法启动软件」！建议换用原版带 .tik/.cert 的独立 .nsp 分包。".into());
        } else if rsa == "invalid" {
            issues.push("Program NCA 的原版 RSA-2048 签名校验未通过且无法还原（正文被魔改或去票据重打包），Switch 2 Loader 校验大概率会报「无法启动软件」或闪退，建议换原版干净包。".into());
        }
        if bundled {
            warnings.push(format!("单文件整合包内置了 {dlc} 个 DLC：SeedSwap Add Home 不会自动安装整合包里的 DLC，请使用「一键规范化/拆包」拆成独立文件再分步安装。"));
        } else if multi && app && count("Patch") > 0 {
            warnings.push(
                "单文件内合并了本体 + 升级补丁（如需独立管理或含降级签名，可一键规范化拆包）"
                    .into(),
            );
        }
        if let Some(v) =
            latest.filter(|v| *v > version as u64 && matches!(kind, "Application" | "Patch"))
        {
            warnings.push(format!(
                "TitleDB 提示：该游戏官方存在更新补丁（最新整数版本 v{v}，当前 v{version}）"
            ));
        }
        if basename != rec {
            warnings.push(format!(
                "文件名不符合 SeedSwap 纯 ASCII 双括号规范，推送或洗白时将规范命名为：{rec}"
            ));
        }
        let normalize = info.unreadable_headers == 0
            && info.programs == info.checks.len()
            && (rsa == "restorable" || (bundled && matches!(rsa, "valid" | "none")));
        let (status, verdict) = if !issues.is_empty() {
            let message = if rsa == "restorable" {
                format!("可一键无损洗白：还原原厂签名（{summary}）后即可推送")
            } else {
                "拦截：检测到不兼容 SeedSwap Add Home 的问题".into()
            };
            ("error", message)
        } else if !warnings.is_empty() {
            ("warn", "可推送（有注意事项，请看下方提示）".into())
        } else {
            ("ok", "体检通过：原版干净包，可直接推送 SeedSwap".into())
        };
        json!({
           "path":path,"filename":basename,"size":size,"format":fmt,
           "game_name":display,"ascii_name":ascii,"display_version":info.display_version,
           "primary_title_id":tid,"primary_version":version,"primary_kind":kind,
           "has_ticket":info.tickets>0||info.has_rights,"ticket_count":info.tickets,
           "cert_count":info.certs,"has_cart_dist":info.has_cart,"rsa_status":rsa,"rsa_detail":detail,
           "restorable_with_dist1":restore_dist,"restore_plan":plan,"can_normalize":normalize,
           "titledb_name":title_db,"latest_official_ver":latest,"multi_content":multi,"has_bundled_dlc":bundled,
           "status":status,"verdict":verdict,"issues":issues,"warnings":warnings,"titles":info.titles,
           "recommended_name":rec,"push_rank":rank
        })
    }

    pub fn inspect(&self, path: &Path) -> Result<Value> {
        let path = std::path::absolute(path)?;
        let ext = extension(&path);
        if !path.is_file() {
            return Ok(error(&path, 0, &ext, "文件不存在", "文件不存在"));
        }
        let size = path.metadata()?.len();
        if matches!(ext.as_str(), "nsz" | "xcz") {
            return compressed(&path, &ext, size);
        }
        let f = File::open(&path)?;
        if ext == "nup" {
            return nup::inspect(&f, &path, size);
        }
        let keys = self.keys()?;
        if keys.xts().is_none() {
            let p = self
                .key_path
                .as_deref()
                .and_then(Path::to_str)
                .unwrap_or("无");
            return Ok(error(
                &path,
                size,
                &ext,
                "未找到有效的 prod.keys",
                &format!("未找到 header_key（检查路径：{p}）"),
            ));
        }
        let Ok(container) = Container::read(&f) else {
            let mut item = error(
                &path,
                size,
                "unknown",
                "无法识别的 ROM 容器或文件已损坏",
                "不是有效的 NSP (PFS0) 或 XCI (HEAD/secure) 文件",
            );
            item["recommended_name"] =
                json!(path.file_name().unwrap_or_default().to_string_lossy());
            return Ok(item);
        };
        let scan = Scan::read(&f, &container, keys)?;
        Ok(self.describe(&path, container.format(), size, &scan))
    }
    fn collect(&self, path: &Path, items: &mut Vec<Value>) -> Result<()> {
        if !path.is_dir() {
            items.push(self.inspect(path)?);
            return Ok(());
        }
        let mut files = vec![];
        let mut dirs = vec![];
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if junk(&entry.file_name().to_string_lossy()) {
                continue;
            }
            let ty = entry.file_type()?;
            if ty.is_dir() {
                dirs.push(entry.path())
            } else if ty.is_file()
                && matches!(
                    extension(&entry.path()).as_str(),
                    "nsp" | "xci" | "nup" | "nsz" | "xcz"
                )
            {
                files.push(entry.path());
            }
        }
        files.sort();
        for file in files {
            items.push(self.inspect(&file)?)
        }
        for dir in dirs {
            self.collect(&dir, items)?
        }
        Ok(())
    }
    pub fn inspect_all(&self, paths: &[PathBuf]) -> Result<Value> {
        let mut items = vec![];
        for path in paths {
            self.collect(path, &mut items)?
        }
        Ok(json!({"ok":true,"items":items}))
    }
    pub fn rename(&self, path: &Path) -> Result<Value> {
        let item = self.inspect(path)?;
        let name = item["recommended_name"].as_str().unwrap_or_default();
        ensure!(!name.is_empty(), "无法生成规范文件名");
        let src = std::path::absolute(path)?;
        ensure!(src.symlink_metadata()?.is_file(), "只允许重命名普通文件");
        let dst = src.with_file_name(name);
        if src != dst {
            ensure!(!dst.try_exists()?, "目标文件已存在：{name}");
            use rustix::fs::{renameat_with, RenameFlags, CWD};
            renameat_with(CWD, &src, CWD, &dst, RenameFlags::NOREPLACE)?;
        }
        Ok(json!({"ok":true,"old_path":path,"new_path":dst,"new_name":name}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleaning() {
        assert_eq!(
            ascii_or("中文 [tag] game-name (Asia) 3", "Game"),
            "GameName3"
        );
        assert_eq!(ascii_or("中文", "Game"), "Game");
        assert_eq!(ascii_or(&"a".repeat(90), "Game").len(), 48);
    }
}
