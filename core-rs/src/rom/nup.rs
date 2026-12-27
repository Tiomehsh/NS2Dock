use super::{ascii_or, tags};
use anyhow::Result;
use regex::bytes::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs::File, os::unix::fs::FileExt, path::Path, sync::LazyLock};

static TITLE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"0[145][0-9a-fA-F]{14}").unwrap());
static DISPLAY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b[0-9]+\.[0-9]+\.[0-9]+[a-z]?\b)").unwrap());

const NUP1_HEADER_SIZE: usize = 0x80;
const TOC1_HEADER_SIZE: usize = 0x30;
const TOC1_TITLE_ENTRY_SIZE: usize = 0x40;
const MAX_TOC_SIZE: u64 = 64 * 1024 * 1024;
const MAX_META_BLOB_SIZE: u64 = 4 * 1024 * 1024;

fn le_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

fn le_u64(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(buf[off..off + 8].try_into().unwrap())
}

fn kind_from_tid(tid: u64) -> &'static str {
    match tid & 0xfff {
        0 => "Application",
        0x800 => "Patch",
        _ => "AddOnContent",
    }
}

fn push_rank_for(kind: &str) -> u8 {
    match kind {
        "Application" => 0,
        "Patch" => 1,
        _ => 2,
    }
}

fn nup_error(path: &Path, size: u64, name: &str, verdict: &str, reason: &str) -> Value {
    let mut item = super::error(path, size, "nup", verdict, reason);
    item["recommended_name"] = json!(name);
    item
}

struct ParsedNup {
    entries: Vec<Value>,
    primary: String,
    primary_kind: &'static str,
    embedded_name: String,
    display: String,
    dlc: bool,
    verified_toc_sha: bool,
}

fn parse_meta_tlv(blob: &[u8]) -> (Option<String>, Option<String>) {
    let mut title_name = None;
    let mut display_ver = None;
    let mut pos = 0;
    while pos + 8 <= blob.len() {
        let tag = le_u32(blob, pos);
        let len = le_u32(blob, pos + 4) as usize;
        pos += 8;
        let Some(end) = pos.checked_add(len) else {
            break;
        };
        if end > blob.len() {
            break;
        }
        let payload = &blob[pos..end];
        pos = end;
        match tag {
            5 if title_name.is_none() => {
                let s = String::from_utf8_lossy(payload)
                    .trim_matches('\0')
                    .trim()
                    .to_owned();
                if !s.is_empty() {
                    title_name = Some(s);
                }
            }
            2 if display_ver.is_none() && payload.len() >= 0x3070 => {
                let raw = &payload[0x3060..0x3070];
                let nul = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                let s = String::from_utf8_lossy(&raw[..nul]).trim().to_owned();
                if !s.is_empty() {
                    display_ver = Some(s);
                }
            }
            _ => {}
        }
    }
    (title_name, display_ver)
}

fn parse_nup1(file: &File, path: &Path, size: u64, name: &str) -> Result<Result<ParsedNup, Value>> {
    if size < NUP1_HEADER_SIZE as u64 {
        return Ok(Err(nup_error(
            path,
            size,
            name,
            r"无效的 .nup 文件头（NUP\x01 头过短）",
            r"文件体积不足 128 字节，无法读取 NUP\x01 容器头",
        )));
    }
    let mut hdr = [0u8; NUP1_HEADER_SIZE];
    file.read_exact_at(&mut hdr, 0)?;
    let toc_offset = le_u64(&hdr, 0x08);
    let toc_size = le_u64(&hdr, 0x10);
    let toc_sha = &hdr[0x18..0x38];
    let total_size = le_u64(&hdr, 0x40);

    if total_size != 0 && total_size != size {
        return Ok(Err(nup_error(
            path,
            size,
            name,
            "文件不完整（与 NUP 头声明体积不一致）",
            &format!(
                "实际文件大小 {size} 字节，NUP 头声明 {total_size} 字节，可能下载未完成或已截断"
            ),
        )));
    }
    if toc_size < TOC1_HEADER_SIZE as u64
        || toc_size > MAX_TOC_SIZE
        || toc_offset
            .checked_add(toc_size)
            .is_none_or(|end| end > size)
    {
        return Ok(Err(nup_error(
            path,
            size,
            name,
            "无效的 .nup TOC 区域",
            &format!("NUP 头中的 TOC 范围无效（offset={toc_offset:#x}, size={toc_size:#x}）"),
        )));
    }

    let mut toc = vec![0u8; toc_size as usize];
    file.read_exact_at(&mut toc, toc_offset)?;
    let has_sha = toc_sha.iter().any(|&b| b != 0);
    if has_sha {
        let actual = Sha256::digest(&toc);
        if actual.as_slice() != toc_sha {
            return Ok(Err(nup_error(
                path,
                size,
                name,
                "NUP TOC 校验失败（文件可能已损坏）",
                "TOC 区域 SHA-256 与 NUP 容器头不匹配，请重新下载或校验源文件",
            )));
        }
    }
    if !toc.starts_with(b"TOC\x01") {
        return Ok(Err(nup_error(
            path,
            size,
            name,
            r"无效的 .nup TOC 头（非 TOC\x01）",
            r"NUP\x01 容器内的 TOC 开头不是 TOC\x01",
        )));
    }

    let title_count = le_u32(&toc, 0x04) as usize;
    let max_entries = (toc.len() - TOC1_HEADER_SIZE) / TOC1_TITLE_ENTRY_SIZE;
    let count = title_count.min(max_entries);

    let mut entries = Vec::with_capacity(count);
    let mut seen = HashSet::new();
    let mut primary = String::new();
    let mut primary_kind = "Application";
    let mut embedded_name = String::new();
    let mut display = String::new();
    let mut dlc = false;

    for i in 0..count {
        let base = TOC1_HEADER_SIZE + i * TOC1_TITLE_ENTRY_SIZE;
        let tid_u64 = le_u64(&toc, base);
        if tid_u64 == 0 {
            continue;
        }
        let tid = format!("{tid_u64:016X}");
        if !seen.insert(tid.clone()) {
            continue;
        }
        let content_type = le_u32(&toc, base + 0x18);
        let kind = match content_type {
            0 => "Application",
            1 => "Patch",
            2 => "AddOnContent",
            _ => {
                return Ok(Err(nup_error(
                    path,
                    size,
                    name,
                    "包含 SeedSwap 不识别的 NUP 内容类型",
                    &format!("Title {tid} 的内容类型代码为 {content_type}（SeedSwap 仅支持 0=本体 / 1=补丁 / 2=DLC）"),
                )));
            }
        };
        let entry_int_ver = i64::from(le_u32(&toc, base + 0x1c));
        if kind == "AddOnContent" {
            dlc = true;
        }
        if primary.is_empty() || (primary_kind != "Application" && kind == "Application") {
            primary = tid.clone();
            primary_kind = kind;
        }

        let meta_offset = le_u64(&toc, base + 0x20);
        let meta_size = le_u64(&toc, base + 0x28);
        let mut entry_ver = String::new();
        if meta_size > 0
            && meta_size <= MAX_META_BLOB_SIZE
            && meta_offset
                .checked_add(meta_size)
                .is_some_and(|end| end <= size)
        {
            let mut blob = vec![0u8; meta_size as usize];
            if file.read_exact_at(&mut blob, meta_offset).is_ok() {
                let (tname, tver) = parse_meta_tlv(&blob);
                if embedded_name.is_empty() {
                    if let Some(n) = tname {
                        embedded_name = n;
                    }
                }
                if let Some(v) = tver {
                    if display.is_empty() {
                        display = v.clone();
                    }
                    entry_ver = v;
                }
            }
        }
        let version_str = if kind == "AddOnContent" {
            ""
        } else if !entry_ver.is_empty() {
            &entry_ver
        } else {
            &display
        };
        entries.push(json!({
            "title_id": tid,
            "type": kind,
            "version": entry_int_ver,
            "display_version": version_str,
            "ncas": []
        }));
    }

    Ok(Ok(ParsedNup {
        entries,
        primary,
        primary_kind,
        embedded_name,
        display,
        dlc,
        verified_toc_sha: has_sha,
    }))
}

fn parse_legacy_toc(file: &File, head: &[u8], size: u64) -> Result<ParsedNup> {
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
    let mut primary_kind = "Application";
    let mut dlc = false;
    for bytes in [head, tail.as_slice()] {
        for found in TITLE_ID.find_iter(bytes) {
            let tid = String::from_utf8_lossy(found.as_bytes()).to_ascii_uppercase();
            if !seen.insert(tid.clone()) {
                continue;
            }
            let kind = kind_from_tid(u64::from_str_radix(&tid, 16)?);
            if kind == "AddOnContent" {
                dlc = true;
            }
            if primary.is_empty() || (primary_kind != "Application" && kind == "Application") {
                primary = tid.clone();
                primary_kind = kind;
            }
            let version = if kind == "AddOnContent" { "" } else { &display };
            entries.push(
                json!({"title_id":tid,"type":kind,"version":0,"display_version":version,"ncas":[]}),
            );
        }
    }
    Ok(ParsedNup {
        entries,
        primary,
        primary_kind,
        embedded_name: String::new(),
        display,
        dlc,
        verified_toc_sha: false,
    })
}

pub fn inspect(file: &File, path: &Path, size: u64) -> Result<Value> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut head = vec![0; size.min(0x20000) as usize];
    file.read_exact_at(&mut head, 0)?;

    let mut parsed = if head.starts_with(b"NUP\x01") {
        match parse_nup1(file, path, size, &name)? {
            Ok(p) => p,
            Err(err) => return Ok(err),
        }
    } else if head.starts_with(b"TOC\x01") {
        parse_legacy_toc(file, &head, size)?
    } else {
        return Ok(nup_error(
            path,
            size,
            &name,
            r"无效的 .nup 文件头（非 NUP\x01 / TOC\x01）",
            r"文件头不是 NUP\x01 或 TOC\x01，可能已损坏或不是标准 .nup",
        ));
    };

    let (tag, version) = tags(&name)?;
    if parsed.primary.is_empty() && !tag.is_empty() {
        parsed.primary = tag;
        parsed.primary_kind = kind_from_tid(u64::from_str_radix(&parsed.primary, 16).unwrap_or(0));
        parsed.entries.push(json!({
            "title_id": parsed.primary,
            "type": parsed.primary_kind,
            "version": version,
            "display_version": parsed.display,
            "ncas": []
        }));
    }

    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name_source = if parsed.embedded_name.is_empty() {
        stem.as_ref()
    } else {
        parsed.embedded_name.as_str()
    };
    let ascii = ascii_or(name_source, "Switch2Game");
    let game_name = if parsed.embedded_name.is_empty() {
        ascii.clone()
    } else {
        parsed.embedded_name.clone()
    };
    let rec = super::recommended(&ascii, &parsed.primary, version, "nup");
    let mut warnings = vec![];
    if name != rec {
        warnings.push(format!(
            "文件名不完全符合 SeedSwap 规范，推送时将自动命名为：{rec}"
        ))
    }
    if parsed.primary_kind == "Patch" {
        warnings.push(
            "该 .nup 仅含升级补丁而不含游戏本体：SeedSwap 安装到 HOME 要求 .nup 必须包含游戏本体"
                .to_owned(),
        )
    }
    if parsed.dlc {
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
    let rsa_detail = if parsed.verified_toc_sha {
        ".nup 明文包（TOC SHA-256 与体积校验通过），将由 SeedSwap 自动借用宿主签名（donor signing）"
    } else {
        ".nup 明文包将由 SeedSwap 自动借用宿主签名（donor signing）"
    };
    Ok(json!({
        "path": path,
        "filename": name,
        "size": size,
        "format": "nup",
        "game_name": game_name,
        "display_version": parsed.display,
        "primary_title_id": parsed.primary,
        "primary_version": version,
        "primary_kind": parsed.primary_kind,
        "has_ticket": null,
        "rsa_status": "nup_donor",
        "rsa_detail": rsa_detail,
        "restorable_with_dist1": false,
        "multi_content": parsed.entries.len() > 1,
        "has_bundled_dlc": parsed.dlc,
        "status": status,
        "verdict": "可正常 USB 流式直推至 SeedSwap",
        "issues": [],
        "warnings": warnings,
        "titles": parsed.entries,
        "recommended_name": rec,
        "push_rank": push_rank_for(parsed.primary_kind)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    fn build_nup1(
        titles: &[(u64, &[u8])],
        tamper_sha: bool,
        fake_total_size: Option<u64>,
    ) -> Vec<u8> {
        let toc_size = TOC1_HEADER_SIZE + titles.len() * TOC1_TITLE_ENTRY_SIZE;
        let data_offset = NUP1_HEADER_SIZE + toc_size;
        let mut blobs = Vec::new();
        let mut blob_locs = Vec::new();
        for &(_, blob) in titles {
            let off = (data_offset + blobs.len()) as u64;
            blobs.extend_from_slice(blob);
            blob_locs.push((off, blob.len() as u64));
        }

        let mut toc = vec![0u8; toc_size];
        toc[0..4].copy_from_slice(b"TOC\x01");
        toc[4..8].copy_from_slice(&(titles.len() as u32).to_le_bytes());
        for (i, (&(tid, _), &(off, len))) in titles.iter().zip(&blob_locs).enumerate() {
            let base = TOC1_HEADER_SIZE + i * TOC1_TITLE_ENTRY_SIZE;
            toc[base..base + 8].copy_from_slice(&tid.to_le_bytes());
            let ctype: u32 = match tid & 0xfff {
                0 => 0,
                0x800 => 1,
                _ => 2,
            };
            toc[base + 0x18..base + 0x1c].copy_from_slice(&ctype.to_le_bytes());
            toc[base + 0x20..base + 0x28].copy_from_slice(&off.to_le_bytes());
            toc[base + 0x28..base + 0x30].copy_from_slice(&len.to_le_bytes());
        }

        let total_size = fake_total_size.unwrap_or((data_offset + blobs.len()) as u64);
        let mut sha = Sha256::digest(&toc).to_vec();
        if tamper_sha {
            sha[0] ^= 0xff;
        }

        let mut out = vec![0u8; NUP1_HEADER_SIZE];
        out[0..4].copy_from_slice(b"NUP\x01");
        out[4..6].copy_from_slice(&(NUP1_HEADER_SIZE as u16).to_le_bytes());
        out[6..8].copy_from_slice(&1u16.to_le_bytes());
        out[8..16].copy_from_slice(&(NUP1_HEADER_SIZE as u64).to_le_bytes());
        out[16..24].copy_from_slice(&(toc_size as u64).to_le_bytes());
        out[24..56].copy_from_slice(&sha);
        out[56..64].copy_from_slice(&(data_offset as u64).to_le_bytes());
        out[64..72].copy_from_slice(&total_size.to_le_bytes());
        out.extend_from_slice(&toc);
        out.extend_from_slice(&blobs);
        out
    }

    fn tlv(tag: u32, payload: &[u8]) -> Vec<u8> {
        let mut v = Vec::with_capacity(8 + payload.len());
        v.extend_from_slice(&tag.to_le_bytes());
        v.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        v.extend_from_slice(payload);
        v
    }

    #[test]
    fn parses_nup1_container_with_sha_and_titles() -> Result<()> {
        let blob0 = tlv(5, b"Kirby Switch 2 (Demo)");
        let blob1 = tlv(5, b"Kirby Switch 2 (Demo)");
        let bytes = build_nup1(
            &[(0x01004D300C5AE000, &blob0), (0x01004D300C5AF001, &blob1)],
            false,
            None,
        );
        let mut tmp = NamedTempFile::new()?;
        tmp.write_all(&bytes)?;
        let f = File::open(tmp.path())?;
        let res = inspect(&f, Path::new("/tmp/kirby.nup"), bytes.len() as u64)?;
        assert_eq!(res["status"], "warn");
        assert_eq!(res["game_name"], "Kirby Switch 2 (Demo)");
        assert_eq!(res["primary_title_id"], "01004D300C5AE000");
        assert_eq!(res["primary_kind"], "Application");
        assert_eq!(res["has_bundled_dlc"], true);
        assert_eq!(res["multi_content"], true);
        assert_eq!(res["titles"].as_array().unwrap().len(), 2);
        assert_eq!(res["titles"][1]["title_id"], "01004D300C5AF001");
        assert_eq!(res["titles"][1]["type"], "AddOnContent");
        assert_eq!(
            res["recommended_name"],
            "KirbySwitch2[01004D300C5AE000][v0].nup"
        );
        Ok(())
    }

    #[test]
    fn rejects_nup1_bad_sha_and_truncated_size() -> Result<()> {
        let bad_sha = build_nup1(&[(0x01004D300C5AE000, &[])], true, None);
        let mut tmp1 = NamedTempFile::new()?;
        tmp1.write_all(&bad_sha)?;
        let r1 = inspect(
            &File::open(tmp1.path())?,
            Path::new("/tmp/bad.nup"),
            bad_sha.len() as u64,
        )?;
        assert_eq!(r1["status"], "error");
        assert!(r1["issues"][0].as_str().unwrap().contains("SHA-256"));

        let trunc = build_nup1(&[(0x01004D300C5AE000, &[])], false, Some(999999));
        let mut tmp2 = NamedTempFile::new()?;
        tmp2.write_all(&trunc)?;
        let r2 = inspect(
            &File::open(tmp2.path())?,
            Path::new("/tmp/trunc.nup"),
            trunc.len() as u64,
        )?;
        assert_eq!(r2["status"], "error");
        assert!(r2["verdict"].as_str().unwrap().contains("体积"));
        Ok(())
    }
}
