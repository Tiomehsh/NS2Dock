use super::{ascii_or, tags};
use anyhow::Result;
use regex::bytes::Regex;
use serde_json::{json, Value};
use std::{collections::HashSet, fs::File, os::unix::fs::FileExt, path::Path, sync::LazyLock};

static TITLE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"0[145][0-9a-fA-F]{14}").unwrap());
static DISPLAY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b[0-9]+\.[0-9]+\.[0-9]+[a-z]?\b)").unwrap());

pub fn inspect(file: &File, path: &Path, size: u64) -> Result<Value> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut head = vec![0; size.min(0x20000) as usize];
    file.read_exact_at(&mut head, 0)?;
    if !head.starts_with(b"TOC\x01") {
        let mut item = super::error(
            path,
            size,
            "nup",
            r"无效的 .nup 文件头（非 TOC\x01）",
            r"文件头不是 TOC\x01，可能已损坏或不是标准 .nup",
        );
        item["recommended_name"] = json!(name);
        return Ok(item);
    }
    let count = size.min(0x80000);
    let mut tail = vec![0; count as usize];
    file.read_exact_at(&mut tail, size - count)?;
    let display = DISPLAY
        .find(&tail)
        .map(|m| String::from_utf8_lossy(m.as_bytes()).into_owned())
        .unwrap_or_default();
    let mut entries = vec![];
    let mut seen = HashSet::new();
    let mut primary = String::new();
    let mut dlc = false;
    for bytes in [&head, &tail] {
        for found in TITLE_ID.find_iter(bytes) {
            let tid = String::from_utf8_lossy(found.as_bytes()).to_ascii_uppercase();
            if !seen.insert(tid.clone()) {
                continue;
            }
            let kind = match u64::from_str_radix(&tid, 16)? & 0xfff {
                0 => {
                    if primary.is_empty() {
                        primary = tid.clone();
                    }
                    "Application"
                }
                0x800 => "Patch",
                _ => {
                    dlc = true;
                    "AddOnContent"
                }
            };
            let version = if kind == "AddOnContent" { "" } else { &display };
            entries.push(
                json!({"title_id":tid,"type":kind,"version":0,"display_version":version,"ncas":[]}),
            );
        }
    }
    let (tag, version) = tags(&name)?;
    if primary.is_empty() && !tag.is_empty() {
        primary = tag;
        entries.push(json!({"title_id":primary,"type":"Application","version":version,"display_version":display,"ncas":[]}));
    }
    let ascii = ascii_or(
        &path.file_stem().unwrap_or_default().to_string_lossy(),
        "Switch2Game",
    );
    let rec = super::recommended(&ascii, &primary, version, "nup");
    let mut warnings = vec![];
    if name != rec {
        warnings.push(format!(
            "文件名不完全符合 SeedSwap 规范，推送时将自动命名为：{rec}"
        ))
    }
    if dlc {
        warnings.push(
            "包含内置 DLC：SeedSwap USB 会先在 SD 卡暂存并拆包，请确认 SD 卡有足够空间".to_owned(),
        )
    }
    if size > 1 << 32 {
        warnings.push(format!(
            "体积 {:.2} GiB (>4 GiB)，请使用「Add Home (Internal) 机身内置」流式直推",
            size as f64 / 1073741824.0
        ))
    }
    let status = if warnings.is_empty() { "ok" } else { "warn" };
    Ok(json!({
        "path":path,"filename":name,"size":size,"format":"nup","game_name":ascii,
        "display_version":display,"primary_title_id":primary,"primary_version":version,
        "primary_kind":"Application","has_ticket":null,"rsa_status":"nup_donor",
        "rsa_detail":".nup 明文包将由 SeedSwap 自动借用宿主签名（donor signing）",
        "restorable_with_dist1":false,"multi_content":entries.len()>1,"has_bundled_dlc":dlc,
        "status":status,"verdict":"可正常 USB 流式直推至 SeedSwap","issues":[],
        "warnings":warnings,"titles":entries,"recommended_name":rec,"push_rank":0
    }))
}
