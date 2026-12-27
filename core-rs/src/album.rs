use crate::{
    emit,
    push::{
        mtp::{Link, ObjectInfo, Session, Storage, ROOT},
        usb,
    },
};
use anyhow::{ensure, Context, Result};
use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_SCAN_DEPTH: u32 = 5;
const MAX_MTP_PHOTO_FALLBACK_BYTES: u64 = 12 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct AlbumItem {
    pub id: String,
    pub source: String,
    pub name: String,
    pub path: String,
    pub media_type: String,
    pub size: u64,
    pub game_name: String,
    pub game_id: String,
    pub date: String,
    pub captured_at: String,
    pub timestamp: i64,
    pub width: u32,
    pub height: u32,
    pub has_thumb: bool,
    pub deletable: bool,
    pub storage_label: String,
}

#[derive(Clone, Debug)]
struct ParsedMeta {
    media_type: &'static str,
    date: String,
    captured_at: String,
    timestamp: i64,
    game_id: String,
}

fn media_kind(name: &str) -> Option<&'static str> {
    if name.starts_with('.') || name.starts_with("._") {
        return None;
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())?
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" => Some("photo"),
        "mp4" | "mov" => Some("video"),
        _ => None,
    }
}

fn is_date_segment(seg: &str) -> bool {
    (seg.len() == 4 || seg.len() == 2) && seg.bytes().all(|b| b.is_ascii_digit())
}

fn is_ignored_root_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "atmosphere"
            | "bootloader"
            | "config"
            | "emummc"
            | "jksv"
            | "kaihen"
            | "nintendo"
            | "sept"
            | "switch"
            | "warmboot_mariko"
            | "system volume information"
            | ".spotlight-v100"
            | ".trashes"
            | ".fseventsd"
    )
}

fn parse_filename_datetime(name: &str) -> Option<NaiveDateTime> {
    let digits: String = name
        .chars()
        .take(14)
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() == 14 {
        return NaiveDateTime::parse_from_str(&digits, "%Y%m%d%H%M%S").ok();
    }
    None
}

fn parse_mtp_capture_date(raw: &str) -> Option<NaiveDateTime> {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == 'T')
        .collect();
    if clean.len() >= 15 && clean.as_bytes().get(8) == Some(&b'T') {
        return NaiveDateTime::parse_from_str(&clean[..15], "%Y%m%dT%H%M%S").ok();
    }
    None
}

fn parse_path_date(path: &str) -> Option<NaiveDateTime> {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for win in parts.windows(3) {
        if win[0].len() == 4
            && win[1].len() == 2
            && win[2].len() == 2
            && win.iter().all(|s| s.bytes().all(|b| b.is_ascii_digit()))
        {
            if let Ok(d) =
                NaiveDate::parse_from_str(&format!("{}-{}-{}", win[0], win[1], win[2]), "%Y-%m-%d")
            {
                return d.and_hms_opt(0, 0, 0);
            }
        }
    }
    None
}

fn parse_game_id(name: &str) -> String {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    if let Some((_, tail)) = stem.split_once('-') {
        if tail.len() == 32 && tail.bytes().all(|b| b.is_ascii_hexdigit()) {
            return tail.to_ascii_uppercase();
        }
    }
    String::new()
}

fn parse_meta(name: &str, path: &str, capture_date: &str) -> Option<ParsedMeta> {
    let media_type = media_kind(name)?;
    let dt = parse_filename_datetime(name)
        .or_else(|| parse_mtp_capture_date(capture_date))
        .or_else(|| parse_path_date(path));
    let (date, captured_at, timestamp) = match dt {
        Some(dt) => (
            dt.format("%Y-%m-%d").to_string(),
            dt.format("%Y-%m-%d %H:%M:%S").to_string(),
            dt.and_utc().timestamp(),
        ),
        None => (String::new(), String::new(), 0),
    };
    Some(ParsedMeta {
        media_type,
        date,
        captured_at,
        timestamp,
        game_id: parse_game_id(name),
    })
}

fn infer_game_name(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return String::new();
    }
    let parent = parts[parts.len() - 2];
    if parent.eq_ignore_ascii_case("album")
        || parent.eq_ignore_ascii_case("nintendo")
        || is_date_segment(parent)
    {
        return String::new();
    }
    parent.to_string()
}

fn sort_items(items: &mut [AlbumItem]) {
    items.sort_by(|a, b| {
        b.timestamp
            .cmp(&a.timestamp)
            .then_with(|| b.name.cmp(&a.name))
    });
}

fn collect_games(items: &[AlbumItem]) -> Vec<String> {
    items
        .iter()
        .filter(|i| !i.game_name.is_empty())
        .map(|i| i.game_name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn round1(n: f64) -> f64 {
    (n * 10.0).round_ties_even() / 10.0
}

fn thumb_cache_path(cache_dir: &Path, id: &str, ext: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(id.as_bytes());
    let digest = hex::encode(hasher.finalize());
    cache_dir.join(format!("{}.{ext}", &digest[..24]))
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or_else(|| Path::new(".")))?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.persist(dest).map_err(|e| e.error)?;
    Ok(())
}

fn sanitize_dir_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    let trimmed = clean.trim().trim_matches('.');
    if trimmed.is_empty() {
        "未分类".to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_dest(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(filename);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(filename);
    let ext = p.extension().and_then(|s| s.to_str());
    for idx in 1..10_000 {
        let next = match ext {
            Some(e) => format!("{stem}_{idx}.{e}"),
            None => format!("{stem}_{idx}"),
        };
        let path = dir.join(next);
        if !path.exists() {
            return path;
        }
    }
    candidate
}

fn export_subdir(organize: &str, name: &str, path: &str) -> String {
    match organize {
        "date" => {
            let meta = parse_meta(name, path, "");
            let date = meta.map(|m| m.date).unwrap_or_default();
            if date.is_empty() {
                "未知日期".to_string()
            } else {
                date
            }
        }
        "game" => {
            let game = infer_game_name(path);
            if !game.is_empty() {
                sanitize_dir_name(&game)
            } else {
                let date = parse_meta(name, path, "")
                    .map(|m| m.date)
                    .unwrap_or_default();
                if date.is_empty() {
                    "未分类".to_string()
                } else {
                    date
                }
            }
        }
        _ => String::new(),
    }
}

#[derive(Clone, Debug)]
struct MtpId {
    storage: u32,
    handle: u32,
    path: String,
    name: String,
}

fn encode_mtp_id(storage: u32, handle: u32, path: &str) -> String {
    format!("mtp|{storage:08x}|{handle:08x}|{path}")
}

fn parse_mtp_id(id: &str) -> Result<MtpId> {
    let mut parts = id.splitn(4, '|');
    ensure!(parts.next() == Some("mtp"), "无效的 USB 相册条目 ID：{id}");
    let storage =
        u32::from_str_radix(parts.next().context("缺少存储 ID")?, 16).context("无效的存储 ID")?;
    let handle =
        u32::from_str_radix(parts.next().context("缺少对象句柄")?, 16).context("无效的对象句柄")?;
    let path = parts.next().context("缺少对象路径")?.to_string();
    let name = path
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .context("无效的文件路径")?
        .to_string();
    Ok(MtpId {
        storage,
        handle,
        path,
        name,
    })
}

fn resolve_mtp_object<L: Link>(session: &mut Session<L>, id: &MtpId) -> Result<(u32, ObjectInfo)> {
    if let Ok(Some(info)) = session.object_info(id.handle) {
        if !info.is_dir() && info.name.eq_ignore_ascii_case(&id.name) {
            return Ok((id.handle, info));
        }
    }
    session
        .resolve_path(id.storage, &id.path)?
        .with_context(|| format!("主机上未找到文件：{}", id.path))
}

struct MtpScanCtx<'a> {
    storage: &'a Storage,
    source_tag: &'a str,
    out: &'a mut Vec<AlbumItem>,
}

fn scan_mtp_dir<L: Link>(
    session: &mut Session<L>,
    ctx: &mut MtpScanCtx<'_>,
    parent: u32,
    prefix: &str,
    depth: u32,
    skip_system_root: bool,
) -> Result<()> {
    if depth > MAX_SCAN_DEPTH {
        return Ok(());
    }
    for handle in session.handles(ctx.storage.id, parent)? {
        let Some(info) = session.object_info(handle)? else {
            continue;
        };
        if info.name.is_empty() || info.name.starts_with('.') {
            continue;
        }
        let path = format!("{}/{}", prefix.trim_end_matches('/'), info.name);
        if info.is_dir() {
            if skip_system_root && is_ignored_root_dir(&info.name) {
                continue;
            }
            scan_mtp_dir(session, ctx, handle, &path, depth + 1, false)?;
        } else if let Some(meta) = parse_meta(&info.name, &path, &info.capture_date) {
            let game_name = infer_game_name(&path);
            ctx.out.push(AlbumItem {
                id: encode_mtp_id(ctx.storage.id, handle, &path),
                source: ctx.source_tag.to_string(),
                name: info.name,
                path,
                media_type: meta.media_type.to_string(),
                size: info.size,
                game_name,
                game_id: meta.game_id,
                date: meta.date,
                captured_at: meta.captured_at,
                timestamp: meta.timestamp,
                width: info.width,
                height: info.height,
                has_thumb: info.thumb_size > 0,
                deletable: ctx.storage.deletable(),
                storage_label: ctx.storage.name.clone(),
            });
        }
    }
    Ok(())
}

fn list_mtp_session<L: Link>(session: &mut Session<L>) -> Result<Value> {
    let storages = session.storages()?;
    ensure!(
        !storages.is_empty(),
        "未读取到主机相册存储，请在主机重新进入「以 USB 连接方式复制到电脑」"
    );

    let mut items = Vec::new();
    let mut labels = Vec::new();

    for storage in &storages {
        labels.push(storage.name.clone());
        if let Some((album_handle, _)) = session.resolve_path(storage.id, "/Album")? {
            let mut ctx = MtpScanCtx {
                storage,
                source_tag: "usb_album",
                out: &mut items,
            };
            scan_mtp_dir(session, &mut ctx, album_handle, "/Album", 0, false)?;
            continue;
        }
        let mut ctx = MtpScanCtx {
            storage,
            source_tag: "usb_album",
            out: &mut items,
        };
        scan_mtp_dir(session, &mut ctx, ROOT, "", 0, true)?;
    }

    sort_items(&mut items);
    let games = collect_games(&items);

    Ok(json!({
        "ok": true,
        "source": "usb_album",
        "mode_label": "已连接",
        "storage_label": labels.join(" / "),
        "writable": false,
        "games": games,
        "items": items
    }))
}

pub fn list() -> Result<Value> {
    let mut session = Session::open(usb::Device::open_album()?)?;
    list_mtp_session(&mut session)
}

fn download_mtp_file<L: Link>(
    session: &mut Session<L>,
    id: &MtpId,
    dest: &Path,
    mut on_progress: impl FnMut(u64, u64) -> Result<()>,
) -> Result<u64> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let (handle, info) = resolve_mtp_object(session, id)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or_else(|| Path::new(".")))?;
    let expected = info.size;
    let received = session.get_object(handle, expected, &mut tmp, |done| {
        on_progress(done, expected.max(done))
    })?;
    tmp.flush()?;
    tmp.persist(dest).map_err(|e| e.error)?;
    Ok(received)
}

pub fn thumbs(cache_dir: &Path, ids: &[String]) -> Result<Value> {
    fs::create_dir_all(cache_dir)?;
    let total = ids.len();
    let mut downloaded = 0usize;

    let emit_thumb = |idx: usize, id: &str, path: &Path| -> Result<()> {
        emit(&json!({
            "event": "progress",
            "index": idx + 1,
            "total_files": total,
            "pct": round1((idx + 1) as f64 * 100.0 / total.max(1) as f64),
            "file": id,
            "local_path": path
        }))
    };

    let mut session = Session::open(usb::Device::open_album()?)?;
    for (idx, raw_id) in ids.iter().enumerate() {
        let Ok(mtp_id) = parse_mtp_id(raw_id) else {
            continue;
        };
        let ext = Path::new(&mtp_id.name)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp"))
            .unwrap_or_else(|| "jpg".to_string());
        let cached = thumb_cache_path(cache_dir, raw_id, &ext);
        if cached.is_file() && cached.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            emit_thumb(idx, raw_id, &cached)?;
            continue;
        }
        let Ok((handle, info)) = resolve_mtp_object(&mut session, &mtp_id) else {
            continue;
        };
        if let Ok(Some(bytes)) = session.get_thumb(handle) {
            let thumb_file = thumb_cache_path(cache_dir, raw_id, "jpg");
            write_atomic(&thumb_file, &bytes)?;
            downloaded += 1;
            emit_thumb(idx, raw_id, &thumb_file)?;
            continue;
        }
        if media_kind(&info.name) == Some("photo")
            && info.size <= MAX_MTP_PHOTO_FALLBACK_BYTES
            && download_mtp_file(&mut session, &mtp_id, &cached, |_, _| Ok(())).is_ok()
        {
            downloaded += 1;
            emit_thumb(idx, raw_id, &cached)?;
        }
    }

    Ok(json!({
        "event": "done",
        "ok": true,
        "downloaded": downloaded,
        "total_files": total
    }))
}

pub fn fetch(id: &str, local_dest: &Path) -> Result<Value> {
    let start = Instant::now();
    let mut last = Instant::now();
    let mtp_id = parse_mtp_id(id)?;
    let display_name = mtp_id.name.clone();

    let mut session = Session::open(usb::Device::open_album()?)?;
    let bytes = download_mtp_file(&mut session, &mtp_id, local_dest, |done, total| {
        if last.elapsed() >= Duration::from_millis(200) || (total > 0 && done >= total) {
            last = Instant::now();
            let elapsed = start.elapsed().as_secs_f64().max(1e-6);
            emit(&json!({
                "event": "progress",
                "file": display_name,
                "pct": round1(done as f64 * 100.0 / total.max(1) as f64),
                "speed_mibs": round1(done as f64 / 1_048_576.0 / elapsed)
            }))?;
        }
        Ok(())
    })?;

    Ok(json!({
        "event": "done",
        "ok": true,
        "downloaded": 1,
        "local_path": local_dest,
        "total_bytes": bytes
    }))
}

pub fn export(out_dir: &Path, organize: &str, ids: &[String]) -> Result<Value> {
    fs::create_dir_all(out_dir)?;
    let total_files = ids.len();
    emit(&json!({
        "event": "start",
        "total_files": total_files,
        "total_bytes": 0
    }))?;

    let start = Instant::now();
    let mut exported = 0usize;
    let mut total_bytes = 0u64;

    let mut session = Session::open(usb::Device::open_album()?)?;
    for (idx, raw_id) in ids.iter().enumerate() {
        let mtp_id = parse_mtp_id(raw_id)?;
        let sub = export_subdir(organize, &mtp_id.name, &mtp_id.path);
        let dir = if sub.is_empty() {
            out_dir.to_path_buf()
        } else {
            out_dir.join(sub)
        };
        fs::create_dir_all(&dir)?;
        let dest = unique_dest(&dir, &mtp_id.name);
        let mut last = Instant::now();
        let base_bytes = total_bytes;
        let n = download_mtp_file(&mut session, &mtp_id, &dest, |done, item_total| {
            if last.elapsed() >= Duration::from_millis(200) || done >= item_total {
                last = Instant::now();
                let overall = base_bytes + done;
                let elapsed = start.elapsed().as_secs_f64().max(1e-6);
                let pct = ((idx as f64 + done as f64 / item_total.max(1) as f64)
                    / total_files.max(1) as f64)
                    * 100.0;
                emit(&json!({
                    "event": "progress",
                    "index": idx + 1,
                    "total_files": total_files,
                    "file": mtp_id.name,
                    "pct": round1(pct),
                    "speed_mibs": round1(overall as f64 / 1_048_576.0 / elapsed)
                }))?;
            }
            Ok(())
        })?;
        total_bytes += n;
        exported += 1;
    }

    Ok(json!({
        "event": "done",
        "ok": true,
        "downloaded": exported,
        "local_path": out_dir,
        "total_bytes": total_bytes
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_switch_capture_metadata() {
        let name = "2026122014301200-0123456789abcdef0123456789abcdef.jpg";
        let path =
            "/Nintendo/Album/2026/12/20/2026122014301200-0123456789abcdef0123456789abcdef.jpg";
        let meta = parse_meta(name, path, "").unwrap();
        assert_eq!(meta.media_type, "photo");
        assert_eq!(meta.date, "2026-12-20");
        assert_eq!(meta.captured_at, "2026-12-20 14:30:12");
        assert_eq!(meta.game_id, "0123456789ABCDEF0123456789ABCDEF");
        assert_eq!(infer_game_name(path), "");

        let official =
            "/Album/Mario Kart World/2026122014301200-0123456789abcdef0123456789abcdef.mp4";
        let meta2 = parse_meta(
            "2026122014301200-0123456789abcdef0123456789abcdef.mp4",
            official,
            "",
        )
        .unwrap();
        assert_eq!(meta2.media_type, "video");
        assert_eq!(infer_game_name(official), "Mario Kart World");
    }

    #[test]
    fn parses_mtp_ids_and_export_subdirs() -> Result<()> {
        let id = encode_mtp_id(0x0001_0001, 0x0000_002a, "/Album/Zelda/clip.mp4");
        let parsed = parse_mtp_id(&id)?;
        assert_eq!(parsed.storage, 0x0001_0001);
        assert_eq!(parsed.handle, 0x2a);
        assert_eq!(parsed.name, "clip.mp4");
        assert_eq!(
            export_subdir("game", "clip.mp4", "/Album/Zelda: Tears/clip.mp4"),
            "Zelda_ Tears"
        );
        assert_eq!(
            export_subdir(
                "date",
                "2026122014301200-a.jpg",
                "/Nintendo/Album/2026/12/20/a.jpg"
            ),
            "2026-12-20"
        );
        assert_eq!(export_subdir("flat", "a.jpg", "/Album/Zelda/a.jpg"), "");
        Ok(())
    }

    #[test]
    fn ignores_appledouble_and_non_media() {
        assert!(media_kind("._2026122014301200-abc.jpg").is_none());
        assert!(media_kind(".DS_Store").is_none());
        assert!(media_kind("readme.txt").is_none());
        assert_eq!(media_kind("shot.PNG"), Some("photo"));
        assert_eq!(media_kind("clip.MP4"), Some("video"));
    }
}
