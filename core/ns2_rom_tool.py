#!/usr/bin/env python3
"""NS2RomTool core engine: ROM inspection, SuperXCI splitting, SeedSwap USB push,
Sphaira FTP/MTP management, zero-AppleDouble mod upload, and offline homebrew updater.

Outputs structured JSON (or NDJSON progress events for long operations) so both the
native SwiftUI macOS app and terminal CLI share the exact same verified logic.
"""
import argparse
import ctypes
import ftplib
import hashlib
import io
import json
import os
import posixpath
import re
import shutil
import socket
import struct
import sys
import tempfile
import time
import urllib.request
import zipfile

try:
    from Crypto.Cipher import AES
    from Crypto.Hash import SHA256
    from Crypto.PublicKey import RSA
    from Crypto.Signature import pss
    HAS_CRYPTO = True
except Exception:
    HAS_CRYPTO = False

DEFAULT_KEYS_PATHS = [
    os.path.expanduser("~/.switch/prod.keys"),
    os.path.join(os.path.dirname(os.path.abspath(__file__)), "prod.keys"),
]
DEFAULT_SWITCH_IP = os.environ.get("NS2_SWITCH_IP", "")
DEFAULT_FTP_PORT = 5000
CACHE_DIR = os.path.expanduser("~/Library/Caches/NS2RomTool")
TITLEDB_VERSIONS_URL = "https://raw.githubusercontent.com/blawar/titledb/master/versions.json"
TITLEDB_TTL_SECONDS = 86400
BREWSTORE_CATALOG_URL = "https://raw.githubusercontent.com/HerXayah/brewstore-repo/main/catalog.json"
BREWSTORE_TTL_SECONDS = 21600
STORE_CACHE_DIR = os.path.join(CACHE_DIR, "store_downloads")
STORE_FAVORITES_PATH = os.path.join(CACHE_DIR, "store_favorites.json")
STORE_RECEIPTS_PATH = os.path.join(CACHE_DIR, "store_receipts.json")
BACKUP_ROOT = os.path.expanduser("~/Library/Application Support/NS2RomTool/backups")
CONFIG_BACKUP_DIR = os.path.join(BACKUP_ROOT, "configs")
ROLLBACK_BACKUP_DIR = os.path.join(BACKUP_ROOT, "rollbacks")
BACKUP_CONFIG_EXTS = {".ini", ".cfg", ".conf", ".json", ".toml", ".yaml", ".yml", ".txt", ".xml"}
MAX_CONFIG_FILE_BYTES = 10 * 1024 * 1024
STORE_MANUAL_ONLY_NAMES = {"kaihen", "kaihen-libs", "okaihen", "chlorine"}
PROTECTED_CONFIG_EXTS = {".ini", ".cfg", ".conf", ".json", ".toml", ".yaml", ".yml", ".sav", ".dat", ".txt", ".db", ".sqlite"}

VID_NINTENDO = 0x057E
PID_MTP = 0x201D
EP_OUT = 0x01
EP_IN = 0x81
STORAGE_INTERNAL = 0xFFFFFFFD
STORAGE_SD_HOME = 0xFFFFFFFE
STORAGE_SPHAIRA_SD = 0xFFFFFFFE
CHUNK_SIZE = 4 * 1024 * 1024

CONTENT_TYPES = {
    0: "Program",
    1: "Meta",
    2: "Control",
    3: "Manual",
    4: "Data",
    5: "PublicData",
}
META_TYPES = {
    0x80: "Application",
    0x81: "Patch",
    0x82: "AddOnContent",
    0x83: "Delta",
    0x84: "DataPatch",
}
SKIP_NAMES = {".DS_Store", "__MACOSX", "Thumbs.db", "desktop.ini"}


def emit(obj):
    print(json.dumps(obj, ensure_ascii=False), flush=True)


def find_keys_path(explicit=None):
    if explicit and os.path.isfile(explicit):
        return explicit
    for p in DEFAULT_KEYS_PATHS:
        if os.path.isfile(p):
            return p
    return None


def load_keys(path):
    keys = {}
    if not path or not os.path.isfile(path):
        return keys
    with open(path, "r", encoding="utf-8", errors="ignore") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            v = v.strip()
            if re.fullmatch(r"[0-9a-fA-F]+", v) and len(v) % 2 == 0:
                keys[k.strip()] = bytes.fromhex(v)
    return keys


# ---------------------------------------------------------------------------
# Nintendo Crypto Helpers (AES-XTS header, AES-CTR section, RSA-PSS sig2)
# ---------------------------------------------------------------------------

def aes_xts_nintendo_crypt(data, key, encrypt=False, sector_size=0x200):
    k1, k2 = key[:16], key[16:]
    c1 = AES.new(k1, AES.MODE_ECB)
    c2 = AES.new(k2, AES.MODE_ECB)
    out = bytearray(len(data))
    for i in range(0, len(data), sector_size):
        sec = i // sector_size
        tweak = bytearray(c2.encrypt(sec.to_bytes(16, "big")))
        block = data[i : i + sector_size]
        for j in range(0, len(block), 16):
            tb = bytes(tweak)
            x = bytes(a ^ b for a, b in zip(block[j : j + 16], tb))
            y = c1.encrypt(x) if encrypt else c1.decrypt(x)
            out[i + j : i + j + 16] = bytes(a ^ b for a, b in zip(y, tb))
            carry = 0
            for m in range(16):
                nv = ((tweak[m] << 1) | carry) & 0xFF
                carry = (tweak[m] >> 7) & 1
                tweak[m] = nv
            if carry:
                tweak[0] ^= 0x87
    return bytes(out)


def aes_ctr_read(f, base_off, key, ctr_upper, nca_off, length):
    f.seek(base_off + nca_off)
    data = f.read(length)
    c = AES.new(key, AES.MODE_ECB)
    out = bytearray(len(data))
    blk = nca_off // 16
    rem = nca_off % 16
    pos = 0
    if rem:
        ks = c.encrypt(ctr_upper + blk.to_bytes(8, "big"))
        t = min(16 - rem, len(data))
        for j in range(t):
            out[j] = data[j] ^ ks[rem + j]
        pos += t
        blk += 1
    while pos < len(data):
        ks = c.encrypt(ctr_upper + blk.to_bytes(8, "big"))
        t = min(16, len(data) - pos)
        for j in range(t):
            out[pos + j] = data[pos + j] ^ ks[j]
        pos += t
        blk += 1
    return bytes(out)


def read_pfs0_entries(f, base_off=0):
    f.seek(base_off)
    hdr = f.read(16)
    if len(hdr) < 16 or hdr[:4] != b"PFS0":
        return None
    nfiles, str_sz, _ = struct.unpack("<III", hdr[4:16])
    if nfiles > 4096 or str_sz > 1024 * 1024:
        return None
    ents = f.read(nfiles * 24)
    strs = f.read(str_sz)
    data_base = base_off + 16 + nfiles * 24 + str_sz
    out = []
    for i in range(nfiles):
        foff, fsz, no, _ = struct.unpack("<QQII", ents[i * 24 : i * 24 + 24])
        end = strs.find(b"\x00", no)
        name = strs[no : end if end >= 0 else None].decode("utf-8", "replace")
        out.append({"name": name, "offset": data_base + foff, "size": fsz})
    return out


def read_hfs0_entries(f, base_off):
    f.seek(base_off)
    hdr = f.read(16)
    if len(hdr) < 16 or hdr[:4] != b"HFS0":
        return None
    nfiles, str_sz, _ = struct.unpack("<III", hdr[4:16])
    if nfiles > 4096 or str_sz > 1024 * 1024:
        return None
    ents = f.read(nfiles * 0x40)
    strs = f.read(str_sz)
    data_base = base_off + 16 + nfiles * 0x40 + str_sz
    out = []
    for i in range(nfiles):
        foff, fsz, no, _ = struct.unpack("<QQII", ents[i * 0x40 : i * 0x40 + 24])
        end = strs.find(b"\x00", no)
        name = strs[no : end if end >= 0 else None].decode("utf-8", "replace")
        out.append({"name": name, "offset": data_base + foff, "size": fsz})
    return out


def parse_ticket_bytes(data):
    if len(data) < 0x184:
        return None
    sig_type = struct.unpack("<I", data[:4])[0]
    sig_sizes = {
        0x010000: 0x200 + 0x3C,
        0x010001: 0x100 + 0x3C,
        0x010002: 0x3C + 0x3C,
        0x010003: 0x200 + 0x3C,
        0x010004: 0x100 + 0x3C,
        0x010005: 0x3C + 0x3C,
    }
    sig_len = sig_sizes.get(sig_type)
    if not sig_len or len(data) < 4 + sig_len + 0x180:
        return None
    body = data[4 + sig_len :]
    enc_tkey = body[0x40:0x50]
    common = body[0x141] == 0
    kgi = body[0x145]
    rights_id = body[0x160:0x170].hex()
    return {
        "rights_id": rights_id,
        "enc_title_key": enc_tkey,
        "common": common,
        "kgi": kgi,
    }


def resolve_nca_body_key(hdr, keys, tickets):
    rid = hdr[0x230:0x240]
    kgi = max(hdr[0x206], hdr[0x220])
    gen = (kgi - 1) if kgi > 0 else 0
    if any(rid):
        rid_hex = rid.hex()
        tik = tickets.get(rid_hex)
        if tik and tik["common"]:
            tkek = keys.get(f"titlekek_{gen:02x}")
            if tkek:
                return AES.new(tkek, AES.MODE_ECB).decrypt(tik["enc_title_key"]), None
            return None, f"缺少 titlekek_{gen:02x}"
        if tik and not tik["common"]:
            return None, "个性化 Ticket（非通用）"
        return None, "缺少对应 .tik Ticket"
    ka_type = hdr[0x207]
    prefix = ["application", "ocean", "system"][ka_type] if ka_type < 3 else "application"
    kak_name = f"key_area_key_{prefix}_{gen:02x}"
    kak = keys.get(kak_name)
    if not kak:
        return None, f"缺少 {kak_name}"
    ka = AES.new(kak, AES.MODE_ECB).decrypt(hdr[0x300:0x340])
    return ka[0x20:0x30], None


def _reencrypt_nca_header(hdr, keys, target_dist, target_kg):
    """Return a newly decrypted-space NCA header (0xC00 bytes) with dist & key_generation
    and key_area re-encrypted to target_kg, or None if keys are missing or titlekey-based.
    """
    if any(hdr[0x230:0x240]):
        return None
    cur_kg = max(hdr[0x206], hdr[0x220])
    cur_idx = max(cur_kg - 1, 0)
    tgt_idx = max(target_kg - 1, 0)
    k_cur = keys.get(f"key_area_key_application_{cur_idx:02x}")
    k_tgt = keys.get(f"key_area_key_application_{tgt_idx:02x}")
    if not k_cur or not k_tgt:
        return None
    ka_plain = AES.new(k_cur, AES.MODE_ECB).decrypt(hdr[0x300:0x340])
    ka_new = AES.new(k_tgt, AES.MODE_ECB).encrypt(ka_plain)
    mod = bytearray(hdr)
    mod[0x204] = target_dist
    if target_kg <= 2:
        mod[0x206] = target_kg
        mod[0x220] = 0
    else:
        mod[0x206] = 2
        mod[0x220] = target_kg
    mod[0x300:0x340] = ka_new
    return bytes(mod)


def verify_program_rsa(f, soff, hdr, bkey, keys=None):
    """Equivalent to SeedSwap's npdm_signs_header(): read main.npdm ACID RSA-2048 modulus
    and verify hdr[0x100:0x200] (sig2) against SHA256(hdr[0x200:0x400]).
    If direct verify fails and keys are available (standard crypto), searches all
    (dist in {0,1}, key_generation in 0..22) to check if the original factory RSA-2048
    signature can be losslessly restored (e.g. MOD11.0.0 downgrades or dist=1->0 flips).
    """
    try:
        ms, me = struct.unpack("<II", hdr[0x240:0x248])
        if ms == 0 and me == 0:
            return {"status": "unknown", "detail": "无 ExeFS 分区"}
        fsh = hdr[0x400:0x600]
        enc_type = fsh[0x04]
        ctr_u = fsh[0x140:0x148][::-1]
        poff, psz = struct.unpack("<QQ", fsh[0x40:0x50])
        pfs_base = ms * 0x200 + poff
        if enc_type == 3:
            pfs_hdr = aes_ctr_read(f, soff, bkey, ctr_u, pfs_base, min(psz, 0x4000))
        elif enc_type == 1:
            f.seek(soff + pfs_base)
            pfs_hdr = f.read(min(psz, 0x4000))
        else:
            return {"status": "unknown", "detail": f"不支持的 ExeFS 加密类型 {enc_type}"}
        if pfs_hdr[:4] != b"PFS0":
            return {"status": "unknown", "detail": "ExeFS 非 PFS0"}
        pn, pssz, _ = struct.unpack("<III", pfs_hdr[4:16])
        pe = pfs_hdr[16 : 16 + pn * 24]
        ps = pfs_hdr[16 + pn * 24 : 16 + pn * 24 + pssz]
        pb = 16 + pn * 24 + pssz
        for i in range(pn):
            o, s, no, _ = struct.unpack("<QQII", pe[i * 24 : i * 24 + 24])
            end = ps.find(b"\x00", no)
            fn = ps[no : end if end >= 0 else None].decode("utf-8", "replace")
            if fn == "main.npdm":
                if enc_type == 3:
                    npdm = aes_ctr_read(f, soff, bkey, ctr_u, pfs_base + pb + o, s)
                else:
                    f.seek(soff + pfs_base + pb + o)
                    npdm = f.read(s)
                if npdm[:4] != b"META":
                    return {"status": "unknown", "detail": "main.npdm 魔数异常"}
                acid_off, acid_sz = struct.unpack("<II", npdm[0x78:0x80])
                acid = npdm[acid_off : acid_off + acid_sz]
                if len(acid) < 0x204 or acid[0x200:0x204] != b"ACID":
                    return {"status": "unknown", "detail": "main.npdm 缺少 ACID"}
                mod = int.from_bytes(acid[0x100:0x200], "big")
                pub = RSA.construct((mod, 65537))
                verifier = pss.new(pub, salt_bytes=32)
                sig2 = hdr[0x100:0x200]
                cur_dist = hdr[0x204]
                cur_kg = max(hdr[0x206], hdr[0x220])
                try:
                    verifier.verify(SHA256.new(hdr[0x200:0x400]), sig2)
                    return {
                        "status": "valid",
                        "restorable_with_dist1": False,
                        "restore_plan": None,
                        "detail": "原版 RSA-2048 签名有效",
                    }
                except Exception:
                    # Search lossless restoration combinations: (dist, key_generation)
                    if keys and not any(hdr[0x230:0x240]):
                        for t_kg in range(0, 22):
                            for t_dist in (1, 0):
                                if t_kg == cur_kg and t_dist == cur_dist:
                                    continue
                                cand_full = _reencrypt_nca_header(hdr, keys, t_dist, t_kg)
                                if not cand_full:
                                    continue
                                try:
                                    verifier.verify(SHA256.new(cand_full[0x200:0x400]), sig2)
                                    reasons = []
                                    if t_kg != cur_kg:
                                        reasons.append(f"加密代数 kg {cur_kg}→{t_kg}")
                                    if t_dist != cur_dist:
                                        reasons.append(f"卡带标志 dist {cur_dist}→{t_dist}")
                                    plan = {
                                        "cur_dist": cur_dist,
                                        "orig_dist": t_dist,
                                        "cur_kg": cur_kg,
                                        "orig_kg": t_kg,
                                        "summary": "、".join(reasons),
                                    }
                                    return {
                                        "status": "restorable",
                                        "restorable_with_dist1": (t_dist == 1 and cur_dist == 0),
                                        "restore_plan": plan,
                                        "detail": f"当前签名失效，但可无损洗白还原原厂 RSA-2048 签名（{plan['summary']}）！",
                                    }
                                except Exception:
                                    pass
                    return {
                        "status": "invalid",
                        "restorable_with_dist1": False,
                        "restore_plan": None,
                        "detail": "原版 RSA-2048 签名已不可逆失效（正文被魔改或 eShop 去票据重打包）",
                    }
        return {"status": "unknown", "detail": "ExeFS 中未找到 main.npdm"}
    except Exception as e:
        return {"status": "unknown", "detail": f"验签读取异常: {e}"}


def extract_nacp_info(f, soff, hdr, bkey):
    """Parse control.nacp inside Control NCA RomFS (IVFC level 5) for game title & display_version."""
    try:
        ms, me = struct.unpack("<II", hdr[0x240:0x248])
        if ms == 0 and me == 0:
            return None, None
        fsh = hdr[0x400:0x600]
        enc_type = fsh[0x04]
        ctr_u = fsh[0x140:0x148][::-1]
        # IVFC header starts at fsh+0x08; 6 levels at +0x18..+0xA8; level 5 (RomFS data) is at fsh[0x90:0xA0]
        lv5_off, lv5_sz = struct.unpack("<QQ", fsh[0x90:0xA0])
        if lv5_sz < 0x50:
            return None, None
        rom_base = ms * 0x200 + lv5_off

        def read_rom(rel, ln):
            if enc_type == 3:
                return aes_ctr_read(f, soff, bkey, ctr_u, rom_base + rel, ln)
            f.seek(soff + rom_base + rel)
            return f.read(ln)

        rhdr = read_rom(0, 0x50)
        if len(rhdr) < 0x50 or struct.unpack("<Q", rhdr[0:8])[0] != 0x50:
            return None, None
        fmeta_off, fmeta_sz, data_off = struct.unpack("<QQQ", rhdr[0x38:0x50])
        if fmeta_sz == 0 or fmeta_sz > 2 * 1024 * 1024:
            return None, None
        fmeta = read_rom(fmeta_off, fmeta_sz)
        pos = 0
        nacp_off = nacp_sz = None
        while pos + 0x20 <= len(fmeta):
            foff, fsz = struct.unpack("<QQ", fmeta[pos + 0x08 : pos + 0x18])
            nlen = struct.unpack("<I", fmeta[pos + 0x1C : pos + 0x20])[0]
            nm = fmeta[pos + 0x20 : pos + 0x20 + nlen].decode("utf-8", "ignore")
            if nm == "control.nacp":
                nacp_off = data_off + foff
                nacp_sz = fsz
                break
            step = (0x20 + nlen + 3) & ~3
            if step <= 0:
                break
            pos += step
        if nacp_off is None or nacp_sz < 0x3070:
            return None, None
        nacp = read_rom(nacp_off, 0x3080)
        titles = {}
        for idx, lang in [(14, "zh-Hans"), (15, "zh-Hant"), (0, "en-US"), (1, "en-GB"), (2, "ja")]:
            chunk = nacp[idx * 0x300 : idx * 0x300 + 0x200]
            t = chunk.split(b"\x00", 1)[0].decode("utf-8", "ignore").strip()
            if t:
                titles[lang] = t
        disp_ver = nacp[0x3060:0x3070].split(b"\x00", 1)[0].decode("utf-8", "ignore").strip()
        return titles, disp_ver
    except Exception:
        return None, None


# ---------------------------------------------------------------------------
# Public TitleDB Metadata Lookup (cached locally in ~/Library/Caches/NS2RomTool)
# ---------------------------------------------------------------------------

def _load_versions_db():
    os.makedirs(CACHE_DIR, exist_ok=True)
    vpath = os.path.join(CACHE_DIR, "versions.json")
    need_fetch = True
    if os.path.isfile(vpath) and (time.time() - os.path.getmtime(vpath)) < TITLEDB_TTL_SECONDS:
        need_fetch = False
    if need_fetch:
        try:
            req = urllib.request.Request(TITLEDB_VERSIONS_URL, headers={"User-Agent": "NS2RomTool/1.0"})
            with urllib.request.urlopen(req, timeout=10) as r:
                data = r.read()
            if len(data) > 10000:
                with open(vpath + ".tmp", "wb") as fp:
                    fp.write(data)
                os.replace(vpath + ".tmp", vpath)
        except Exception:
            pass
    if os.path.isfile(vpath):
        try:
            return json.load(open(vpath, "r", encoding="utf-8"))
        except Exception:
            return {}
    return {}


def lookup_titledb(tid):
    """Fetch & cache official title name + latest official patch version for a 16-hex TitleID."""
    if not tid or len(tid) != 16:
        return {}
    tid_up = tid.upper()
    # Derive base Application TitleID for patch/DLC lookups
    base_val = int(tid_up, 16) & ~0xFFF
    base_low = f"{base_val:016x}"
    out = {"titledb_name": "", "latest_official_ver": None}

    # 1. Official latest version from blawar/titledb versions.json
    vdb = _load_versions_db()
    vmap = vdb.get(base_low) or vdb.get(tid_up.lower())
    if isinstance(vmap, dict) and vmap:
        try:
            out["latest_official_ver"] = max(int(k) for k in vmap.keys() if str(k).isdigit())
        except Exception:
            pass

    # 2. Per-TID name cache via lightweight tinfoil.io title page
    os.makedirs(CACHE_DIR, exist_ok=True)
    cpath = os.path.join(CACHE_DIR, "titles_cache.json")
    cache = {}
    if os.path.isfile(cpath):
        try:
            cache = json.load(open(cpath, "r", encoding="utf-8"))
        except Exception:
            cache = {}

    if tid_up in cache:
        out["titledb_name"] = cache[tid_up]
        return out

    for probe_tid in (tid_up, base_low.upper()):
        try:
            req = urllib.request.Request(
                f"https://tinfoil.io/Title/{probe_tid}",
                headers={"User-Agent": "NS2RomTool/1.0"},
            )
            with urllib.request.urlopen(req, timeout=5) as r:
                html = r.read(16384).decode("utf-8", "ignore")
            m = re.search(r"<title>\s*(.*?)\s*</title>", html, re.S)
            if m:
                title = m.group(1).strip()
                if title and title.lower() not in ("tinfoil", "not found", "error", "404"):
                    out["titledb_name"] = title
                    cache[tid_up] = title
                    try:
                        with open(cpath, "w", encoding="utf-8") as fp:
                            json.dump(cache, fp, ensure_ascii=False, indent=2)
                    except Exception:
                        pass
                    break
        except Exception:
            break
    return out


def sanitize_ascii_name(raw_name, fallback="Game"):
    if not raw_name:
        return fallback
    # Strip bracket tags like [0100...] [v0] [UPD] (MOD...)
    s = re.sub(r"\[[^\]]*\]", " ", raw_name)
    s = re.sub(r"\([^)]*\)", " ", s)
    # Keep ASCII letters and digits
    parts = re.findall(r"[A-Za-z0-9]+", s)
    if not parts:
        return fallback
    joined = "".join(p[0].upper() + p[1:] if len(p) > 1 else p.upper() for p in parts)
    return joined[:48] or fallback


def inspect_nup(path):
    fsize = os.path.getsize(path)
    basename = os.path.basename(path)
    issues = []
    warnings = []
    titles = []
    display_name = ""
    display_version = ""
    ascii_hint = ""

    with open(path, "rb") as f:
        magic = f.read(4)
        if magic != b"TOC\x01":
            return {
                "path": path,
                "filename": basename,
                "size": fsize,
                "format": "nup",
                "status": "error",
                "verdict": "无效的 .nup 文件头（非 TOC\\x01）",
                "issues": ["文件头不是 TOC\\x01，可能已损坏或不是标准 .nup"],
                "warnings": [],
                "titles": [],
                "recommended_name": basename,
                "push_rank": 0,
            }
        # Scan header/TOC area for structured metadata and Title IDs
        f.seek(0)
        head = f.read(min(fsize, 0x20000))
        # Read TOC header (uint32 count at offset 4 or scan 16-hex ASCII / binary Title IDs)
        tids_found = []
        # NUP TOC entries commonly embed UTF-8 paths like "0400a3a01ee4c000/..." or binary 8-byte TIDs
        for m in re.finditer(rb"(0[145][0-9a-fA-F]{14})", head):
            tid = m.group(1).decode("ascii").upper()
            if tid not in tids_found:
                tids_found.append(tid)
        # Also read tail metadata (NUP often puts TLV / NACP / JSON at end of file)
        tail_sz = min(fsize, 0x80000)
        f.seek(max(0, fsize - tail_sz))
        tail = f.read(tail_sz)
        for m in re.finditer(rb"(0[145][0-9a-fA-F]{14})", tail):
            tid = m.group(1).decode("ascii").upper()
            if tid not in tids_found:
                tids_found.append(tid)
        # Look for version string in tail
        vm = re.search(rb"\b([0-9]+\.[0-9]+\.[0-9]+[a-z]?)\b", tail)
        if vm:
            display_version = vm.group(1).decode("ascii", "ignore")

    # Classify found TIDs
    has_dlc = False
    primary_tid = None
    for tid in tids_found:
        v = int(tid, 16)
        low = v & 0xFFF
        if low == 0x000:
            kind = "Application"
            if not primary_tid:
                primary_tid = tid
        elif low == 0x800:
            kind = "Patch"
        else:
            kind = "AddOnContent"
            has_dlc = True
        titles.append({"title_id": tid, "type": kind, "version": 0, "display_version": display_version if kind != "AddOnContent" else ""})

    # Fallback: extract TID/version from filename if present
    fn_tid = re.search(r"\[([0-9A-Fa-f]{16})\]", basename)
    fn_ver = re.search(r"\[v([0-9]+)\]", basename)
    if not primary_tid and fn_tid:
        primary_tid = fn_tid.group(1).upper()
        titles.append({"title_id": primary_tid, "type": "Application", "version": int(fn_ver.group(1)) if fn_ver else 0, "display_version": display_version})

    int_ver = int(fn_ver.group(1)) if fn_ver else 0
    ascii_hint = sanitize_ascii_name(os.path.splitext(basename)[0], fallback="Switch2Game")
    rec_name = f"{ascii_hint}[{primary_tid}][v{int_ver}].nup" if primary_tid else f"{ascii_hint}.nup"

    if not basename.isascii() or basename != rec_name:
        warnings.append(f"文件名不完全符合 SeedSwap 规范，推送时将自动命名为：{rec_name}")
    if has_dlc:
        warnings.append("包含内置 DLC：SeedSwap USB 会先在 SD 卡暂存并拆包，请确认 SD 卡有足够空间")
    if fsize > 4 * 1024**3:
        warnings.append(f"体积 {fsize / (1024**3):.2f} GiB (>4 GiB)，请使用「Add Home (Internal) 机身内置」流式直推")

    status = "error" if issues else ("warn" if warnings else "ok")
    verdict = "可正常 USB 流式直推至 SeedSwap" if not issues else issues[0]
    return {
        "path": path,
        "filename": basename,
        "size": fsize,
        "format": "nup",
        "game_name": display_name or ascii_hint,
        "display_version": display_version,
        "primary_title_id": primary_tid or "",
        "primary_version": int_ver,
        "primary_kind": "Application",
        "has_ticket": None,
        "rsa_status": "nup_donor",
        "rsa_detail": ".nup 明文包将由 SeedSwap 自动借用宿主签名（donor signing）",
        "restorable_with_dist1": False,
        "multi_content": len(titles) > 1,
        "has_bundled_dlc": has_dlc,
        "status": status,
        "verdict": verdict,
        "issues": issues,
        "warnings": warnings,
        "titles": titles,
        "recommended_name": rec_name,
        "push_rank": 0,
    }


def inspect_rom(path, keys_path=None):
    path = os.path.abspath(path)
    if not os.path.isfile(path):
        return {"path": path, "filename": os.path.basename(path), "status": "error", "verdict": "文件不存在", "issues": ["文件不存在"], "warnings": []}

    ext = os.path.splitext(path)[1].lower()
    basename = os.path.basename(path)
    fsize = os.path.getsize(path)

    if ext == ".nup":
        return inspect_nup(path)

    if ext in (".nsz", ".xcz"):
        fn_tid = re.search(r"\[([0-9A-Fa-f]{16})\]", basename)
        fn_ver = re.search(r"\[v([0-9]+)\]", basename)
        tid = fn_tid.group(1).upper() if fn_tid else ""
        ver = int(fn_ver.group(1)) if fn_ver else 0
        asc = sanitize_ascii_name(os.path.splitext(basename)[0])
        rec = f"{asc}[{tid}][v{ver}]{ext}" if tid else f"{asc}{ext}"
        rank = 0
        if tid:
            low = int(tid, 16) & 0xFFF
            rank = 1 if low == 0x800 else (2 if low != 0 else 0)
        warns = [f"{ext.upper()} 为压缩格式，暂不深度解密 NCA；请确保来源为原版带 Ticket 压缩包"]
        if basename != rec or not basename.isascii():
            warns.append(f"建议规范名：{rec}")
        return {
            "path": path, "filename": basename, "size": fsize, "format": ext.lstrip("."),
            "game_name": asc, "display_version": "", "primary_title_id": tid, "primary_version": ver,
            "primary_kind": ["Application", "Patch", "AddOnContent"][rank],
            "has_ticket": None, "rsa_status": "skipped", "rsa_detail": "压缩格式跳过深度验签",
            "restorable_with_dist1": False, "multi_content": False, "has_bundled_dlc": False,
            "status": "warn", "verdict": f"{ext.upper()} 压缩包（可直推，但未验内部签名）",
            "issues": [], "warnings": warns, "titles": [], "recommended_name": rec, "push_rank": rank,
        }

    if not HAS_CRYPTO:
        return {"path": path, "filename": basename, "size": fsize, "status": "error", "verdict": "缺少 pycryptodome 加密库", "issues": ["未安装 Crypto/pycryptodome"], "warnings": []}

    kp = find_keys_path(keys_path)
    keys = load_keys(kp)
    if "header_key" not in keys:
        return {"path": path, "filename": basename, "size": fsize, "status": "error", "verdict": "未找到有效的 prod.keys", "issues": [f"未找到 header_key（检查路径：{kp or '无'}）"], "warnings": []}

    issues = []
    warnings = []
    entries = None
    fmt = None

    with open(path, "rb") as f:
        head4 = f.read(4)
        if head4 == b"PFS0":
            fmt = "nsp"
            entries = read_pfs0_entries(f, 0)
        else:
            f.seek(0x100)
            if f.read(4) == b"HEAD":
                fmt = "xci"
                f.seek(0x130)
                roff, _ = struct.unpack("<QQ", f.read(16))
                parts = read_hfs0_entries(f, roff) or []
                for p in parts:
                    if p["name"] == "secure":
                        entries = read_hfs0_entries(f, p["offset"])
                        break
        if not entries:
            return {
                "path": path, "filename": basename, "size": fsize, "format": fmt or "unknown",
                "status": "error", "verdict": "无法识别的 ROM 容器或文件已损坏",
                "issues": ["不是有效的 NSP (PFS0) 或 XCI (HEAD/secure) 文件"], "warnings": [],
                "titles": [], "recommended_name": basename, "push_rank": 0,
            }

        # 1. Parse all tickets & certs
        tickets = {}
        cert_count = 0
        personalized_tik = False
        for e in entries:
            if e["name"].endswith(".tik"):
                f.seek(e["offset"])
                tk = parse_ticket_bytes(f.read(min(e["size"], 0x1000)))
                if tk:
                    tickets[tk["rights_id"]] = tk
                    if not tk["common"]:
                        personalized_tik = True
            elif e["name"].endswith(".cert"):
                cert_count += 1

        # 2. Inspect all NCAs
        titles = []
        nca_records = []
        nacp_titles = {}
        nacp_disp_ver = ""
        rsa_results = []
        has_ticket_nca = False
        has_cart_nca = False
        program_ncas = []

        for e in entries:
            if not e["name"].endswith(".nca"):
                continue
            f.seek(e["offset"])
            raw_hdr = f.read(0xC00)
            if len(raw_hdr) < 0xC00:
                continue
            hdr = aes_xts_nintendo_crypt(raw_hdr, keys["header_key"], encrypt=False)
            magic = hdr[0x200:0x204]
            if magic not in (b"NCA2", b"NCA3"):
                continue
            dist = hdr[0x204]
            ctype = hdr[0x205]
            tid = struct.unpack("<Q", hdr[0x210:0x218])[0]
            kgi = max(hdr[0x206], hdr[0x220])
            rid = hdr[0x230:0x240]
            has_rid = any(rid)
            if has_rid:
                has_ticket_nca = True
            if dist == 1:
                has_cart_nca = True

            bkey, key_err = resolve_nca_body_key(hdr, keys, tickets)
            rec = {
                "name": e["name"],
                "size": e["size"],
                "type": CONTENT_TYPES.get(ctype, str(ctype)),
                "title_id": f"{tid:016X}",
                "dist": dist,
                "kgi": kgi,
                "has_rights_id": has_rid,
                "key_error": key_err,
            }
            nca_records.append(rec)

            # Meta -> parse CNMT
            if ctype == 1 and bkey:
                try:
                    ms, me = struct.unpack("<II", hdr[0x240:0x248])
                    s_off, s_sz = ms * 0x200, (me - ms) * 0x200
                    fsh = hdr[0x400:0x600]
                    enc_type = fsh[0x04]
                    ctr_u = fsh[0x140:0x148][::-1]
                    poff, psz = struct.unpack("<QQ", fsh[0x40:0x50])
                    dec = aes_ctr_read(f, e["offset"], bkey, ctr_u, s_off, s_sz) if enc_type == 3 else b""
                    pfs = dec[poff : poff + psz]
                    if pfs[:4] == b"PFS0":
                        pn, pssz, _ = struct.unpack("<III", pfs[4:16])
                        pe, ps = pfs[16 : 16 + pn * 24], pfs[16 + pn * 24 : 16 + pn * 24 + pssz]
                        pb = 16 + pn * 24 + pssz
                        for i in range(pn):
                            o, s, no, _ = struct.unpack("<QQII", pe[i * 24 : i * 24 + 24])
                            cnmt = pfs[pb + o : pb + o + s]
                            ctid, cver, ctype_m, _, exthdr_sz, ccnt, _ = struct.unpack("<QIBBHHH", cnmt[:20])
                            other_id = 0
                            if exthdr_sz >= 8 and len(cnmt) >= 0x28:
                                other_id = struct.unpack("<Q", cnmt[0x20:0x28])[0]
                            ncas = [e["name"]]
                            pos = 0x20 + exthdr_sz
                            for _j in range(ccnt):
                                if pos + 0x38 <= len(cnmt):
                                    ncaid = cnmt[pos + 0x20 : pos + 0x30].hex()
                                    ncas.append(ncaid + ".nca")
                                pos += 0x38
                            titles.append({
                                "title_id": f"{ctid:016X}",
                                "type": META_TYPES.get(ctype_m, hex(ctype_m)),
                                "version": cver,
                                "other_id": f"{other_id:016X}" if other_id else "",
                                "ncas": ncas,
                            })
                except Exception:
                    pass

            # Control -> parse NACP
            elif ctype == 2 and bkey:
                tmap, dver = extract_nacp_info(f, e["offset"], hdr, bkey)
                if tmap:
                    nacp_titles.update(tmap)
                if dver:
                    nacp_disp_ver = dver

            # Program -> RSA-2048 verify (with automatic lossless restoration search)
            elif ctype == 0:
                program_ncas.append(rec)
                if bkey:
                    vr = verify_program_rsa(f, e["offset"], hdr, bkey, keys=keys)
                    vr["nca"] = e["name"]
                    vr["dist"] = dist
                    vr["has_rights_id"] = has_rid
                    rsa_results.append(vr)
                elif key_err:
                    issues.append(f"Program NCA ({e['name']}) 解密失败：{key_err}")

    # Determine primary title, kind, version, and SeedSwap push rank
    apps = [t for t in titles if t["type"] == "Application"]
    patches = [t for t in titles if t["type"] == "Patch"]
    dlcs = [t for t in titles if t["type"] == "AddOnContent"]
    has_bundled_dlc = bool(apps and dlcs)
    multi_content = len(titles) > 1

    if apps:
        primary = apps[0]
        push_rank = 0
        # If bundled update exists in same container, display highest version
        primary_ver = max([primary["version"]] + [p["version"] for p in patches]) if patches else primary["version"]
    elif patches:
        primary = patches[0]
        push_rank = 1
        primary_ver = primary["version"]
    elif dlcs:
        primary = dlcs[0]
        push_rank = 2
        primary_ver = primary["version"]
    else:
        primary = {"title_id": "", "type": "Unknown", "version": 0}
        push_rank = 0
        primary_ver = 0

    # TitleDB online/cached metadata enrichment
    tdb = lookup_titledb(primary["title_id"]) if primary["title_id"] else {}
    titledb_name = tdb.get("titledb_name", "")
    latest_official_ver = tdb.get("latest_official_ver")

    display_game_name = (
        nacp_titles.get("zh-Hans")
        or nacp_titles.get("zh-Hant")
        or nacp_titles.get("en-US")
        or nacp_titles.get("en-GB")
        or titledb_name
        or nacp_titles.get("ja")
        or os.path.splitext(basename)[0]
    )
    ascii_source = (
        nacp_titles.get("en-US")
        or nacp_titles.get("en-GB")
        or (titledb_name if titledb_name.isascii() else "")
        or os.path.splitext(basename)[0]
    )
    ascii_game_name = sanitize_ascii_name(ascii_source, fallback="SwitchGame")
    rec_ext = "." + fmt
    rec_name = (
        f"{ascii_game_name}[{primary['title_id']}][v{primary_ver}]{rec_ext}"
        if primary["title_id"]
        else f"{ascii_game_name}{rec_ext}"
    )

    # Evaluate SeedSwap Add Home safety rules!
    if personalized_tik:
        issues.append("包含个性化 Ticket（非通用 Common Ticket），其他主机无法直接解密")

    rsa_status = "none"
    rsa_detail = "无 Program NCA（纯 DLC 或数据）"
    restorable_dist1 = False
    restore_plan = None
    if rsa_results:
        statuses = [r["status"] for r in rsa_results]
        restorable_dist1 = any(r.get("restorable_with_dist1") for r in rsa_results)
        plans = [r.get("restore_plan") for r in rsa_results if r.get("restore_plan")]
        if plans:
            restore_plan = plans[0]
        if all(s == "valid" for s in statuses):
            rsa_status = "valid"
            rsa_detail = "全部 Program NCA 原版 RSA-2048 签名验证通过"
        elif all(s in ("valid", "restorable") for s in statuses) and any(s == "restorable" for s in statuses):
            rsa_status = "restorable"
            rsa_detail = f"可无损洗白还原原厂 RSA-2048 签名（{restore_plan['summary']}）"
        elif any(s == "invalid" for s in statuses):
            rsa_status = "invalid"
            rsa_detail = "原版 RSA-2048 签名已不可逆失效（正文魔改或 eShop 去票据重打包）"
        else:
            rsa_status = "unknown"
            rsa_detail = rsa_results[0]["detail"]

    # Check the exact SeedSwap home.c:392 trap!
    seedswap_skips_codeinfo = bool(program_ncas) and not has_ticket_nca and not has_cart_nca
    if rsa_status == "restorable":
        issues.append(
            f"当前 NCA 头部已被修改导致原厂 RSA 签名失效（{restore_plan['summary']}），直接推送会无法启动；"
            "但正文完好，点击「一键无损洗白」即可 100% 还原为任天堂原厂签名通过的规范包！"
        )
    elif seedswap_skips_codeinfo:
        issues.append(
            "致命坑包（无 Ticket + dist=0 + 原签名失效）：SeedSwap Add Home 会跳过 codeinfo（code_infos=0），"
            "安装后桌面必报「无法启动软件」！建议换用原版带 .tik/.cert 的独立 .nsp 分包。"
        )
    elif rsa_status == "invalid":
        issues.append(
            "Program NCA 的原版 RSA-2048 签名校验未通过且无法还原（正文被魔改或去票据重打包），"
            "Switch 2 Loader 校验大概率会报「无法启动软件」或闪退，建议换原版干净包。"
        )

    if has_bundled_dlc:
        warnings.append(
            f"单文件整合包内置了 {len(dlcs)} 个 DLC：SeedSwap Add Home 不会自动安装整合包里的 DLC，"
            "请使用「一键规范化/拆包」拆成独立文件再分步安装。"
        )
    elif multi_content and patches and apps:
        warnings.append("单文件内合并了本体 + 升级补丁（如需独立管理或含降级签名，可一键规范化拆包）")

    if latest_official_ver is not None and primary["type"] in ("Application", "Patch") and latest_official_ver > primary_ver:
        warnings.append(f"TitleDB 提示：该游戏官方存在更新补丁（最新整数版本 v{latest_official_ver}，当前 v{primary_ver}）")

    if not basename.isascii() or basename != rec_name:
        warnings.append(f"文件名不符合 SeedSwap 纯 ASCII 双括号规范，推送或洗白时将规范命名为：{rec_name}")

    can_normalize = bool(
        (rsa_status == "restorable" and restore_plan is not None)
        or (has_bundled_dlc and rsa_status in ("valid", "restorable", "none"))
    )

    if issues:
        status = "error"
        verdict = (
            f"可一键无损洗白：还原原厂签名（{restore_plan['summary']}）后即可推送"
            if rsa_status == "restorable"
            else "拦截：检测到不兼容 SeedSwap Add Home 的问题"
        )
    elif warnings:
        status = "warn"
        verdict = "可推送（有注意事项，请看下方提示）"
    else:
        status = "ok"
        verdict = "体检通过：原版干净包，可直接推送 SeedSwap"

    return {
        "path": path,
        "filename": basename,
        "size": fsize,
        "format": fmt,
        "game_name": display_game_name,
        "ascii_name": ascii_game_name,
        "display_version": nacp_disp_ver,
        "primary_title_id": primary["title_id"],
        "primary_version": primary_ver,
        "primary_kind": primary["type"],
        "has_ticket": bool(tickets) or has_ticket_nca,
        "ticket_count": len(tickets),
        "cert_count": cert_count,
        "has_cart_dist": has_cart_nca,
        "rsa_status": rsa_status,
        "rsa_detail": rsa_detail,
        "restorable_with_dist1": restorable_dist1,
        "restore_plan": restore_plan,
        "can_normalize": can_normalize,
        "titledb_name": titledb_name,
        "latest_official_ver": latest_official_ver,
        "multi_content": multi_content,
        "has_bundled_dlc": has_bundled_dlc,
        "status": status,
        "verdict": verdict,
        "issues": issues,
        "warnings": warnings,
        "titles": titles,
        "recommended_name": rec_name,
        "push_rank": push_rank,
    }


# ---------------------------------------------------------------------------
# SuperXCI / Multi-content Splitter (outputs clean SeedSwap-named NSPs)
# ---------------------------------------------------------------------------

def build_pfs0_file(out_path, file_specs, src_f, header_overrides=None, progress_cb=None):
    """Stream-write a PFS0 (.nsp) file from (name, src_offset, size) entries."""
    header_overrides = header_overrides or {}
    str_buf = bytearray()
    entries_meta = []
    cur_off = 0
    total_data = sum(sz for _, _, sz in file_specs)
    for name, soff, sz in file_specs:
        no = len(str_buf)
        str_buf += name.encode("utf-8") + b"\x00"
        entries_meta.append((cur_off, sz, no, soff, name))
        cur_off += sz
    # Align string table to 16 bytes
    pad = (16 - ((16 + len(file_specs) * 24 + len(str_buf)) % 16)) % 16
    str_buf += b"\x00" * pad

    hdr = bytearray()
    hdr += struct.pack("<4sIII", b"PFS0", len(file_specs), len(str_buf), 0)
    for off, sz, no, _, _ in entries_meta:
        hdr += struct.pack("<QQII", off, sz, no, 0)
    hdr += str_buf

    written = 0
    tmp_path = out_path + ".partial"
    with open(tmp_path, "wb") as out:
        out.write(hdr)
        for _, sz, _, soff, name in entries_meta:
            src_f.seek(soff)
            rem = sz
            if name in header_overrides:
                ov = header_overrides[name]
                out.write(ov)
                src_f.seek(soff + len(ov))
                rem -= len(ov)
                written += len(ov)
            while rem > 0:
                chunk = src_f.read(min(rem, CHUNK_SIZE))
                if not chunk:
                    raise RuntimeError(f"Unexpected EOF reading {name}")
                out.write(chunk)
                rem -= len(chunk)
                written += len(chunk)
                if progress_cb:
                    progress_cb(written, total_data)
    os.replace(tmp_path, out_path)


def split_container(path, out_dir, restore_cart_dist=False, keys_path=None):
    info = inspect_rom(path, keys_path)
    if info.get("format") not in ("xci", "nsp"):
        raise RuntimeError(f"只支持拆分 .xci / .nsp 整合包（当前格式：{info.get('format')}）")
    titles = info.get("titles", [])
    if not titles:
        raise RuntimeError("未在包内解析到任何 CNMT 内容列表，无法拆分")

    os.makedirs(out_dir, exist_ok=True)
    kp = find_keys_path(keys_path)
    keys = load_keys(kp)
    ascii_name = info.get("ascii_name") or sanitize_ascii_name(info.get("game_name", "Game"))

    outputs = []
    with open(path, "rb") as f:
        if info["format"] == "nsp":
            entries = read_pfs0_entries(f, 0)
        else:
            f.seek(0x130)
            roff, _ = struct.unpack("<QQ", f.read(16))
            parts = read_hfs0_entries(f, roff) or []
            sec = next((p for p in parts if p["name"] == "secure"), None)
            entries = read_hfs0_entries(f, sec["offset"]) if sec else None
        if not entries:
            raise RuntimeError("无法读取容器条目")
        by_name = {e["name"].lower(): e for e in entries}

        for idx, t in enumerate(titles):
            tid = t["title_id"]
            ver = t["version"]
            ttype = t["type"]
            specs = []
            overrides = {}
            restored_valid = False

            for nca_name in t.get("ncas", []):
                ent = by_name.get(nca_name.lower())
                if not ent:
                    continue
                specs.append((ent["name"], ent["offset"], ent["size"]))
                if restore_cart_dist and ttype == "Application" and "header_key" in keys:
                    f.seek(ent["offset"])
                    raw_h = f.read(0xC00)
                    dec_h = aes_xts_nintendo_crypt(raw_h, keys["header_key"], encrypt=False)
                    if dec_h[0x200:0x204] in (b"NCA2", b"NCA3") and dec_h[0x204] == 0 and not any(dec_h[0x230:0x240]):
                        mod_h = bytearray(dec_h)
                        mod_h[0x204] = 1
                        if dec_h[0x205] == 0:
                            bkey, _ = resolve_nca_body_key(bytes(mod_h), keys, {})
                            if bkey:
                                vr = verify_program_rsa(f, ent["offset"], bytes(mod_h), bkey)
                                if vr["status"] == "valid":
                                    restored_valid = True
                        overrides[ent["name"]] = aes_xts_nintendo_crypt(bytes(mod_h), keys["header_key"], encrypt=True)

            # Attach matching ticket/cert if present
            tid_low = tid.lower()
            for en, ent in by_name.items():
                if (en.endswith(".tik") or en.endswith(".cert")) and en.startswith(tid_low):
                    specs.append((ent["name"], ent["offset"], ent["size"]))

            out_name = f"{ascii_name}[{tid}][v{ver}].nsp"
            out_path = os.path.join(out_dir, out_name)
            emit({"event": "split_start", "index": idx + 1, "total": len(titles), "name": out_name, "type": ttype})

            last_t = [0.0]
            def on_prog(w, tot):
                now = time.monotonic()
                if now - last_t[0] >= 0.25 or w >= tot:
                    last_t[0] = now
                    emit({"event": "progress", "file": out_name, "sent": w, "total": tot, "pct": round(w * 100.0 / max(tot, 1), 1)})

            build_pfs0_file(out_path, specs, f, header_overrides=overrides, progress_cb=on_prog)
            sub_check = inspect_rom(out_path, keys_path)
            outputs.append({
                "path": out_path,
                "name": out_name,
                "type": ttype,
                "size": os.path.getsize(out_path),
                "restored_dist1": bool(overrides),
                "restored_sig_valid": restored_valid,
                "inspect": sub_check,
            })

    emit({"event": "done", "outputs": outputs})


def _hash_stream_file_segment(f, offset, length, first_chunk_override=None):
    h = hashlib.sha256()
    rem = length
    pos = offset
    if first_chunk_override:
        h.update(first_chunk_override)
        pos += len(first_chunk_override)
        rem -= len(first_chunk_override)
    f.seek(pos)
    while rem > 0:
        b = f.read(min(rem, CHUNK_SIZE))
        if not b:
            break
        h.update(b)
        rem -= len(b)
    return h.hexdigest()


def normalize_rom(path, out_dir, keys_path=None):
    """Losslessly normalize a ROM without touching the original file:
    - Single-content XCI with restorable NCA headers (e.g. MOD11.0.0 key_gen downgrade):
      streams a clean copy with restored (dist, key_generation, key_area) on all NCAs,
      recalculates secure HFS0 + root HFS0 + XCI header hashes, verifies full SHA-256
      of every NCA against its original content ID, and saves under SeedSwap pure-ASCII name.
    - Multi-content XCI/NSP or restorable NSP:
      outputs split/clean SeedSwap-named NSPs with restored NCA headers.
    """
    info = inspect_rom(path, keys_path)
    fmt = info.get("format")
    if fmt not in ("xci", "nsp"):
        raise RuntimeError(f"当前格式 ({fmt}) 不支持无损洗白（仅支持 .xci / .nsp）")

    plan = info.get("restore_plan")
    if info.get("rsa_status") == "invalid":
        raise RuntimeError("该包原厂 RSA-2048 签名已不可逆失效（正文被魔改或 eShop 去票据重打包），无法无损洗白，请换原版干净包。")

    os.makedirs(out_dir, exist_ok=True)
    kp = find_keys_path(keys_path)
    keys = load_keys(kp)

    # Case 1: Single-content XCI -> preserve genuine XCI container with restored NCA headers & HFS0 hashes!
    if fmt == "xci" and not info.get("multi_content") and plan:
        out_name = info["recommended_name"]
        out_path = os.path.join(out_dir, out_name)
        tmp_path = out_path + ".partial"
        if os.path.abspath(path) == os.path.abspath(out_path):
            raise RuntimeError("输出路径与原文件相同，请选择其他输出目录以保护原文件")

        total_size = os.path.getsize(path)
        emit({"event": "start", "file": out_name, "step": f"正在无损洗白 {out_name}（{plan['summary']}）..."})

        # Step A: Stream-copy XCI with progress
        copied = 0
        last_t = 0.0
        with open(path, "rb") as src, open(tmp_path, "wb") as dst:
            while True:
                buf = src.read(CHUNK_SIZE)
                if not buf:
                    break
                dst.write(buf)
                copied += len(buf)
                now = time.monotonic()
                if now - last_t >= 0.25 or copied >= total_size:
                    last_t = now
                    emit({
                        "event": "progress",
                        "file": out_name,
                        "sent": copied,
                        "total": total_size,
                        "pct": round(copied * 70.0 / max(total_size, 1), 1),
                        "step": f"正在写入规范包 {out_name}...",
                    })

        # Step B: Patch all NCA headers in secure partition + rebuild HFS0 & XCI hashes + verify full SHA-256
        verified_ncas = []
        with open(tmp_path, "r+b") as f:
            xci_hdr = bytearray(f.read(0x200))
            roff, rsz = struct.unpack("<QQ", xci_hdr[0x130:0x140])
            f.seek(roff)
            rhdr = bytearray(f.read(rsz))
            rn, rst_sz, _ = struct.unpack("<III", rhdr[4:16])
            rdata_base = 16 + rn * 64 + rst_sz
            rst = rhdr[16 + rn * 64 : rdata_base]

            sec_idx = None
            sec_abs = sec_hsz = 0
            for i in range(rn):
                off, sz, no, hsz, _, _, _ = struct.unpack("<QQIIII32s", rhdr[16 + i * 64 : 16 + (i + 1) * 64])
                nm = rst[no : rst.find(b"\x00", no)].decode("utf-8", "ignore")
                if nm == "secure":
                    sec_idx = i
                    sec_abs = roff + rdata_base + off
                    sec_hsz = hsz
                    break
            if sec_idx is None:
                raise RuntimeError("XCI 缺少 secure 分区")

            f.seek(sec_abs)
            shdr = bytearray(f.read(sec_hsz))
            sn, sst_sz, _ = struct.unpack("<III", shdr[4:16])
            sdata_base = 16 + sn * 64 + sst_sz
            sst = shdr[16 + sn * 64 : sdata_base]

            tgt_dist = plan["orig_dist"]
            tgt_kg = plan["orig_kg"]
            for j in range(sn):
                e_off = 16 + j * 64
                soff, ssz, sno, shsz, _, _, _ = struct.unpack("<QQIIII32s", shdr[e_off : e_off + 64])
                snm = sst[sno : sst.find(b"\x00", sno)].decode("utf-8", "ignore")
                if not snm.endswith(".nca"):
                    continue
                abs_nca = sec_abs + sdata_base + soff
                f.seek(abs_nca)
                raw_h = f.read(0xC00)
                dec_h = aes_xts_nintendo_crypt(raw_h, keys["header_key"], encrypt=False)
                if dec_h[0x200:0x204] in (b"NCA2", b"NCA3") and not any(dec_h[0x230:0x240]):
                    new_dec = _reencrypt_nca_header(dec_h, keys, tgt_dist, tgt_kg)
                    if new_dec:
                        new_enc = aes_xts_nintendo_crypt(new_dec, keys["header_key"], encrypt=True)
                        f.seek(abs_nca)
                        f.write(new_enc)
                        # Update secure HFS0 entry hash (first shsz bytes)
                        new_entry_hash = hashlib.sha256(new_enc[:shsz]).digest()
                        shdr[e_off + 32 : e_off + 64] = new_entry_hash

                emit({
                    "event": "progress",
                    "file": out_name,
                    "pct": round(70.0 + (j + 1) * 25.0 / max(sn, 1), 1),
                    "step": f"正在逐比特校验原厂 SHA-256 ({j + 1}/{sn})：{snm}",
                })
                dig = _hash_stream_file_segment(f, abs_nca, ssz)
                cid = snm.split(".")[0].lower()
                verified_ncas.append({
                    "name": snm,
                    "sha256": dig,
                    "bit_exact": dig.startswith(cid),
                })

            # Write updated secure HFS0 header
            f.seek(sec_abs)
            f.write(shdr)

            # Update root HFS0 entry hash for secure
            sec_entry_off = 16 + sec_idx * 64
            rhdr[sec_entry_off + 32 : sec_entry_off + 64] = hashlib.sha256(shdr[:sec_hsz]).digest()
            f.seek(roff)
            f.write(rhdr)

            # Update XCI main header root_hfs0_header_hash at 0x140:0x160
            xci_hdr[0x140:0x160] = hashlib.sha256(rhdr).digest()
            f.seek(0)
            f.write(xci_hdr)

        os.replace(tmp_path, out_path)
        emit({"event": "progress", "file": out_name, "pct": 98.0, "step": "正在对洗白结果复检 RSA-2048 签名..."})
        recheck = inspect_rom(out_path, keys_path)
        all_bit_exact = all(x["bit_exact"] for x in verified_ncas)
        out_item = {
            "path": out_path,
            "name": out_name,
            "type": info.get("primary_kind", "Application"),
            "size": os.path.getsize(out_path),
            "restored_dist1": plan["orig_dist"] == 1 and plan["cur_dist"] == 0,
            "restored_sig_valid": recheck.get("rsa_status") == "valid",
            "all_bit_exact": all_bit_exact,
            "verified_ncas": verified_ncas,
            "inspect": recheck,
        }
        emit({"event": "done", "ok": True, "outputs": [out_item]})
        return

    # Case 2: Multi-content or NSP -> split & wash into clean SeedSwap-named NSPs
    titles = info.get("titles", [])
    if not titles:
        raise RuntimeError("未解析到 CNMT 内容，无法规范化")
    ascii_name = info.get("ascii_name") or sanitize_ascii_name(info.get("game_name", "Game"))
    outputs = []
    with open(path, "rb") as f:
        if fmt == "nsp":
            entries = read_pfs0_entries(f, 0)
        else:
            f.seek(0x130)
            roff, _ = struct.unpack("<QQ", f.read(16))
            parts = read_hfs0_entries(f, roff) or []
            sec = next((p for p in parts if p["name"] == "secure"), None)
            entries = read_hfs0_entries(f, sec["offset"]) if sec else None
        by_name = {e["name"].lower(): e for e in (entries or [])}

        for idx, t in enumerate(titles):
            tid = t["title_id"]
            ver = t["version"]
            ttype = t["type"]
            specs = []
            overrides = {}
            for nca_name in t.get("ncas", []):
                ent = by_name.get(nca_name.lower())
                if not ent:
                    continue
                specs.append((ent["name"], ent["offset"], ent["size"]))
                if plan and "header_key" in keys:
                    f.seek(ent["offset"])
                    dec_h = aes_xts_nintendo_crypt(f.read(0xC00), keys["header_key"], encrypt=False)
                    if dec_h[0x200:0x204] in (b"NCA2", b"NCA3") and not any(dec_h[0x230:0x240]):
                        new_dec = _reencrypt_nca_header(dec_h, keys, plan["orig_dist"], plan["orig_kg"])
                        if new_dec:
                            overrides[ent["name"]] = aes_xts_nintendo_crypt(new_dec, keys["header_key"], encrypt=True)
            tid_low = tid.lower()
            for en, ent in by_name.items():
                if (en.endswith(".tik") or en.endswith(".cert")) and en.startswith(tid_low):
                    specs.append((ent["name"], ent["offset"], ent["size"]))

            out_name = f"{ascii_name}[{tid}][v{ver}].nsp"
            out_path = os.path.join(out_dir, out_name)
            emit({"event": "split_start", "index": idx + 1, "total": len(titles), "name": out_name, "type": ttype})
            last_t = [0.0]
            def on_prog(w, tot):
                now = time.monotonic()
                if now - last_t[0] >= 0.25 or w >= tot:
                    last_t[0] = now
                    emit({"event": "progress", "file": out_name, "sent": w, "total": tot, "pct": round(w * 100.0 / max(tot, 1), 1)})
            build_pfs0_file(out_path, specs, f, header_overrides=overrides, progress_cb=on_prog)
            sub_check = inspect_rom(out_path, keys_path)
            outputs.append({
                "path": out_path,
                "name": out_name,
                "type": ttype,
                "size": os.path.getsize(out_path),
                "restored_dist1": bool(plan and plan["orig_dist"] == 1),
                "restored_sig_valid": sub_check.get("rsa_status") == "valid",
                "inspect": sub_check,
            })
    emit({"event": "done", "ok": True, "outputs": outputs})


# ---------------------------------------------------------------------------
# libusb MTP Transport (SeedSwap USB Add Home + Sphaira MTP probe)
# ---------------------------------------------------------------------------

class _DeviceDesc(ctypes.Structure):
    _fields_ = [
        ("bLength", ctypes.c_uint8), ("bDescriptorType", ctypes.c_uint8),
        ("bcdUSB", ctypes.c_uint16), ("bDeviceClass", ctypes.c_uint8),
        ("bDeviceSubClass", ctypes.c_uint8), ("bDeviceProtocol", ctypes.c_uint8),
        ("bMaxPacketSize0", ctypes.c_uint8), ("idVendor", ctypes.c_uint16),
        ("idProduct", ctypes.c_uint16), ("bcdDevice", ctypes.c_uint16),
        ("iManufacturer", ctypes.c_uint8), ("iProduct", ctypes.c_uint8),
        ("iSerialNumber", ctypes.c_uint8), ("bNumConfigurations", ctypes.c_uint8),
    ]


def _load_libusb():
    for cand in ("/opt/homebrew/lib/libusb-1.0.dylib", "/usr/local/lib/libusb-1.0.dylib"):
        if os.path.exists(cand):
            lib = ctypes.CDLL(cand)
            break
    else:
        raise RuntimeError("未找到 libusb-1.0.dylib（请确认已安装 Homebrew libusb）")
    lib.libusb_init.argtypes = [ctypes.POINTER(ctypes.c_void_p)]
    lib.libusb_exit.argtypes = [ctypes.c_void_p]
    lib.libusb_get_device_list.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))]
    lib.libusb_free_device_list.argtypes = [ctypes.POINTER(ctypes.c_void_p), ctypes.c_int]
    lib.libusb_get_device_descriptor.argtypes = [ctypes.c_void_p, ctypes.POINTER(_DeviceDesc)]
    lib.libusb_open.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
    lib.libusb_close.argtypes = [ctypes.c_void_p]
    lib.libusb_claim_interface.argtypes = [ctypes.c_void_p, ctypes.c_int]
    lib.libusb_release_interface.argtypes = [ctypes.c_void_p, ctypes.c_int]
    lib.libusb_bulk_transfer.argtypes = [
        ctypes.c_void_p, ctypes.c_uint8, ctypes.c_void_p, ctypes.c_int,
        ctypes.POINTER(ctypes.c_int), ctypes.c_uint,
    ]
    return lib


def _mtp_str(s):
    return bytes([len(s) + 1]) + (s + "\x00").encode("utf-16le")


def _read_mtp_str(b, off):
    n = b[off]
    if n == 0:
        return "", off + 1
    return b[off + 1 : off + 1 + n * 2].decode("utf-16le", "ignore").rstrip("\x00"), off + 1 + n * 2


class MtpSession:
    def __init__(self):
        self.lib = _load_libusb()
        self.ctx = ctypes.c_void_p()
        if self.lib.libusb_init(ctypes.byref(self.ctx)) != 0:
            raise RuntimeError("libusb_init 失败")
        self.h = ctypes.c_void_p()
        self.claimed = False
        self.tx = 0

    def open(self):
        devs = ctypes.POINTER(ctypes.c_void_p)()
        n = self.lib.libusb_get_device_list(self.ctx, ctypes.byref(devs))
        target = None
        for i in range(n):
            dd = _DeviceDesc()
            self.lib.libusb_get_device_descriptor(devs[i], ctypes.byref(dd))
            if dd.idVendor == VID_NINTENDO and dd.idProduct == PID_MTP:
                target = devs[i]
                break
        if target is None:
            self.lib.libusb_free_device_list(devs, 1)
            raise RuntimeError("未检测到 Switch 2 MTP 设备 (057e:201d)，请先在 Switch 2 打开 SeedSwap USB 或 Sphaira MTP")
        rc = self.lib.libusb_open(target, ctypes.byref(self.h))
        self.lib.libusb_free_device_list(devs, 1)
        if rc != 0:
            raise RuntimeError(f"libusb_open 失败: rc={rc}")
        rc = self.lib.libusb_claim_interface(self.h, 0)
        if rc != 0:
            raise RuntimeError(f"无法独占 USB 接口 (rc={rc})，请先关闭其他占用 MTP 的软件或推出 Finder 挂载卷")
        self.claimed = True
        cc, _, _ = self.cmd(0x1002, (1,))
        if cc not in (0x2001, 0x201E):
            raise RuntimeError(f"OpenSession 失败: 0x{cc:04x}")

    def close(self):
        try:
            if self.claimed:
                try:
                    self.cmd(0x1003, (), timeout_ms=3000)
                except Exception:
                    pass
                self.lib.libusb_release_interface(self.h, 0)
            if self.h:
                self.lib.libusb_close(self.h)
        finally:
            if self.ctx:
                self.lib.libusb_exit(self.ctx)

    def send_all(self, buf, length, timeout_ms=60000):
        sent = ctypes.c_int(0)
        rc = self.lib.libusb_bulk_transfer(self.h, EP_OUT, buf, length, ctypes.byref(sent), timeout_ms)
        if rc != 0 or sent.value != length:
            raise RuntimeError(f"USB 写入失败: rc={rc}, sent={sent.value}/{length}")

    def recv_container(self, timeout_ms=60000):
        buf = ctypes.create_string_buffer(65536)
        got = ctypes.c_int(0)
        rc = self.lib.libusb_bulk_transfer(self.h, EP_IN, buf, 65536, ctypes.byref(got), timeout_ms)
        if rc != 0:
            raise RuntimeError(f"USB 读取失败: rc={rc}")
        raw = buf.raw[: got.value]
        if len(raw) < 12:
            raise RuntimeError(f"短数据包: {len(raw)} 字节")
        clen, ctype, ccode, ctid = struct.unpack("<IHHI", raw[:12])
        while len(raw) < clen and clen != 0xFFFFFFFF:
            rc = self.lib.libusb_bulk_transfer(self.h, EP_IN, buf, 65536, ctypes.byref(got), timeout_ms)
            if rc != 0:
                raise RuntimeError(f"USB 续读失败: rc={rc}")
            raw += buf.raw[: got.value]
        return ctype, ccode, ctid, raw[12:]

    def cmd(self, op, params=(), timeout_ms=30000):
        txid = self.tx
        self.tx += 1
        pkt = struct.pack("<IHHI" + "I" * len(params), 12 + 4 * len(params), 1, op, txid, *params)
        self.send_all(pkt, len(pkt), timeout_ms)
        ctype, ccode, _, payload = self.recv_container(timeout_ms)
        data = None
        if ctype == 2:
            data = payload
            ctype, ccode, _, payload = self.recv_container(timeout_ms)
        if ctype != 3:
            raise RuntimeError(f"MTP 异常响应 type={ctype} code=0x{ccode:04x}")
        return ccode, data, payload

    def get_storages(self):
        cc, d, _ = self.cmd(0x1004)
        if cc != 0x2001 or not d:
            return []
        cnt = struct.unpack("<I", d[:4])[0]
        sids = list(struct.unpack(f"<{cnt}I", d[4 : 4 + cnt * 4]))
        out = []
        for sid in sids:
            cc2, si, _ = self.cmd(0x1005, (sid,))
            if cc2 == 0x2001 and si and len(si) >= 26:
                _, _, _, cap, free, _ = struct.unpack("<HHHQQI", si[:26])
                sdesc, _ = _read_mtp_str(si, 26)
                out.append({"id": sid, "hex": f"0x{sid:08X}", "name": sdesc, "cap": cap, "free": free})
        return out

    def send_file(self, storage_id, local_path, remote_name, parent=0xFFFFFFFF):
        fsize = os.path.getsize(local_path)
        txid = self.tx
        self.tx += 1
        cmd = struct.pack(
            "<IHHI5I", 32, 1, 0x9808, txid, storage_id, parent, 0x3000,
            (fsize >> 32) & 0xFFFFFFFF, fsize & 0xFFFFFFFF,
        )
        self.send_all(cmd, len(cmd))
        props = struct.pack("<IIHH", 1, 0, 0xDC07, 0xFFFF) + _mtp_str(remote_name)
        dp = struct.pack("<IHHI", 12 + len(props), 2, 0x9808, txid) + props
        self.send_all(dp, len(dp))
        ctype, ccode, _, _ = self.recv_container(30000)
        if ctype != 3 or ccode != 0x2001:
            raise RuntimeError(f"SendObjectPropList 被拒绝 ({remote_name}): 0x{ccode:04x}")

        txid = self.tx
        self.tx += 1
        self.send_all(struct.pack("<IHHI", 12, 1, 0x100D, txid), 12)
        total_wire = 12 + fsize
        clen = total_wire if total_wire < 0xFFFFFFFF else 0xFFFFFFFF
        obj_hdr = struct.pack("<IHHI", clen, 2, 0x100D, txid)

        sent_b = 0
        t0 = time.monotonic()
        last_t = t0
        buf = bytearray(CHUNK_SIZE)
        mv = memoryview(buf)
        with open(local_path, "rb") as fp:
            first = fp.readinto(mv[12:])
            mv[:12] = obj_hdr
            self.send_all((ctypes.c_char * (12 + first)).from_buffer(buf), 12 + first, 180000)
            sent_b += first
            while sent_b < fsize:
                nr = fp.readinto(mv)
                if not nr:
                    break
                self.send_all((ctypes.c_char * nr).from_buffer(buf), nr, 180000)
                sent_b += nr
                now = time.monotonic()
                if now - last_t >= 0.4 or sent_b == fsize:
                    el = max(now - t0, 1e-6)
                    spd = sent_b / (1024 * 1024) / el
                    emit({
                        "event": "progress",
                        "file": remote_name,
                        "sent": sent_b,
                        "total": fsize,
                        "pct": round(sent_b * 100.0 / max(fsize, 1), 1),
                        "speed_mibs": round(spd, 1),
                        "elapsed": round(el, 1),
                    })
                    last_t = now
        if total_wire % 1024 == 0:
            self.send_all((ctypes.c_char * 0)(), 0, 30000)
        emit({"event": "waiting_ok", "file": remote_name})
        ctype, ccode, _, _ = self.recv_container(300000)
        el = max(time.monotonic() - t0, 1e-6)
        if ctype != 3 or ccode != 0x2001:
            raise RuntimeError(f"SendObject 确认失败 ({remote_name}): 0x{ccode:04x}")
        emit({
            "event": "file_done",
            "file": remote_name,
            "size": fsize,
            "elapsed": round(el, 1),
            "avg_mibs": round(fsize / (1024 * 1024) / el, 1),
        })

    def list_children(self, storage_id, parent=0xFFFFFFFF):
        cc, d, _ = self.cmd(0x1007, (storage_id, 0, parent))
        if cc != 0x2001 or not d or len(d) < 4:
            return []
        cnt = struct.unpack("<I", d[:4])[0]
        handles = struct.unpack(f"<{cnt}I", d[4 : 4 + cnt * 4])
        out = []
        for h in handles:
            cc2, oi, _ = self.cmd(0x1008, (h,))
            if cc2 == 0x2001 and oi and len(oi) >= 53:
                fmt = struct.unpack("<H", oi[4:6])[0]
                name, _ = _read_mtp_str(oi, 52)
                out.append({"handle": h, "format": fmt, "name": name})
        return out

    def create_folder(self, storage_id, parent, name):
        # Standard MTP SendObjectInfo (0x100C) for Association (0x3001)
        txid = self.tx
        self.tx += 1
        cmd = struct.pack("<IHHI2I", 20, 1, 0x100C, txid, storage_id, parent)
        self.send_all(cmd, len(cmd))
        oi = bytearray(52)
        struct.pack_into("<I", oi, 0, storage_id)
        struct.pack_into("<H", oi, 4, 0x3001)  # Association / Folder
        struct.pack_into("<I", oi, 38, parent)
        struct.pack_into("<H", oi, 42, 1)  # GenericFolder
        oi += _mtp_str(name) + b"\x00\x00\x00"  # dateCreated, dateModified, keywords (empty strings)
        dp = struct.pack("<IHHI", 12 + len(oi), 2, 0x100C, txid) + bytes(oi)
        self.send_all(dp, len(dp))
        ctype, ccode, _, payload = self.recv_container(30000)
        if ctype != 3 or ccode != 0x2001 or len(payload) < 12:
            raise RuntimeError(f"MTP 创建目录 {name} 失败: 0x{ccode:04x}")
        return struct.unpack("<3I", payload[:12])[2]

    def ensure_folder_path(self, storage_id, parts):
        parent = 0xFFFFFFFF
        for part in parts:
            children = self.list_children(storage_id, parent)
            hit = next((c for c in children if c["format"] == 0x3001 and c["name"].lower() == part.lower()), None)
            if hit:
                parent = hit["handle"]
            else:
                parent = self.create_folder(storage_id, parent, part)
        return parent


def push_to_seedswap(paths, storage_mode="nand", force=False, keys_path=None, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    # 1. Inspect & auto-sort Base -> Update -> DLC
    inspected = [inspect_rom(p, keys_path) for p in paths]
    if not force:
        bad = [x for x in inspected if x.get("status") == "error"]
        if bad:
            msgs = "; ".join(f"{b['filename']}: {b['verdict']}" for b in bad)
            raise RuntimeError(f"体检拦截了 {len(bad)} 个高风险包（如需强推请勾选强制模式）：{msgs}")

    inspected.sort(key=lambda x: (x.get("push_rank", 0), x.get("primary_version", 0)))
    total_bytes = sum(x["size"] for x in inspected)

    # Mode A: Wireless FTP -> /switch/seedswap/nsp/
    if storage_mode == "ftp_nsp":
        f = connect_ftp(ip, port, timeout=15)
        dcache = set()
        try:
            ftp_ensure_dir(f, "/switch/seedswap/nsp", dcache)
            emit({
                "event": "start",
                "target": f"无线 FTP ({ip}:{port}) → /switch/seedswap/nsp/",
                "free_bytes": 0,
                "total_files": len(inspected),
                "total_bytes": total_bytes,
                "queue": [{"local": x["path"], "remote": x["recommended_name"], "size": x["size"]} for x in inspected],
            })
            for idx, item in enumerate(inspected):
                remote = item["recommended_name"]
                if not remote.isascii():
                    raise RuntimeError(f"规范文件名包含非 ASCII 字符：{remote}")
                rpath = f"/switch/seedswap/nsp/{remote}"
                fsize = item["size"]
                emit({"event": "file_start", "index": idx + 1, "total": len(inspected), "file": remote, "size": fsize})
                sent_b = [0]
                t0 = time.monotonic()
                last_t = [t0]

                def on_chunk(chunk):
                    sent_b[0] += len(chunk)
                    now = time.monotonic()
                    if now - last_t[0] >= 0.4 or sent_b[0] >= fsize:
                        el = max(now - t0, 1e-6)
                        spd = sent_b[0] / (1024 * 1024) / el
                        emit({
                            "event": "progress",
                            "file": remote,
                            "sent": sent_b[0],
                            "total": fsize,
                            "pct": round(sent_b[0] * 100.0 / max(fsize, 1), 1),
                            "speed_mibs": round(spd, 1),
                            "elapsed": round(el, 1),
                        })
                        last_t[0] = now

                with open(item["path"], "rb") as fp:
                    f.storbinary(f"STOR {rpath}", fp, blocksize=262144, callback=on_chunk)
                emit({"event": "waiting_ok", "file": remote})
                rsz = f.size(rpath)
                if rsz != fsize:
                    raise RuntimeError(f"FTP 写入大小不一致 ({remote})：本地 {fsize} B，远端 {rsz} B（若使用 FAT32 卡且文件 ≥4 GiB，请改用 SeedSwap USB 直推机身）")
                el = max(time.monotonic() - t0, 1e-6)
                emit({
                    "event": "file_done",
                    "file": remote,
                    "size": fsize,
                    "elapsed": round(el, 1),
                    "avg_mibs": round(fsize / (1024 * 1024) / el, 1),
                })
            emit({"event": "done", "ok": True, "count": len(inspected)})
        finally:
            try:
                f.quit()
            except Exception:
                pass
        return

    # Mode B: USB MTP -> SD /switch/seedswap/nsp/ (for Sphaira MTP / OunceMTP)
    if storage_mode == "mtp_nsp":
        sess = MtpSession()
        try:
            sess.open()
            storages = sess.get_storages()
            sd_target = next(
                (s for s in storages if "add home" not in s["name"].lower() and ("sd" in s["name"].lower() or "card" in s["name"].lower())),
                None,
            ) or next((s for s in storages if "add home" not in s["name"].lower()), None)
            if not sd_target:
                names = ", ".join(f"{s['name']}({s['hex']})" for s in storages)
                raise RuntimeError(f"当前 USB 设备不是 SD 卡 MTP 模式（已发现：{names or '无'}）。请在 Switch 2 打开 Sphaira MTP / OunceMTP，或改选「SeedSwap USB」直推！")
            if sd_target["free"] > 0 and sd_target["free"] < total_bytes:
                raise RuntimeError(
                    f"TF 卡剩余空间不足：需要 {total_bytes / (1024**3):.2f} GiB，仅剩 {sd_target['free'] / (1024**3):.2f} GiB"
                )
            nsp_handle = sess.ensure_folder_path(sd_target["id"], ["switch", "seedswap", "nsp"])
            emit({
                "event": "start",
                "target": f"USB MTP ({sd_target['name']}) → /switch/seedswap/nsp/",
                "free_bytes": sd_target["free"],
                "total_files": len(inspected),
                "total_bytes": total_bytes,
                "queue": [{"local": x["path"], "remote": x["recommended_name"], "size": x["size"]} for x in inspected],
            })
            for idx, item in enumerate(inspected):
                remote = item["recommended_name"]
                if not remote.isascii():
                    raise RuntimeError(f"规范文件名包含非 ASCII 字符：{remote}")
                emit({"event": "file_start", "index": idx + 1, "total": len(inspected), "file": remote, "size": item["size"]})
                sess.send_file(sd_target["id"], item["path"], remote, parent=nsp_handle)
            emit({"event": "done", "ok": True, "count": len(inspected)})
        finally:
            sess.close()
        return

    # Mode C: SeedSwap USB Direct Add Home (Internal / SD)
    storage_id = STORAGE_INTERNAL if storage_mode == "nand" else STORAGE_SD_HOME
    sess = MtpSession()
    try:
        sess.open()
        storages = sess.get_storages()
        target = next((s for s in storages if s["id"] == storage_id), None)
        if not target:
            names = ", ".join(f"{s['name']}({s['hex']})" for s in storages)
            raise RuntimeError(f"当前 USB 设备不是 SeedSwap Add Home 模式（已发现存储：{names or '无'}），请先在 Switch 2 打开 SeedSwap → USB → 按 A")
        if "add home" not in target["name"].lower():
            raise RuntimeError(f"当前连接的是 {target['name']}，请在 Switch 2 切换到 SeedSwap → USB → 按 A（或把底部目标改成「USB MTP → SD 待装目录」）")
        if target["free"] < total_bytes:
            raise RuntimeError(
                f"目标空间不足：需要 {total_bytes / (1024**3):.2f} GiB，仅剩 {target['free'] / (1024**3):.2f} GiB"
            )
        emit({
            "event": "start",
            "target": target["name"],
            "free_bytes": target["free"],
            "total_files": len(inspected),
            "total_bytes": total_bytes,
            "queue": [{"local": x["path"], "remote": x["recommended_name"], "size": x["size"]} for x in inspected],
        })
        for idx, item in enumerate(inspected):
            remote = item["recommended_name"]
            if not remote.isascii():
                raise RuntimeError(f"规范文件名包含非 ASCII 字符：{remote}")
            emit({"event": "file_start", "index": idx + 1, "total": len(inspected), "file": remote, "size": item["size"]})
            sess.send_file(storage_id, item["path"], remote)
        emit({"event": "done", "ok": True, "count": len(inspected)})
    finally:
        sess.close()


# ---------------------------------------------------------------------------
# Device Status, Sphaira FTP Management & Zero-AppleDouble Mod Upload
# ---------------------------------------------------------------------------

def probe_usb_devices():
    out = []
    try:
        lib = _load_libusb()
        ctx = ctypes.c_void_p()
        if lib.libusb_init(ctypes.byref(ctx)) == 0:
            devs = ctypes.POINTER(ctypes.c_void_p)()
            n = lib.libusb_get_device_list(ctx, ctypes.byref(devs))
            for i in range(n):
                dd = _DeviceDesc()
                lib.libusb_get_device_descriptor(devs[i], ctypes.byref(dd))
                if dd.idVendor == VID_NINTENDO:
                    mode = "MTP (SeedSwap / Sphaira)" if dd.idProduct == PID_MTP else f"Nintendo USB (0x{dd.idProduct:04x})"
                    out.append({"vid": f"{dd.idVendor:04x}", "pid": f"{dd.idProduct:04x}", "mode": mode})
            lib.libusb_free_device_list(devs, 1)
            lib.libusb_exit(ctx)
    except Exception:
        pass
    return out


def connect_ftp(ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT, timeout=4):
    f = ftplib.FTP()
    f.connect(ip, port, timeout=timeout)
    f.login()
    f.set_pasv(True)
    f.voidcmd("TYPE I")
    return f


def device_status(ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT, keys_path=None):
    kp = find_keys_path(keys_path)
    usb = probe_usb_devices()
    ftp_ok = False
    ftp_welcome = ""
    try:
        f = connect_ftp(ip, port, timeout=2)
        ftp_ok = True
        ftp_welcome = f.getwelcome()
        f.quit()
    except Exception:
        pass
    return {
        "keys_found": bool(kp),
        "keys_path": kp or "",
        "usb_devices": usb,
        "usb_mtp_ready": any(d["pid"] == "201d" for d in usb),
        "ftp_ip": ip,
        "ftp_port": port,
        "ftp_ready": ftp_ok,
        "ftp_welcome": ftp_welcome,
    }


def parse_home_ini(text):
    d = {"keys": [], "dlc_count": 0, "codeinfos": []}
    for line in text.splitlines():
        line = line.strip()
        if "=" not in line:
            continue
        k, v = line.split("=", 1)
        if k == "key":
            d["keys"].append(v)
            if len(v) >= 26 and v[24:26].lower() == "82":
                d["dlc_count"] += 1
        elif k == "codeinfo":
            d["codeinfos"].append(v)
        elif k != "content":
            d[k] = v
    return d


def ftp_list_entries(f, path):
    lines = []
    try:
        f.retrlines(f"LIST {path}", lines.append)
    except Exception:
        return []
    out = []
    for l in lines:
        parts = l.split(None, 8)
        if len(parts) < 9:
            continue
        perms, _, _, _, sz, _, _, _, name = parts
        if name in (".", ".."):
            continue
        out.append({"name": name, "is_dir": perms.startswith("d"), "size": int(sz) if sz.isdigit() else 0})
    return out


def fetch_switch_overview(ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    f = connect_ftp(ip, port, timeout=6)
    try:
        homes = []
        for ent in ftp_list_entries(f, "/switch/seedswap/home"):
            if not ent["is_dir"] and ent["name"].endswith(".ini"):
                buf = bytearray()
                f.retrbinary(f"RETR /switch/seedswap/home/{ent['name']}", buf.extend)
                parsed = parse_home_ini(buf.decode("utf-8", "replace"))
                parsed["ini_file"] = ent["name"]
                homes.append(parsed)
        nsp_leftovers = [e for e in ftp_list_entries(f, "/switch/seedswap/nsp") if not e["is_dir"]]
        mods = [e["name"] for e in ftp_list_entries(f, "/kaihen/contents") if e["is_dir"]]
        sig_status = ""
        try:
            buf = bytearray()
            f.retrbinary("RETR /kaihen/seedswap-sig-status.txt", buf.extend)
            sig_status = buf.decode("utf-8", "replace").strip()
        except Exception:
            pass
        return {
            "homes": sorted(homes, key=lambda x: x.get("name", "").lower()),
            "nsp_leftovers": nsp_leftovers,
            "mod_tids": sorted(mods),
            "sig_status": sig_status,
        }
    finally:
        f.quit()


def clean_nsp_files(filenames, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    f = connect_ftp(ip, port, timeout=6)
    deleted = []
    try:
        for nm in filenames:
            if "/" in nm or "\\" in nm or nm in (".", ".."):
                continue
            f.delete(f"/switch/seedswap/nsp/{nm}")
            deleted.append(nm)
        rem = [e for e in ftp_list_entries(f, "/switch/seedswap/nsp") if not e["is_dir"]]
        return {"deleted": deleted, "remaining": rem}
    finally:
        f.quit()


# ---------------------------------------------------------------------------
# FTP File Manager (fs-*)
# ---------------------------------------------------------------------------

def _norm_remote_path(path):
    if not path:
        return "/"
    p = posixpath.normpath("/" + str(path).lstrip("/"))
    if not p.startswith("/"):
        p = "/" + p
    return p


def fs_list(path="/", ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    target = _norm_remote_path(path)
    f = connect_ftp(ip, port, timeout=6)
    try:
        try:
            f.cwd(target)
        except Exception as e:
            raise RuntimeError(f"无法打开目录 {target}：{e}")
        raw = ftp_list_entries(f, target)
        entries = []
        for e in raw:
            nm = e["name"]
            full = f"/{nm}" if target == "/" else f"{target}/{nm}"
            entries.append({
                "name": nm,
                "path": full,
                "is_dir": bool(e["is_dir"]),
                "size": int(e["size"]),
            })
        entries.sort(key=lambda x: (0 if x["is_dir"] else 1, x["name"].lower()))
        return {"path": target, "entries": entries}
    finally:
        f.quit()


def fs_mkdir(path, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    target = _norm_remote_path(path)
    if target == "/":
        raise RuntimeError("不能创建根目录")
    f = connect_ftp(ip, port, timeout=6)
    try:
        f.mkd(target)
        return {"path": target}
    finally:
        f.quit()


def fs_rename(old_path, new_path, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    src = _norm_remote_path(old_path)
    dst = _norm_remote_path(new_path)
    if src == "/" or dst == "/":
        raise RuntimeError("不能重命名根目录")
    if src == dst:
        return {"old_path": src, "new_path": dst}
    f = connect_ftp(ip, port, timeout=6)
    try:
        f.rename(src, dst)
        return {"old_path": src, "new_path": dst}
    finally:
        f.quit()


def _ftp_delete_recursive(f, target, is_dir):
    if not is_dir:
        f.delete(target)
        return 1
    count = 0
    for ent in ftp_list_entries(f, target):
        child = f"{target}/{ent['name']}" if target != "/" else f"/{ent['name']}"
        count += _ftp_delete_recursive(f, child, ent["is_dir"])
    f.rmd(target)
    return count + 1


def fs_delete(path, is_dir=False, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    target = _norm_remote_path(path)
    if target == "/":
        raise RuntimeError("禁止删除 SD 卡根目录")
    f = connect_ftp(ip, port, timeout=15)
    try:
        deleted = _ftp_delete_recursive(f, target, bool(is_dir))
        return {"path": target, "deleted": deleted}
    finally:
        f.quit()


def fs_read_text(path, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT, max_bytes=524288):
    target = _norm_remote_path(path)
    f = connect_ftp(ip, port, timeout=8)
    try:
        try:
            sz = f.size(target)
            if sz is not None and sz > max_bytes:
                raise RuntimeError(f"文件过大（{sz} 字节），仅支持在线编辑 512 KiB 以内的文本文件")
        except ftplib.all_errors:
            pass
        buf = bytearray()

        def _collect(chunk):
            if len(buf) + len(chunk) > max_bytes:
                raise RuntimeError("文件超过 512 KiB，无法在线编辑")
            buf.extend(chunk)

        f.retrbinary(f"RETR {target}", _collect, blocksize=65536)
        return {"path": target, "size": len(buf), "text": buf.decode("utf-8", "replace")}
    finally:
        f.quit()


def fs_write_text(path, local_file, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    target = _norm_remote_path(path)
    if target == "/":
        raise RuntimeError("无效的文件路径")
    with open(local_file, "rb") as rf:
        data = rf.read()
    f = connect_ftp(ip, port, timeout=10)
    try:
        f.storbinary(f"STOR {target}", io.BytesIO(data), blocksize=65536)
        return {"path": target, "size": len(data)}
    finally:
        f.quit()


def fs_upload(remote_dir, local_paths, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    remote_dir = _norm_remote_path(remote_dir)
    items = []  # (local_path, remote_path, size)
    empty_dirs = []
    skipped = 0
    fat32_max = 4_294_967_295

    for raw in local_paths:
        lp = os.path.abspath(raw)
        base = os.path.basename(lp)
        if not base or base in SKIP_NAMES or base.startswith("._"):
            skipped += 1
            continue
        if os.path.isdir(lp):
            dst_root = f"/{base}" if remote_dir == "/" else f"{remote_dir}/{base}"
            empty_dirs.append(dst_root)
            for root, dirs, fns in os.walk(lp):
                dirs[:] = [d for d in dirs if d not in SKIP_NAMES and not d.startswith("._")]
                rel_dir = os.path.relpath(root, lp).replace(os.sep, "/")
                cur_remote = dst_root if rel_dir == "." else f"{dst_root}/{rel_dir}"
                empty_dirs.append(cur_remote)
                for fn in sorted(fns):
                    if fn in SKIP_NAMES or fn.startswith("._"):
                        skipped += 1
                        continue
                    fp = os.path.join(root, fn)
                    sz = os.path.getsize(fp)
                    if sz > fat32_max:
                        raise RuntimeError(f"{fn} 超过 4 GiB，FAT32 卡无法写入")
                    items.append((fp, f"{cur_remote}/{fn}", sz))
        elif os.path.isfile(lp):
            sz = os.path.getsize(lp)
            if sz > fat32_max:
                raise RuntimeError(f"{base} 超过 4 GiB，FAT32 卡无法写入")
            dst = f"/{base}" if remote_dir == "/" else f"{remote_dir}/{base}"
            items.append((lp, dst, sz))

    if not items and not empty_dirs:
        raise RuntimeError("没有可上传的有效文件或文件夹")

    total_bytes = sum(sz for _, _, sz in items)
    emit({"event": "start", "total_files": len(items), "total_bytes": total_bytes, "skipped": skipped})

    f = connect_ftp(ip, port, timeout=20)
    dir_cache = set()
    sent_bytes = 0
    t0 = time.monotonic()
    last_emit = 0.0
    try:
        ftp_ensure_dir(f, remote_dir, dir_cache)
        for d in empty_dirs:
            ftp_ensure_dir(f, d, dir_cache)

        for idx, (lp, rp, sz) in enumerate(items, 1):
            parent = posixpath.dirname(rp)
            ftp_ensure_dir(f, parent, dir_cache)
            fname = posixpath.basename(rp)

            def _cb(buf, _fname=fname, _idx=idx):
                nonlocal sent_bytes, last_emit
                sent_bytes += len(buf)
                now = time.monotonic()
                if now - last_emit >= 0.12 or sent_bytes >= total_bytes:
                    last_emit = now
                    el = max(now - t0, 1e-3)
                    pct = (sent_bytes * 100.0 / total_bytes) if total_bytes > 0 else 100.0
                    emit({
                        "event": "progress",
                        "file": _fname,
                        "index": _idx,
                        "total_files": len(items),
                        "pct": round(min(pct, 100.0), 1),
                        "speed_mibs": round((sent_bytes / 1048576.0) / el, 2),
                    })

            with open(lp, "rb") as rf:
                f.storbinary(f"STOR {rp}", rf, blocksize=131072, callback=_cb)

        emit({"event": "done", "ok": True, "uploaded": len(items), "total_bytes": total_bytes})
    finally:
        f.quit()


def _ftp_walk_files(f, remote_root):
    files = []
    dirs = [remote_root]
    for ent in ftp_list_entries(f, remote_root):
        child = f"{remote_root}/{ent['name']}" if remote_root != "/" else f"/{ent['name']}"
        if ent["is_dir"]:
            sub_files, sub_dirs = _ftp_walk_files(f, child)
            files.extend(sub_files)
            dirs.extend(sub_dirs)
        else:
            files.append((child, int(ent["size"])))
    return files, dirs


def fs_download(remote_path, is_dir, local_dest, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    target = _norm_remote_path(remote_path)
    base = posixpath.basename(target.rstrip("/")) or "sd_root"
    local_dest = os.path.abspath(local_dest)

    f = connect_ftp(ip, port, timeout=20)
    try:
        if is_dir:
            out_root = os.path.join(local_dest, base) if os.path.isdir(local_dest) else local_dest
            files, dirs = _ftp_walk_files(f, target)
            os.makedirs(out_root, exist_ok=True)
            for d in dirs:
                rel = posixpath.relpath(d, target)
                if rel != ".":
                    os.makedirs(os.path.join(out_root, rel), exist_ok=True)
            plan = []
            for rp, sz in files:
                rel = posixpath.relpath(rp, target)
                plan.append((rp, os.path.join(out_root, rel), sz))
            final_local = out_root
        else:
            if os.path.isdir(local_dest):
                out_file = os.path.join(local_dest, base)
            else:
                os.makedirs(os.path.dirname(local_dest), exist_ok=True)
                out_file = local_dest
            sz = 0
            try:
                s = f.size(target)
                if s is not None:
                    sz = int(s)
            except Exception:
                pass
            plan = [(target, out_file, sz)]
            final_local = out_file

        total_bytes = sum(sz for _, _, sz in plan)
        emit({"event": "start", "total_files": len(plan), "total_bytes": total_bytes})

        got_bytes = 0
        t0 = time.monotonic()
        last_emit = 0.0

        for idx, (rp, lp, _) in enumerate(plan, 1):
            os.makedirs(os.path.dirname(lp), exist_ok=True)
            fname = posixpath.basename(rp)
            with open(lp, "wb") as wf:
                def _cb(chunk, _wf=wf, _fname=fname, _idx=idx):
                    nonlocal got_bytes, last_emit
                    _wf.write(chunk)
                    got_bytes += len(chunk)
                    now = time.monotonic()
                    if now - last_emit >= 0.12 or (total_bytes > 0 and got_bytes >= total_bytes):
                        last_emit = now
                        el = max(now - t0, 1e-3)
                        pct = (got_bytes * 100.0 / total_bytes) if total_bytes > 0 else 50.0
                        emit({
                            "event": "progress",
                            "file": _fname,
                            "index": _idx,
                            "total_files": len(plan),
                            "pct": round(min(pct, 100.0), 1),
                            "speed_mibs": round((got_bytes / 1048576.0) / el, 2),
                        })

                f.retrbinary(f"RETR {rp}", _cb, blocksize=131072)

        emit({"event": "done", "ok": True, "downloaded": len(plan), "local_path": final_local, "total_bytes": got_bytes})
    finally:
        f.quit()


def ftp_ensure_dir(f, remote_dir, cache):
    remote_dir = "/" + remote_dir.strip("/")
    if remote_dir in cache or remote_dir == "/":
        return
    parts = remote_dir.strip("/").split("/")
    cur = ""
    for p in parts:
        cur += "/" + p
        if cur in cache:
            continue
        try:
            f.mkd(cur)
        except Exception:
            pass
        cache.add(cur)


def upload_mod_folder(tid, local_dir, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    tid = tid.strip().lower()
    if not re.fullmatch(r"[0-9a-f]{16}", tid):
        raise RuntimeError(f"Title ID 必须是 16 位十六进制（收到：{tid}）")
    local_dir = os.path.abspath(local_dir)
    if not os.path.isdir(local_dir):
        raise RuntimeError(f"本地目录不存在：{local_dir}")

    # Detect whether local_dir already contains romfs/exefs/cheats or is raw romfs contents
    top_names = {n.lower() for n in os.listdir(local_dir) if n not in SKIP_NAMES and not n.startswith("._")}
    # Unwrap single nested folder if it matches tid or has romfs/exefs inside
    if len(top_names) == 1:
        only = next(n for n in os.listdir(local_dir) if n not in SKIP_NAMES and not n.startswith("._"))
        only_p = os.path.join(local_dir, only)
        if os.path.isdir(only_p) and only.lower() in (tid, "contents"):
            local_dir = only_p
            top_names = {n.lower() for n in os.listdir(local_dir) if n not in SKIP_NAMES and not n.startswith("._")}

    has_std_sub = bool(top_names & {"romfs", "exefs", "cheats"})
    remote_root = f"/kaihen/contents/{tid}" if has_std_sub else f"/kaihen/contents/{tid}/romfs"

    files = []
    skipped = 0
    for root, dirs, fns in os.walk(local_dir):
        dirs[:] = [d for d in dirs if d not in SKIP_NAMES and not d.startswith("._")]
        for fn in fns:
            if fn in SKIP_NAMES or fn.startswith("._"):
                skipped += 1
                continue
            lp = os.path.join(root, fn)
            rel = os.path.relpath(lp, local_dir).replace(os.sep, "/")
            if not rel.isascii():
                raise RuntimeError(f"Mod 内包含非 ASCII 路径，Switch 2 无法识别：{rel}")
            files.append((lp, f"{remote_root}/{rel}", os.path.getsize(lp)))

    if not files:
        raise RuntimeError("目录内没有可上传的有效文件")

    total_bytes = sum(sz for _, _, sz in files)
    emit({"event": "start", "remote_root": remote_root, "total_files": len(files), "total_bytes": total_bytes, "skipped_junk": skipped})

    f = connect_ftp(ip, port, timeout=15)
    dir_cache = set()
    sent_bytes = 0
    try:
        for idx, (lp, rp, sz) in enumerate(files):
            ftp_ensure_dir(f, os.path.dirname(rp), dir_cache)
            with open(lp, "rb") as fp:
                f.storbinary(f"STOR {rp}", fp)
            rsz = f.size(rp)
            if rsz != sz:
                raise RuntimeError(f"校验失败 {rp}: local={sz} remote={rsz}")
            sent_bytes += sz
            emit({
                "event": "progress",
                "index": idx + 1,
                "total_files": len(files),
                "file": os.path.basename(rp),
                "sent": sent_bytes,
                "total": total_bytes,
                "pct": round(sent_bytes * 100.0 / max(total_bytes, 1), 1),
            })
        emit({"event": "done", "ok": True, "uploaded": len(files), "skipped_junk": skipped, "remote_root": remote_root})
    finally:
        f.quit()


# ---------------------------------------------------------------------------
# Homebrew Update Checker & One-Click Offline-Console Updater (replaces Orbit)
# ---------------------------------------------------------------------------

def _gh_json(url):
    req = urllib.request.Request(url, headers={"User-Agent": "NS2RomTool/1.0"})
    with urllib.request.urlopen(req, timeout=12) as r:
        return json.loads(r.read().decode("utf-8"))


def _extract_version_from_nro_bytes(data, hb_id):
    if hb_id == "sphaira":
        m = re.search(rb"sphaira v([0-9]+\.[0-9]+\.[0-9]+)", data)
        if m:
            return m.group(1).decode("ascii")
    elif hb_id == "seedswap":
        m = re.search(rb"SeedSwap v?([0-9]+\.[0-9]+\.[0-9]+)", data)
        if m:
            return m.group(1).decode("ascii")
    elif hb_id == "jksv":
        m = re.search(rb"JKSV-NS2 v?([0-9]+\.[0-9]+\.[0-9]+)", data)
        if m:
            return m.group(1).decode("ascii")
    elif hb_id == "kaicheat":
        m = re.search(rb"KaiCheat v?([0-9]+\.[0-9]+\.[0-9]+)", data)
        if m:
            return m.group(1).decode("ascii")
    elif hb_id == "kaidump":
        m = re.search(rb"KaiDump v?([0-9]+\.[0-9]+\.[0-9]+)", data)
        if m:
            return m.group(1).decode("ascii")
    return ""


def _norm_ver(v):
    return v.lstrip("vV").strip() if v else ""


# ---------------------------------------------------------------------------
# Switch 2 Brewstore Engine (HerXayah/brewstore-repo: 155+ apps, SHA-256 verified,
# pre-install preview with config protection, receipts & uninstall, cache & favorites)
# ---------------------------------------------------------------------------

def _load_json_file(path, default):
    if os.path.isfile(path):
        try:
            with open(path, "r", encoding="utf-8") as fp:
                return json.load(fp)
        except Exception:
            return default
    return default


def _save_json_file(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fp:
        json.dump(obj, fp, ensure_ascii=False, indent=2)
    os.replace(tmp, path)


def _fetch_brewstore_raw(force_refresh=False):
    os.makedirs(CACHE_DIR, exist_ok=True)
    cpath = os.path.join(CACHE_DIR, "brewstore_catalog.json")
    need_fetch = force_refresh or not os.path.isfile(cpath) or (time.time() - os.path.getmtime(cpath)) > BREWSTORE_TTL_SECONDS
    if need_fetch:
        try:
            req = urllib.request.Request(BREWSTORE_CATALOG_URL, headers={"User-Agent": "NS2RomTool/1.0"})
            with urllib.request.urlopen(req, timeout=20) as r:
                raw = r.read()
            parsed = json.loads(raw.decode("utf-8"))
            if isinstance(parsed, dict) and parsed.get("packages"):
                with open(cpath + ".tmp", "wb") as fp:
                    fp.write(raw)
                os.replace(cpath + ".tmp", cpath)
        except Exception as e:
            if not os.path.isfile(cpath):
                raise RuntimeError(f"无法获取 Brewstore 社区目录：{e}")
    return _load_json_file(cpath, {"packages": []})


def _norm_sd_target(target_raw, pkg_name):
    t = (target_raw or "").strip()
    if t.lower().startswith("sdmc:"):
        t = t[5:]
    if not t:
        return f"/switch/{pkg_name}"
    if not t.startswith("/"):
        t = "/" + t
    return t.rstrip("/") or "/"


def _store_cache_path(pkg):
    asset = os.path.basename(pkg.get("asset") or f"{pkg['name']}.bin")
    return os.path.join(STORE_CACHE_DIR, pkg["name"], asset)


def _file_sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fp:
        while True:
            b = fp.read(1024 * 1024)
            if not b:
                break
            h.update(b)
    return h.hexdigest().lower()


def _get_cache_stats():
    total = 0
    count = 0
    if os.path.isdir(STORE_CACHE_DIR):
        for r, _, fns in os.walk(STORE_CACHE_DIR):
            for fn in fns:
                fp = os.path.join(r, fn)
                try:
                    total += os.path.getsize(fp)
                    count += 1
                except Exception:
                    pass
    return total, count


def _scan_sd_homebrew(ftp):
    """Scan /switch/ (depth 0 & 1) and /kaihen/system.json over FTP."""
    found = {}  # lower_path -> {"path": orig_path, "size": size}
    for ent in ftp_list_entries(ftp, "/switch"):
        if ent["is_dir"]:
            sub_dir = f"/switch/{ent['name']}"
            for sub in ftp_list_entries(ftp, sub_dir):
                if not sub["is_dir"]:
                    p = f"{sub_dir}/{sub['name']}"
                    found[p.lower()] = {"path": p, "size": sub["size"], "name": sub["name"], "dir": sub_dir}
        else:
            p = f"/switch/{ent['name']}"
            found[p.lower()] = {"path": p, "size": ent["size"], "name": ent["name"], "dir": "/switch"}
    # Check /kaihen/lib and /kaihen/plugins as well for library & plugin packages
    for kdir in ("/kaihen/lib", "/kaihen/plugins"):
        for ent in ftp_list_entries(ftp, kdir):
            if not ent["is_dir"]:
                p = f"{kdir}/{ent['name']}"
                found[p.lower()] = {"path": p, "size": ent["size"], "name": ent["name"], "dir": kdir}
    # Read /kaihen/system.json version and /kaihen/plugin-status.txt if present
    kaihen_ver = ""
    plugin_status_raw = ""
    try:
        buf = bytearray()
        ftp.retrbinary("RETR /kaihen/system.json", buf.extend)
        kaihen_ver = str(json.loads(buf.decode("utf-8", "replace")).get("version") or "").strip()
    except Exception:
        pass
    try:
        buf = bytearray()
        ftp.retrbinary("RETR /kaihen/plugin-status.txt", buf.extend)
        plugin_status_raw = buf.decode("utf-8", "replace").strip()
    except Exception:
        pass
    return found, kaihen_ver, plugin_status_raw


def _match_pkg_on_sd(pkg, sd_files, kaihen_ver, receipt):
    """Determine if a catalog package is installed on Switch 2 SD card and whether it is up to date."""
    name = pkg["name"]
    asset = (pkg.get("asset") or "").strip()
    target = _norm_sd_target(pkg.get("target"), name)
    expected_sha = (pkg.get("sha256") or "").lower()
    expected_sz = int(pkg.get("size") or 0)

    if name == "kaihen":
        if kaihen_ver:
            up = _norm_ver(kaihen_ver) == _norm_ver(pkg.get("version", ""))
            return True, kaihen_ver, ("up_to_date" if up else "update_available"), "/kaihen/system.json"
        return False, "", "not_installed", ""

    # 1. Receipt match (most accurate when installed by NS2RomTool)
    if receipt:
        r_files = receipt.get("files") or []
        still_there = any(rf.lower() in sd_files for rf in r_files)
        if still_there:
            r_sha = (receipt.get("sha256") or "").lower()
            r_ver = receipt.get("version") or ""
            if expected_sha and r_sha == expected_sha:
                return True, r_ver or pkg.get("version", ""), "up_to_date", (receipt.get("nro_files") or r_files)[0]
            if r_ver and _norm_ver(r_ver) == _norm_ver(pkg.get("version", "")):
                return True, r_ver, "up_to_date", (receipt.get("nro_files") or r_files)[0]
            return True, r_ver or "已安装（旧版）", "update_available", (receipt.get("nro_files") or r_files)[0]

    # 2. Direct target/asset match on SD card (NEVER match generic shared dirs like /switch or /)
    SHARED_DIRS = {"/", "/switch", "/kaihen", "/kaihen/lib", "/kaihen/bin", "/kaihen/plugins"}
    is_dedicated_dir = target.lower() not in SHARED_DIRS
    cands = []
    if asset and not asset.lower().endswith((".zip", ".gz", ".xz")):
        cands.append(f"{target}/{asset}".lower())
        cands.append(f"/switch/{asset}".lower())
        cands.append(f"/switch/{name}/{asset}".lower())
        # Also match stripped version name like JKSV-NS2.nro vs JKSV-NS2-1.0.2.nro, or dedicated app folder
        base_prefix = re.sub(r"[-_]?v?\d+\.\d+.*$", "", os.path.splitext(asset)[0], flags=re.I).lower()
        for lp, meta in sd_files.items():
            if not lp.endswith(".nro"):
                continue
            stem = os.path.splitext(meta["name"])[0].lower()
            if (is_dedicated_dir and meta["dir"].lower() == target.lower()) or (
                base_prefix and len(base_prefix) >= 3 and stem == base_prefix
            ):
                cands.append(lp)
    else:
        # ZIP package: match .nro inside a dedicated app directory, OR known /kaihen/plugins/*.nso
        zip_dirs = {f"/switch/{name}".lower()}
        if is_dedicated_dir:
            zip_dirs.add(target.lower())
        for lp, meta in sd_files.items():
            if lp.endswith(".nro") and meta["dir"].lower() in zip_dirs:
                cands.append(lp)
        # Also match plugin .nso by name stem (e.g. ftpd-plugin -> ftpd.nso, ouncecontrol -> ounce-control.nso)
        norm_pkg = re.sub(r"[^a-z0-9]", "", name.lower().replace("-plugin", ""))
        if len(norm_pkg) >= 4:
            for lp, meta in sd_files.items():
                if meta["dir"].lower() == "/kaihen/plugins" and lp.endswith(".nso"):
                    norm_nso = re.sub(r"[^a-z0-9]", "", os.path.splitext(meta["name"])[0].lower())
                    if norm_nso == norm_pkg:
                        cands.append(lp)

    seen = set()
    for lp in cands:
        if lp in seen or lp not in sd_files:
            continue
        seen.add(lp)
        meta = sd_files[lp]
        # Exact size match for standalone NRO / shared lib
        if asset and not asset.lower().endswith((".zip", ".gz", ".xz")) and expected_sz > 0:
            if meta["size"] == expected_sz:
                return True, pkg.get("version", ""), "up_to_date", meta["path"]
            return True, "已安装（版本不同）", "update_available", meta["path"]
        # Special case: Sphaira zip -> verify against local backup or known size / version
        if name == "sphaira":
            return True, "已安装", "installed_check", meta["path"]
        return True, "已安装", "installed_unknown", meta["path"]

    return False, "", "not_installed", ""


def _load_store_zh_dict():
    cand = os.path.join(os.path.dirname(os.path.abspath(__file__)), "store_zh_cn.json")
    if os.path.isfile(cand):
        return _load_json_file(cand, {})
    return {}


def _build_seedswap_store_entry(force_refresh=False):
    """Synthesize a unified StorePackage entry for SeedSwap (not in Brewstore repo)."""
    os.makedirs(CACHE_DIR, exist_ok=True)
    cpath = os.path.join(CACHE_DIR, "seedswap_release.json")
    rel = None
    if not force_refresh and os.path.isfile(cpath) and (time.time() - os.path.getmtime(cpath)) < BREWSTORE_TTL_SECONDS:
        rel = _load_json_file(cpath, None)
    if not rel:
        try:
            rels = _gh_json("https://api.github.com/repos/Hinoaaaaaf212/SeedSwap/releases?per_page=1")
            if rels:
                rel = rels[0]
                _save_json_file(cpath, rel)
        except Exception:
            rel = _load_json_file(cpath, None)
    ver = str((rel or {}).get("tag_name") or "v1.13.0")
    pub_raw = str((rel or {}).get("published_at") or "")
    pub_date = pub_raw[:10]
    pub_ts = 0
    if pub_raw:
        try:
            import calendar
            pub_ts = int(calendar.timegm(time.strptime(pub_raw[:19], "%Y-%m-%dT%H:%M:%S")))
        except Exception:
            pub_ts = 0
    changelog = "\n".join(str((rel or {}).get("body") or "").strip().splitlines()[:8])
    dl_url = ""
    size = 0
    for a in (rel or {}).get("assets") or []:
        if "seedswap.nro" in str(a.get("name") or "").lower():
            dl_url = a.get("browser_download_url") or ""
            size = int(a.get("size") or 0)
            break
    return {
        "name": "seedswap",
        "title": "SeedSwap",
        "author": "Hinoaaaaaf212",
        "description": "Switch 1 / Switch 2 游戏 HOME 桌面直装与管理工具。",
        "version": ver,
        "category": "uti",
        "asset": "seedswap.nro",
        "target": "sdmc:/switch",
        "size": size,
        "sha256": "",
        "published": pub_ts,
        "published_str": pub_date,
        "url": "https://github.com/Hinoaaaaaf212/SeedSwap",
        "download_url": dl_url,
        "icon": "",
        "changelog": changelog,
        "depends": [],
    }


def store_catalog(ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT, force_refresh=False, scan_sd=False):
    raw = _fetch_brewstore_raw(force_refresh=force_refresh)
    pkgs = list(raw.get("packages") or [])
    if not any(p.get("name") == "seedswap" for p in pkgs):
        pkgs.append(_build_seedswap_store_entry(force_refresh=force_refresh))
    favorites = set(_load_json_file(STORE_FAVORITES_PATH, []))
    receipts = _load_json_file(STORE_RECEIPTS_PATH, {})
    zh_map = _load_store_zh_dict()

    ftp = None
    sd_files = {}
    kaihen_ver = ""
    plugin_status_raw = ""
    if scan_sd:
        try:
            ftp = connect_ftp(ip, port, timeout=4)
            sd_files, kaihen_ver, plugin_status_raw = _scan_sd_homebrew(ftp)
        except Exception:
            ftp = None

    # For sphaira installed via zip without receipt, check embedded version string directly over FTP
    sphaira_ver = ""
    if ftp and "/switch/sphaira/sphaira.nro" in sd_files:
        try:
            buf = bytearray()
            ftp.retrbinary("RETR /switch/sphaira/sphaira.nro", buf.extend)
            sphaira_ver = _extract_version_from_nro_bytes(bytes(buf), "sphaira")
        except Exception:
            pass

    if ftp:
        try:
            ftp.quit()
        except Exception:
            pass

    items = []
    matched_sd_paths = set()
    for p in pkgs:
        name = p.get("name") or ""
        if not name:
            continue
        asset = p.get("asset") or ""
        ext = os.path.splitext(asset)[1].lower()
        is_sys = bool(p.get("system")) or name in STORE_MANUAL_ONLY_NAMES
        can_auto = (not is_sys) and bool(p.get("download_url")) and ext in (".nro", ".zip", ".1", ".0")

        cpath = _store_cache_path(p)
        cached = os.path.isfile(cpath)
        rec = receipts.get(name)

        installed = False
        inst_ver = ""
        state = "available"
        sd_path = ""
        if scan_sd and sd_files:
            installed, inst_ver, state, sd_path = _match_pkg_on_sd(p, sd_files, kaihen_ver, rec)
            if name == "sphaira" and installed and sphaira_ver:
                inst_ver = sphaira_ver
                state = "up_to_date" if _norm_ver(sphaira_ver) == _norm_ver(p.get("version", "")) else "update_available"
            elif state == "installed_unknown":
                state = "up_to_date"
            if sd_path:
                matched_sd_paths.add(sd_path.lower())

        pub_ts = int(p.get("published") or 0) if isinstance(p.get("published"), (int, float)) else 0
        pub_str = p.get("published_str") or ""
        if not pub_str and pub_ts > 0:
            try:
                pub_str = time.strftime("%Y-%m-%d", time.localtime(pub_ts))
            except Exception:
                pub_str = ""

        zh_entry = zh_map.get(name)
        orig_title = p.get("title") or name
        orig_desc = p.get("description") or ""
        display_title = zh_entry[0] if (isinstance(zh_entry, list) and len(zh_entry) >= 1 and zh_entry[0]) else orig_title
        display_desc = zh_entry[1] if (isinstance(zh_entry, list) and len(zh_entry) >= 2 and zh_entry[1]) else orig_desc

        # Detect whether this installed item is a kaiHEN plugin (.nso) and whether it's currently running
        is_plugin_pkg = False
        plugin_running = None
        if installed:
            nso_names = []
            if rec:
                for rf in rec.get("files") or []:
                    if rf.lower().startswith("/kaihen/plugins/") and rf.lower().endswith(".nso"):
                        nso_names.append(os.path.splitext(os.path.basename(rf))[0].lower())
            if sd_path.lower().startswith("/kaihen/plugins/") and sd_path.lower().endswith(".nso"):
                nso_names.append(os.path.splitext(os.path.basename(sd_path))[0].lower())
            if nso_names:
                is_plugin_pkg = True
                ps_low = plugin_status_raw.lower()
                plugin_running = any(f"{nn}: running" in ps_low for nn in nso_names)

        items.append({
            "name": name,
            "title": display_title,
            "orig_title": orig_title,
            "author": p.get("author") or "",
            "description": display_desc,
            "orig_description": orig_desc,
            "version": str(p.get("version") or ""),
            "category": p.get("category") or "app",
            "asset": asset,
            "asset_type": "zip" if ext == ".zip" else ("nro" if ext == ".nro" else "other"),
            "target": _norm_sd_target(p.get("target"), name),
            "size": int(p.get("size") or 0),
            "sha256": (p.get("sha256") or "").lower(),
            "published": pub_str,
            "published_ts": pub_ts,
            "url": p.get("url") or "",
            "download_url": p.get("download_url") or "",
            "icon": p.get("icon") or "",
            "changelog": p.get("changelog") or "",
            "depends": p.get("depends") or [],
            "is_system": is_sys,
            "can_install": can_auto,
            "is_favorite": name in favorites,
            "is_cached": cached,
            "has_receipt": rec is not None,
            "installed": installed,
            "installed_version": inst_ver,
            "sd_path": sd_path,
            "state": state,
            "is_plugin": is_plugin_pkg,
            "plugin_running": plugin_running,
        })

    cache_bytes, cache_files = _get_cache_stats()
    return {
        "ok": True,
        "ftp_connected": bool(scan_sd and (sd_files or kaihen_ver)),
        "total_count": len(items),
        "cache_bytes": cache_bytes,
        "cache_files": cache_files,
        "plugin_status": plugin_status_raw,
        "items": items,
    }


def _find_store_pkg(pkg_name):
    if pkg_name == "seedswap":
        return _build_seedswap_store_entry(force_refresh=False)
    raw = _fetch_brewstore_raw(force_refresh=False)
    for p in raw.get("packages") or []:
        if p.get("name") == pkg_name:
            return p
    raise RuntimeError(f"商店目录中未找到软件包：{pkg_name}")


def _ensure_store_asset_downloaded(pkg):
    dl_url = pkg.get("download_url")
    if not dl_url:
        raise RuntimeError(f"{pkg.get('title') or pkg['name']} 没有直接下载链接，请打开 GitHub 主页手动安装")
    expected_sha = (pkg.get("sha256") or "").lower()
    cpath = _store_cache_path(pkg)
    os.makedirs(os.path.dirname(cpath), exist_ok=True)

    if os.path.isfile(cpath):
        emit({"event": "progress", "step": "命中 Mac 本地缓存，正在校验 SHA-256...", "pct": 20})
        actual = _file_sha256(cpath)
        if not expected_sha or actual == expected_sha:
            return cpath, actual, True
        os.remove(cpath)

    emit({"event": "progress", "step": f"正在从 GitHub 下载 {pkg.get('asset') or pkg['name']}...", "pct": 15})
    tmp = cpath + ".partial"
    req = urllib.request.Request(dl_url, headers={"User-Agent": "NS2RomTool/1.0"})
    total = int(pkg.get("size") or 0)
    got = 0
    last_t = 0.0
    h = hashlib.sha256()
    with urllib.request.urlopen(req, timeout=120) as r, open(tmp, "wb") as out:
        clen = r.headers.get("Content-Length")
        if clen and clen.isdigit():
            total = int(clen)
        while True:
            chunk = r.read(256 * 1024)
            if not chunk:
                break
            out.write(chunk)
            h.update(chunk)
            got += len(chunk)
            now = time.monotonic()
            if now - last_t >= 0.25:
                last_t = now
                pct = round(15.0 + (got * 45.0 / max(total, 1)), 1) if total > 0 else 35.0
                emit({"event": "progress", "step": f"正在下载 {pkg.get('asset')} ({got / 1048576:.1f} MiB)...", "pct": min(pct, 60.0)})
    actual = h.hexdigest().lower()
    if expected_sha and actual != expected_sha:
        try:
            os.remove(tmp)
        except Exception:
            pass
        raise RuntimeError(f"SHA-256 校验失败！官方期望 {expected_sha[:16]}...，实际下载 {actual[:16]}...（文件可能已更新或损坏，请刷新商店目录）")
    os.replace(tmp, cpath)
    return cpath, actual, False


def _should_sync_sphaira_hbmenu(ftp):
    """Return True iff the Switch 2 actually uses Sphaira as /hbmenu.nro
    (either config.ini has replace_hbmenu=1, or /hbmenu.nro matches sphaira.nro / contains 'sphaira v').
    """
    if not ftp:
        return False
    # 1. Check /config/sphaira/config.ini -> replace_hbmenu=1
    try:
        buf = bytearray()
        ftp.retrbinary("RETR /config/sphaira/config.ini", buf.extend)
        for line in buf.decode("utf-8", "ignore").splitlines():
            s = line.strip().lower()
            if s == "replace_hbmenu=1" or s == "replace_hbmenu = 1":
                return True
    except Exception:
        pass
    # 2. Check whether /hbmenu.nro on SD is actually Sphaira
    try:
        hb_sz = ftp.size("/hbmenu.nro")
        if not hb_sz or hb_sz <= 0:
            return False
        try:
            sp_sz = ftp.size("/switch/sphaira/sphaira.nro")
            if sp_sz and hb_sz == sp_sz:
                return True
        except Exception:
            pass
        if hb_sz < 10 * 1024 * 1024:
            buf = bytearray()
            ftp.retrbinary("RETR /hbmenu.nro", buf.extend)
            if re.search(rb"sphaira v[0-9]+\.[0-9]+", bytes(buf)):
                return True
    except Exception:
        pass
    return False


def _stage_store_files(pkg, cached_path, sync_sphaira_hbmenu=False):
    """Return list of (sd_path, data_bytes) pairs to write to Switch 2 SD card."""
    name = pkg["name"]
    asset = os.path.basename(pkg.get("asset") or os.path.basename(cached_path))
    target = _norm_sd_target(pkg.get("target"), name)
    ext = os.path.splitext(asset)[1].lower()
    staged = []  # list of (remote_sd_path, bytes)

    if ext != ".zip":
        data = open(cached_path, "rb").read()
        if ext == ".nro" and (len(data) < 0x1000 or b"NRO0" not in data[:0x40]):
            raise RuntimeError("下载的 NRO 文件头校验失败（非合法 NRO0）")
        remote = f"{target}/{asset}" if target != "/" else f"/{asset}"
        staged.append((remote, data))
        return staged

    strip_prefix = (pkg.get("stripPrefix") or "").lstrip("/")
    extract_only = pkg.get("extractOnly") or []

    with zipfile.ZipFile(cached_path, "r") as zf:
        infos = [zi for zi in zf.infolist() if not zi.is_dir()]
        # Detect if zip already has switch/ or kaihen/ root when target wasn't explicitly set
        raw_has_sd_root = any(zi.filename.lstrip("/").startswith(("switch/", "kaihen/")) for zi in infos)
        explicit_target = bool((pkg.get("target") or "").strip())

        for zi in infos:
            rel = zi.filename.lstrip("/")
            if not rel or ".." in rel.split("/"):
                continue
            parts = rel.split("/")
            if any(pt in SKIP_NAMES or pt.startswith("._") for pt in parts):
                continue
            if strip_prefix:
                if not rel.startswith(strip_prefix):
                    continue
                rel = rel[len(strip_prefix):].lstrip("/")
                if not rel:
                    continue
            if extract_only:
                if not any(rel == eo or rel.startswith(eo) for eo in extract_only):
                    continue
            if not rel.isascii():
                continue
            if explicit_target:
                remote = f"{target}/{rel}" if target != "/" else f"/{rel}"
            elif raw_has_sd_root:
                remote = f"/{rel}"
            else:
                remote = f"{target}/{rel}"
            staged.append((remote, zf.read(zi.filename)))

    # Sphaira dual-path safeguard: only sync /hbmenu.nro when the console actually uses Sphaira as hbmenu
    if name == "sphaira" and sync_sphaira_hbmenu:
        sph = next((data for rp, data in staged if rp.lower().endswith("/sphaira.nro")), None)
        if sph:
            staged.append(("/hbmenu.nro", sph))

    if not staged:
        raise RuntimeError("ZIP 压缩包内未匹配到可安装的 Switch 文件")
    return staged


def _is_protected_config(remote_path):
    ext = os.path.splitext(remote_path)[1].lower()
    return ext in PROTECTED_CONFIG_EXTS


def store_preview(pkg_name, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    pkg = _find_store_pkg(pkg_name)
    if bool(pkg.get("system")) or pkg_name in STORE_MANUAL_ONLY_NAMES:
        raise RuntimeError(f"{pkg.get('title')} 属于底层系统组件，为安全起见不支持自动写入，请点击 GitHub 主页核对说明后手动安装。")
    cpath, sha, from_cache = _ensure_store_asset_downloaded(pkg)

    # Probe Switch 2 FTP first so Sphaira can detect whether /hbmenu.nro is actually replaced
    ftp = None
    ftp_ok = False
    try:
        ftp = connect_ftp(ip, port, timeout=4)
        ftp_ok = True
    except Exception:
        ftp = None

    emit({"event": "progress", "step": "正在解析安装包目录结构...", "pct": 70})
    sync_hb = _should_sync_sphaira_hbmenu(ftp) if (pkg_name == "sphaira" and ftp_ok) else False
    staged = _stage_store_files(pkg, cpath, sync_sphaira_hbmenu=sync_hb)

    emit({"event": "progress", "step": "正在对比主机 SD 卡已有文件...", "pct": 85})
    plan_files = []
    try:
        for rp, data in staged:
            exists = False
            remote_sz = 0
            if ftp:
                try:
                    rsz = ftp.size(rp)
                    if rsz is not None and rsz >= 0:
                        exists = True
                        remote_sz = rsz
                except Exception:
                    exists = False
            if exists and _is_protected_config(rp):
                action = "protect"
            elif exists:
                action = "replace"
            else:
                action = "add"
            plan_files.append({
                "path": rp,
                "size": len(data),
                "remote_size": remote_sz,
                "action": action,
            })
    finally:
        if ftp:
            try:
                ftp.quit()
            except Exception:
                pass

    emit({
        "event": "done",
        "ok": True,
        "name": pkg_name,
        "title": pkg.get("title") or pkg_name,
        "version": str(pkg.get("version") or ""),
        "sha256": sha,
        "from_cache": from_cache,
        "ftp_connected": ftp_ok,
        "files": plan_files,
        "add_count": sum(1 for x in plan_files if x["action"] == "add"),
        "replace_count": sum(1 for x in plan_files if x["action"] == "replace"),
        "protect_count": sum(1 for x in plan_files if x["action"] == "protect"),
        "total_bytes": sum(x["size"] for x in plan_files),
    })


def store_install(pkg_name, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT, overwrite_configs=False):
    pkg = _find_store_pkg(pkg_name)
    if bool(pkg.get("system")) or pkg_name in STORE_MANUAL_ONLY_NAMES:
        raise RuntimeError(f"{pkg.get('title')} 属于底层系统组件，禁止自动覆盖。")
    cpath, sha, _ = _ensure_store_asset_downloaded(pkg)

    f = connect_ftp(ip, port, timeout=15)
    sync_hb = _should_sync_sphaira_hbmenu(f) if pkg_name == "sphaira" else False
    staged = _stage_store_files(pkg, cpath, sync_sphaira_hbmenu=sync_hb)
    dcache = set()
    written_files = []
    skipped_configs = []
    rollback_id = None
    try:
        # Auto-backup existing files on Switch 2 before overwriting so user can roll back
        receipts_before = _load_json_file(STORE_RECEIPTS_PATH, {})
        prev_rec = receipts_before.get(pkg_name) or {}
        prev_ver = str(prev_rec.get("version") or "旧版")
        overwrite_candidates = []
        for rp, _ in staged:
            if not overwrite_configs and _is_protected_config(rp):
                continue
            overwrite_candidates.append(rp)
        rollback_id = _create_rollback_snapshot(
            f,
            pkg_name=pkg_name,
            pkg_title=pkg.get("title") or pkg_name,
            prev_version=prev_ver,
            remote_paths=overwrite_candidates,
        )

        total = len(staged)
        for idx, (rp, data) in enumerate(staged):
            if not overwrite_configs and _is_protected_config(rp):
                try:
                    if f.size(rp) is not None:
                        skipped_configs.append(rp)
                        continue
                except Exception:
                    pass
            emit({
                "event": "progress",
                "step": f"[{idx + 1}/{total}] 正在写入 {rp}...",
                "pct": round(60.0 + (idx + 1) * 35.0 / max(total, 1), 1),
            })
            ftp_ensure_dir(f, os.path.dirname(rp), dcache)
            f.storbinary(f"STOR {rp}", io.BytesIO(data))
            rsz = f.size(rp)
            if rsz != len(data):
                raise RuntimeError(f"上传校验失败 {rp}: local={len(data)} remote={rsz}")
            written_files.append(rp)
    finally:
        f.quit()

    receipts = _load_json_file(STORE_RECEIPTS_PATH, {})
    all_managed = sorted(set(written_files + skipped_configs))
    receipts[pkg_name] = {
        "name": pkg_name,
        "title": pkg.get("title") or pkg_name,
        "version": str(pkg.get("version") or ""),
        "sha256": sha,
        "installed_at": time.strftime("%Y-%m-%d %H:%M:%S"),
        "files": all_managed,
        "nro_files": [x for x in all_managed if x.lower().endswith(".nro")],
    }
    _save_json_file(STORE_RECEIPTS_PATH, receipts)

    emit({
        "event": "done",
        "ok": True,
        "name": pkg_name,
        "version": str(pkg.get("version") or ""),
        "written": len(written_files),
        "protected_skipped": len(skipped_configs),
        "rollback_id": rollback_id or "",
        "files": written_files,
    })


def store_uninstall(pkg_name, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT, nro_only=False):
    if pkg_name in ("sphaira", "kaihen", "kaihen-libs", "okaihen"):
        raise RuntimeError(f"为防止丢失桌面菜单或越狱环境，不允许自动卸载核心组件 {pkg_name}。")
    receipts = _load_json_file(STORE_RECEIPTS_PATH, {})
    rec = receipts.get(pkg_name)
    targets = []
    if rec:
        targets = rec.get("nro_files") if nro_only else rec.get("files")
        targets = list(targets or [])
    else:
        # Fallback: locate known file on SD via catalog metadata
        pkg = _find_store_pkg(pkg_name)
        tdir = _norm_sd_target(pkg.get("target"), pkg_name)
        asset = pkg.get("asset") or ""
        if asset and not asset.lower().endswith(".zip"):
            targets = [f"{tdir}/{asset}"]
        else:
            # Find .nro inside target dir
            f_scan = connect_ftp(ip, port, timeout=6)
            try:
                for e in ftp_list_entries(f_scan, tdir):
                    if not e["is_dir"] and (not nro_only or e["name"].lower().endswith(".nro")):
                        targets.append(f"{tdir}/{e['name']}")
            finally:
                f_scan.quit()

    if not targets:
        raise RuntimeError("未找到可卸载的主机文件记录")

    f = connect_ftp(ip, port, timeout=10)
    deleted = []
    try:
        for rp in targets:
            if rp == "/hbmenu.nro" or rp.startswith("/kaihen/bin"):
                continue
            try:
                f.delete(rp)
                deleted.append(rp)
            except Exception:
                pass
    finally:
        f.quit()

    if rec:
        rem = [x for x in (rec.get("files") or []) if x not in deleted]
        if not rem or not nro_only:
            receipts.pop(pkg_name, None)
        else:
            rec["files"] = rem
            rec["nro_files"] = [x for x in rem if x.lower().endswith(".nro")]
            receipts[pkg_name] = rec
        _save_json_file(STORE_RECEIPTS_PATH, receipts)

    return {"ok": True, "name": pkg_name, "deleted": deleted, "nro_only": nro_only}


def store_toggle_favorite(pkg_name, on=True):
    favs = set(_load_json_file(STORE_FAVORITES_PATH, []))
    if on:
        favs.add(pkg_name)
    else:
        favs.discard(pkg_name)
    _save_json_file(STORE_FAVORITES_PATH, sorted(favs))
    return {"ok": True, "name": pkg_name, "is_favorite": on}


def store_clear_cache():
    freed, cnt = _get_cache_stats()
    if os.path.isdir(STORE_CACHE_DIR):
        shutil.rmtree(STORE_CACHE_DIR, ignore_errors=True)
    return {"ok": True, "freed_bytes": freed, "removed_files": cnt}


# ---------------------------------------------------------------------------
# Config Backups & Store Rollback Snapshots
# ---------------------------------------------------------------------------

def _sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def _create_rollback_snapshot(f, pkg_name, pkg_title, prev_version, remote_paths):
    existing = []
    for rp in remote_paths:
        try:
            buf = bytearray()
            f.retrbinary(f"RETR {rp}", buf.extend, blocksize=65536)
            if buf:
                existing.append((rp, bytes(buf)))
        except Exception:
            continue
    if not existing:
        return None

    emit({"event": "progress", "step": f"更新前正在备份旧版 {pkg_title}...", "pct": 58.0})
    now = time.localtime()
    ts_int = int(time.time())
    safe_pkg = re.sub(r"[^A-Za-z0-9_.-]+", "_", pkg_name)
    snap_id = f"rb_{safe_pkg}_{time.strftime('%Y%m%d_%H%M%S', now)}"
    snap_dir = os.path.join(ROLLBACK_BACKUP_DIR, snap_id)
    files_meta = []
    total_bytes = 0
    for rp, data in existing:
        rel_clean = rp.lstrip("/")
        local_rel = os.path.join("files", rel_clean)
        abs_dst = os.path.join(snap_dir, local_rel)
        os.makedirs(os.path.dirname(abs_dst), exist_ok=True)
        with open(abs_dst, "wb") as wf:
            wf.write(data)
        total_bytes += len(data)
        files_meta.append({
            "remote_path": rp,
            "rel_path": local_rel.replace(os.sep, "/"),
            "size": len(data),
            "sha256": _sha256_bytes(data),
        })

    manifest = {
        "id": snap_id,
        "kind": "rollback",
        "title": pkg_title,
        "pkg_name": pkg_name,
        "pkg_title": pkg_title,
        "version": prev_version,
        "created_at": time.strftime("%Y-%m-%d %H:%M", now),
        "created_ts": ts_int,
        "file_count": len(files_meta),
        "total_bytes": total_bytes,
        "files": files_meta,
    }
    _save_json_file(os.path.join(snap_dir, "manifest.json"), manifest)

    # Keep latest 3 rollback snapshots per package
    if os.path.isdir(ROLLBACK_BACKUP_DIR):
        same_pkg = []
        for entry in os.listdir(ROLLBACK_BACKUP_DIR):
            mp = os.path.join(ROLLBACK_BACKUP_DIR, entry, "manifest.json")
            if not os.path.isfile(mp):
                continue
            m = _load_json_file(mp, {})
            if m.get("pkg_name") == pkg_name:
                same_pkg.append((int(m.get("created_ts") or 0), os.path.join(ROLLBACK_BACKUP_DIR, entry)))
        same_pkg.sort(key=lambda x: x[0], reverse=True)
        for _, old_dir in same_pkg[3:]:
            shutil.rmtree(old_dir, ignore_errors=True)

    return snap_id


def _load_backup_dir(base_dir):
    out = []
    if not os.path.isdir(base_dir):
        return out
    for entry in os.listdir(base_dir):
        mp = os.path.join(base_dir, entry, "manifest.json")
        if not os.path.isfile(mp):
            continue
        m = _load_json_file(mp, None)
        if isinstance(m, dict) and m.get("id"):
            out.append({
                "id": str(m.get("id")),
                "kind": str(m.get("kind") or "config"),
                "title": str(m.get("title") or m.get("id")),
                "pkg_name": str(m.get("pkg_name") or ""),
                "version": str(m.get("version") or ""),
                "created_at": str(m.get("created_at") or ""),
                "created_ts": int(m.get("created_ts") or 0),
                "file_count": int(m.get("file_count") or len(m.get("files") or [])),
                "total_bytes": int(m.get("total_bytes") or 0),
                "paths": [x.get("remote_path", "") for x in (m.get("files") or [])],
            })
    out.sort(key=lambda x: x["created_ts"], reverse=True)
    return out


def backup_list():
    os.makedirs(BACKUP_ROOT, exist_ok=True)
    return {
        "backup_root": BACKUP_ROOT,
        "configs": _load_backup_dir(CONFIG_BACKUP_DIR),
        "rollbacks": _load_backup_dir(ROLLBACK_BACKUP_DIR),
    }


def _collect_config_paths(f):
    targets = []
    try:
        cfg_files, _ = _ftp_walk_files(f, "/config")
        for rp, sz in cfg_files:
            if sz <= MAX_CONFIG_FILE_BYTES:
                targets.append((rp, sz))
    except Exception:
        pass
    try:
        for ent in ftp_list_entries(f, "/kaihen"):
            if not ent["is_dir"] and ent["size"] <= MAX_CONFIG_FILE_BYTES:
                ext = os.path.splitext(ent["name"])[1].lower()
                if ext in BACKUP_CONFIG_EXTS:
                    targets.append((f"/kaihen/{ent['name']}", int(ent["size"])))
    except Exception:
        pass
    try:
        for ent in ftp_list_entries(f, "/switch"):
            if not ent["is_dir"]:
                continue
            sub = f"/switch/{ent['name']}"
            for child in ftp_list_entries(f, sub):
                if not child["is_dir"] and child["size"] <= MAX_CONFIG_FILE_BYTES:
                    ext = os.path.splitext(child["name"])[1].lower()
                    if ext in BACKUP_CONFIG_EXTS:
                        targets.append((f"{sub}/{child['name']}", int(child["size"])))
    except Exception:
        pass
    seen = set()
    uniq = []
    for rp, sz in targets:
        if rp not in seen:
            seen.add(rp)
            uniq.append((rp, sz))
    return uniq


def backup_config(ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    f = connect_ftp(ip, port, timeout=15)
    try:
        emit({"event": "progress", "step": "正在扫描主机配置文件...", "pct": 5.0})
        targets = _collect_config_paths(f)
        if not targets:
            raise RuntimeError("未在主机 /config 或 /kaihen 中找到可备份的配置文件")

        now = time.localtime()
        ts_int = int(time.time())
        snap_id = f"cfg_{time.strftime('%Y%m%d_%H%M%S', now)}"
        snap_dir = os.path.join(CONFIG_BACKUP_DIR, snap_id)
        files_meta = []
        total_bytes = 0
        total = len(targets)

        for idx, (rp, _) in enumerate(targets, 1):
            emit({
                "event": "progress",
                "step": f"[{idx}/{total}] 正在备份 {rp}...",
                "pct": round(10.0 + idx * 85.0 / max(total, 1), 1),
            })
            buf = bytearray()
            try:
                f.retrbinary(f"RETR {rp}", buf.extend, blocksize=65536)
            except Exception:
                continue
            data = bytes(buf)
            local_rel = os.path.join("files", rp.lstrip("/"))
            abs_dst = os.path.join(snap_dir, local_rel)
            os.makedirs(os.path.dirname(abs_dst), exist_ok=True)
            with open(abs_dst, "wb") as wf:
                wf.write(data)
            total_bytes += len(data)
            files_meta.append({
                "remote_path": rp,
                "rel_path": local_rel.replace(os.sep, "/"),
                "size": len(data),
                "sha256": _sha256_bytes(data),
            })

        if not files_meta:
            shutil.rmtree(snap_dir, ignore_errors=True)
            raise RuntimeError("未能读取任何配置文件")

        manifest = {
            "id": snap_id,
            "kind": "config",
            "title": f"配置快照 {time.strftime('%Y-%m-%d %H:%M', now)}",
            "pkg_name": "",
            "pkg_title": "",
            "version": "",
            "created_at": time.strftime("%Y-%m-%d %H:%M", now),
            "created_ts": ts_int,
            "file_count": len(files_meta),
            "total_bytes": total_bytes,
            "files": files_meta,
        }
        _save_json_file(os.path.join(snap_dir, "manifest.json"), manifest)
        emit({
            "event": "done",
            "ok": True,
            "id": snap_id,
            "written": len(files_meta),
            "total_bytes": total_bytes,
        })
    finally:
        f.quit()


def _find_backup_dir(backup_id):
    if not backup_id or "/" in backup_id or "\\" in backup_id or ".." in backup_id:
        raise RuntimeError("无效的备份编号")
    for base in (CONFIG_BACKUP_DIR, ROLLBACK_BACKUP_DIR):
        cand = os.path.join(base, backup_id)
        if os.path.isfile(os.path.join(cand, "manifest.json")):
            return cand
    raise RuntimeError(f"找不到备份：{backup_id}")


def backup_restore(backup_id, ip=DEFAULT_SWITCH_IP, port=DEFAULT_FTP_PORT):
    snap_dir = _find_backup_dir(backup_id)
    manifest = _load_json_file(os.path.join(snap_dir, "manifest.json"), {})
    files = manifest.get("files") or []
    if not files:
        raise RuntimeError("备份清单为空")

    emit({"event": "progress", "step": "正在校验本地快照 SHA-256...", "pct": 10.0})
    verified = []
    for item in files:
        rp = _norm_remote_path(item.get("remote_path", ""))
        rel = item.get("rel_path", "")
        lp = os.path.join(snap_dir, rel)
        if not os.path.isfile(lp):
            raise RuntimeError(f"备份文件缺失：{rel}")
        with open(lp, "rb") as rf:
            data = rf.read()
        expected = str(item.get("sha256") or "")
        if expected and _sha256_bytes(data) != expected:
            raise RuntimeError(f"SHA-256 校验失败，已中止恢复：{rp}")
        verified.append((rp, data))

    f = connect_ftp(ip, port, timeout=15)
    dcache = set()
    try:
        total = len(verified)
        total_bytes = 0
        for idx, (rp, data) in enumerate(verified, 1):
            emit({
                "event": "progress",
                "step": f"[{idx}/{total}] 正在恢复 {rp}...",
                "pct": round(15.0 + idx * 80.0 / max(total, 1), 1),
            })
            ftp_ensure_dir(f, posixpath.dirname(rp), dcache)
            f.storbinary(f"STOR {rp}", io.BytesIO(data), blocksize=65536)
            rsz = f.size(rp)
            if rsz != len(data):
                raise RuntimeError(f"写回校验失败 {rp}: local={len(data)} remote={rsz}")
            total_bytes += len(data)
        emit({
            "event": "done",
            "ok": True,
            "id": backup_id,
            "written": total,
            "total_bytes": total_bytes,
        })
    finally:
        f.quit()


def backup_delete(backup_id):
    snap_dir = _find_backup_dir(backup_id)
    shutil.rmtree(snap_dir)
    return {"deleted": backup_id}


# ---------------------------------------------------------------------------
# CLI Dispatch
# ---------------------------------------------------------------------------

def main():
    p = argparse.ArgumentParser(description="NS2RomTool core CLI")
    p.add_argument("--keys", default=None)
    p.add_argument("--ip", default=DEFAULT_SWITCH_IP)
    p.add_argument("--port", type=int, default=DEFAULT_FTP_PORT)
    sub = p.add_subparsers(dest="cmd", required=True)

    sp_ins = sub.add_parser("inspect")
    sp_ins.add_argument("paths", nargs="+")

    sp_ren = sub.add_parser("rename")
    sp_ren.add_argument("path")

    sp_spl = sub.add_parser("split")
    sp_spl.add_argument("path")
    sp_spl.add_argument("out_dir")
    sp_spl.add_argument("--restore-cart-dist", action="store_true")

    sp_norm = sub.add_parser("normalize")
    sp_norm.add_argument("path")
    sp_norm.add_argument("out_dir")

    sp_push = sub.add_parser("push")
    sp_push.add_argument("--storage", choices=["nand", "sd", "mtp_nsp", "ftp_nsp"], default="nand")
    sp_push.add_argument("--force", action="store_true")
    sp_push.add_argument("paths", nargs="+")

    sub.add_parser("device-status")
    sub.add_parser("usb-probe")
    sub.add_parser("home-list")

    sp_cln = sub.add_parser("clean-nsp")
    sp_cln.add_argument("filenames", nargs="+")

    sp_mod = sub.add_parser("upload-mod")
    sp_mod.add_argument("tid")
    sp_mod.add_argument("local_dir")

    sp_sc = sub.add_parser("store-catalog")
    sp_sc.add_argument("--refresh", action="store_true")
    sp_sc.add_argument("--scan-sd", action="store_true")

    sp_sp = sub.add_parser("store-preview")
    sp_sp.add_argument("pkg_name")

    sp_si = sub.add_parser("store-install")
    sp_si.add_argument("pkg_name")
    sp_si.add_argument("--overwrite-configs", action="store_true")

    sp_su = sub.add_parser("store-uninstall")
    sp_su.add_argument("pkg_name")
    sp_su.add_argument("--nro-only", action="store_true")

    sp_sf = sub.add_parser("store-favorite")
    sp_sf.add_argument("pkg_name")
    sp_sf.add_argument("state", choices=["on", "off"])

    sub.add_parser("store-clear-cache")

    sp_fsl = sub.add_parser("fs-list")
    sp_fsl.add_argument("path", nargs="?", default="/")

    sp_fsm = sub.add_parser("fs-mkdir")
    sp_fsm.add_argument("path")

    sp_fsr = sub.add_parser("fs-rename")
    sp_fsr.add_argument("old_path")
    sp_fsr.add_argument("new_path")

    sp_fsd = sub.add_parser("fs-delete")
    sp_fsd.add_argument("path")
    sp_fsd.add_argument("--dir", action="store_true", dest="is_dir")

    sp_fsrt = sub.add_parser("fs-read-text")
    sp_fsrt.add_argument("path")

    sp_fswt = sub.add_parser("fs-write-text")
    sp_fswt.add_argument("path")
    sp_fswt.add_argument("local_file")

    sp_fsu = sub.add_parser("fs-upload")
    sp_fsu.add_argument("remote_dir")
    sp_fsu.add_argument("local_paths", nargs="+")

    sp_fsdl = sub.add_parser("fs-download")
    sp_fsdl.add_argument("remote_path")
    sp_fsdl.add_argument("local_dest")
    sp_fsdl.add_argument("--dir", action="store_true", dest="is_dir")

    sub.add_parser("backup-list")
    sub.add_parser("backup-config")

    sp_br = sub.add_parser("backup-restore")
    sp_br.add_argument("backup_id")

    sp_bd = sub.add_parser("backup-delete")
    sp_bd.add_argument("backup_id")

    args = p.parse_args()
    try:
        if args.cmd == "inspect":
            # Expand directories cleanly (1 level + recursive for game files)
            files = []
            for raw in args.paths:
                if os.path.isdir(raw):
                    for r, dirs, fns in os.walk(raw):
                        dirs[:] = [d for d in dirs if d not in SKIP_NAMES]
                        for fn in sorted(fns):
                            if fn.startswith("._"):
                                continue
                            if os.path.splitext(fn)[1].lower() in (".nsp", ".xci", ".nup", ".nsz", ".xcz"):
                                files.append(os.path.join(r, fn))
                else:
                    files.append(raw)
            res = [inspect_rom(fp, args.keys) for fp in files]
            emit({"ok": True, "items": res})
        elif args.cmd == "rename":
            info = inspect_rom(args.path, args.keys)
            rec = info.get("recommended_name")
            if not rec:
                raise RuntimeError("无法生成规范文件名")
            dst = os.path.join(os.path.dirname(os.path.abspath(args.path)), rec)
            if os.path.abspath(args.path) != dst:
                if os.path.exists(dst):
                    raise RuntimeError(f"目标文件已存在：{rec}")
                os.rename(args.path, dst)
            emit({"ok": True, "old_path": args.path, "new_path": dst, "new_name": rec})
        elif args.cmd == "split":
            split_container(args.path, args.out_dir, restore_cart_dist=args.restore_cart_dist, keys_path=args.keys)
        elif args.cmd == "normalize":
            normalize_rom(args.path, args.out_dir, keys_path=args.keys)
        elif args.cmd == "push":
            push_to_seedswap(args.paths, storage_mode=args.storage, force=args.force, keys_path=args.keys, ip=args.ip, port=args.port)
        elif args.cmd == "device-status":
            emit({"ok": True, **device_status(args.ip, args.port, args.keys)})
        elif args.cmd == "usb-probe":
            usb = probe_usb_devices()
            emit({"ok": True, "usb_devices": usb, "usb_mtp_ready": any(d["pid"] == "201d" for d in usb)})
        elif args.cmd == "home-list":
            emit({"ok": True, **fetch_switch_overview(args.ip, args.port)})
        elif args.cmd == "clean-nsp":
            emit({"ok": True, **clean_nsp_files(args.filenames, args.ip, args.port)})
        elif args.cmd == "upload-mod":
            upload_mod_folder(args.tid, args.local_dir, args.ip, args.port)
        elif args.cmd == "store-catalog":
            emit(store_catalog(args.ip, args.port, force_refresh=args.refresh, scan_sd=args.scan_sd))
        elif args.cmd == "store-preview":
            store_preview(args.pkg_name, args.ip, args.port)
        elif args.cmd == "store-install":
            store_install(args.pkg_name, args.ip, args.port, overwrite_configs=args.overwrite_configs)
        elif args.cmd == "store-uninstall":
            emit(store_uninstall(args.pkg_name, args.ip, args.port, nro_only=args.nro_only))
        elif args.cmd == "store-favorite":
            emit(store_toggle_favorite(args.pkg_name, on=(args.state == "on")))
        elif args.cmd == "store-clear-cache":
            emit(store_clear_cache())
        elif args.cmd == "fs-list":
            emit({"ok": True, **fs_list(args.path, args.ip, args.port)})
        elif args.cmd == "fs-mkdir":
            emit({"ok": True, **fs_mkdir(args.path, args.ip, args.port)})
        elif args.cmd == "fs-rename":
            emit({"ok": True, **fs_rename(args.old_path, args.new_path, args.ip, args.port)})
        elif args.cmd == "fs-delete":
            emit({"ok": True, **fs_delete(args.path, is_dir=args.is_dir, ip=args.ip, port=args.port)})
        elif args.cmd == "fs-read-text":
            emit({"ok": True, **fs_read_text(args.path, args.ip, args.port)})
        elif args.cmd == "fs-write-text":
            emit({"ok": True, **fs_write_text(args.path, args.local_file, args.ip, args.port)})
        elif args.cmd == "fs-upload":
            fs_upload(args.remote_dir, args.local_paths, args.ip, args.port)
        elif args.cmd == "fs-download":
            fs_download(args.remote_path, args.is_dir, args.local_dest, args.ip, args.port)
        elif args.cmd == "backup-list":
            emit({"ok": True, **backup_list()})
        elif args.cmd == "backup-config":
            backup_config(args.ip, args.port)
        elif args.cmd == "backup-restore":
            backup_restore(args.backup_id, args.ip, args.port)
        elif args.cmd == "backup-delete":
            emit({"ok": True, **backup_delete(args.backup_id)})
    except Exception as e:
        emit({"ok": False, "event": "error", "error": str(e)})
        sys.exit(1)


if __name__ == "__main__":
    main()
