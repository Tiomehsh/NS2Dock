//! Run against the Cargo binary or the exact executable inside a signed app.
mod support;
use serde_json::json;
use std::{collections::BTreeSet, fs, os::unix::fs::symlink};
use support::{device::Card, Harness};

#[test]
fn standalone_and_swift_command_contract() {
    let mut h = Harness::new();
    if std::env::var_os("NS2DOCK_TEST_CORE").is_some() {
        let resources = h.bin.parent().unwrap();
        let mut files = fs::read_dir(resources)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                assert!(entry.file_type().unwrap().is_file());
                entry.file_name().into_string().unwrap()
            })
            .collect::<Vec<_>>();
        files.sort();
        assert_eq!(files, ["AppIcon.icns", "ns2dock-core", "store_zh_cn.json"]);
    }
    let cli = h.root.join("Standalone Engine/ns2dock-core");
    fs::create_dir(cli.parent().unwrap()).unwrap();
    fs::copy(&h.bin, &cli).unwrap();
    h.bin = cli;
    let regex = regex::Regex::new(r#"(?:args: |var args = )\["([\w-]+)""#).unwrap();
    let frontend: BTreeSet<_> = regex
        .captures_iter(include_str!("../../app/Sources/AppState.swift"))
        .map(|m| m[1].to_string())
        .collect();
    let help = h.raw(&["--help"], 0);
    let available: BTreeSet<_> = regex::Regex::new(r"(?m)^  ([a-z][a-z-]+)\b")
        .unwrap()
        .captures_iter(&help)
        .map(|m| m[1].to_string())
        .filter(|name| name != "help")
        .collect();
    assert_eq!(available, frontend);
    assert_eq!(frontend.len(), 32);
    let documented: BTreeSet<_> = include_str!("../PROTOCOL.md")
        .lines()
        .filter(|line| line.contains("| JSON |") || line.contains("| NDJSON |"))
        .map(|line| {
            line.split('`')
                .nth(1)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(documented, frontend);
    for cmd in frontend {
        assert!(h.raw(&[&cmd, "--help"], 0).contains("Usage:"));
    }
    h.raw(&["fs-upload", "/"], 2);
    h.raw(&["store-favorite", "demo", "maybe"], 2);
    h.raw(&["split", "in", "out", "--fat32", "--restore-cart-dist"], 2);
    assert_eq!(h.ok(&["device-status"])["keys_found"], false);
    for path in ["Standalone Engine/prod.keys", ".switch/prod.keys"] {
        h.write(path, b"# empty fixture\n");
        assert_eq!(
            h.ok(&["device-status"])["keys_path"],
            json!(h.root.join(path))
        );
    }
    h.write("custom test.keys", b"");
    let explicit = h.root.join("custom test.keys");
    assert_eq!(
        h.ok(&["--keys", explicit.to_str().unwrap(), "device-status"])["keys_path"],
        json!(explicit)
    );
    assert_eq!(
        h.ok(&["--keys", "missing", "device-status"])["keys_path"],
        json!(h.root.join(".switch/prod.keys"))
    );
    assert!(h.ok(&["usb-probe"])["usb_devices"].is_array());
    h.decode(None);
}

#[test]
fn filenames_and_noclobber() {
    let h = Harness::new();
    let original = "games/demo 游戏 [0100000000000800][v65536].NSZ";
    h.write(original, b"");
    h.write("games/中文.xcz", b"");
    h.write("games/._hidden.nsz", b"");
    let items = h.ok(&["inspect", "games"]);
    assert_eq!(items["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        items["items"][0]["recommended_name"],
        "Demo[0100000000000800][v65536].nsz"
    );
    assert_eq!(items["items"][1]["recommended_name"], "Game.xcz");
    assert_eq!(h.ok(&["inspect", "missing"])["items"][0]["status"], "error");
    let renamed = h.ok(&["rename", original]);
    let dest = h.root.join("games/Demo[0100000000000800][v65536].nsz");
    assert_eq!(renamed["new_path"], json!(dest));
    h.write(original, b"previous");
    h.error(&["rename", original]);
    assert_eq!(h.read(original), b"previous");
    assert_eq!(fs::read(dest).unwrap(), b"");
    h.decode(None);
}

#[test]
fn ftp_files_and_home() {
    let sd = Card::new();
    let h = Harness::with_card(&sd);
    let text = "测试\n".as_bytes();
    sd.put("/docs/A  B.txt", text);
    sd.put("/docs/sub/inside.txt", b"nested");
    sd.put("/text", text);
    assert_eq!(h.ok(&["device-status"])["ftp_ready"], true);
    let entries = h.ok(&["fs-list", "/docs"]);
    assert_eq!(entries["entries"][0]["path"], "/docs/sub");
    assert_eq!(entries["entries"][1]["name"], "A  B.txt");
    h.ok(&["fs-mkdir", "/folder"]);
    h.ok(&["fs-rename", "/text", "/renamed"]);
    assert_eq!(h.ok(&["fs-read-text", "/renamed"])["text"], "测试\n");
    h.write("source.txt", b"changed");
    h.ok(&["fs-write-text", "/renamed", "source.txt"]);
    assert_eq!(sd.get("/renamed"), b"changed");
    h.ok(&["fs-delete", "/renamed"]);
    assert!(!sd.contains("/renamed"));
    let before = sd.log();
    h.error(&["fs-delete", "/foo/..", "--dir"]);
    assert_eq!(sd.log(), before);
    h.write("folder/text", text);
    h.write("folder/.DS_Store", b"ignore");
    h.write("folder/._ignore", b"ignore");
    fs::create_dir(h.root.join("folder/empty")).unwrap();
    let uploaded = h.ok(&["fs-upload", "/nested", "folder", "source.txt"]);
    assert_eq!(uploaded["uploaded"], 2);
    assert_eq!(sd.get("/nested/folder/text"), text);
    assert_eq!(sd.get("/nested/source.txt"), b"changed");
    assert!(sd.log().iter().any(|cmd| cmd == "MKD /nested/folder/empty"));
    assert!(!sd
        .log()
        .iter()
        .any(|cmd| cmd.contains("._ignore") || cmd.contains(".DS_Store")));
    h.write("saved/file", b"previous");
    h.ok(&["fs-download", "/docs/A  B.txt", "saved/file"]);
    assert_eq!(h.read("saved/file"), text);
    h.ok(&["fs-download", "/docs", "saved", "--dir"]);
    assert_eq!(h.read("saved/docs/sub/inside.txt"), b"nested");
    h.ok(&["fs-download", "/", "saved", "--dir"]);
    assert_eq!(h.read("saved/sd_root/docs/A  B.txt"), text);
    sd.put("/short", b"truncated");
    sd.fault("SHORT /short");
    h.error(&["fs-download", "/short", "saved/file"]);
    assert_eq!(h.read("saved/file"), text);
    symlink(h.root.join("saved/file"), h.root.join("saved/link")).unwrap();
    h.error(&["fs-download", "/short", "saved/link"]);
    assert!(h.root.join("saved/link").is_symlink());
    assert_eq!(h.read("saved/file"), text);
    sd.fault("");
    assert_eq!(h.ok(&["fs-delete", "/docs", "--dir"])["deleted"], 4);
    assert!(!sd.contains("/docs/sub/inside.txt"));
    sd.put("/switch/seedswap/nsp/old.nsp", b"leftover");
    sd.put("/kaihen/contents/demo/file", text);
    sd.put("/kaihen/seedswap-sig-status.txt", text);
    let partial = h.ok(&["home-list"]);
    assert_eq!(partial["homes"], json!([]));
    assert_eq!(partial["nsp_leftovers"][0]["name"], "old.nsp");
    assert_eq!(partial["mod_tids"], json!(["demo"]));
    assert_eq!(partial["sig_status"], "测试");
    sd.put(
        "/switch/seedswap/home/demo.ini",
        format!(
            "name=Demo\nkey={}82\ncodeinfo=abc\ncontent=x\n",
            "0".repeat(24)
        )
        .as_bytes(),
    );
    let overview = h.ok(&["home-list"]);
    assert_eq!(overview["homes"][0]["dlc_count"], 1);
    assert_eq!(overview["homes"][0]["codeinfos"], json!(["abc"]));
    assert_eq!(
        h.ok(&["clean-nsp", "old.nsp", "../bad", "/", ".."])["deleted"],
        json!(["old.nsp"])
    );
    assert!(!sd
        .log()
        .iter()
        .any(|c| c.contains("bad") || c.starts_with("MLSD")));
    h.decode(None);
}

#[test]
fn mod_push_order_and_limits() {
    let sd = Card::new();
    let h = Harness::with_card(&sd);
    let tid = "0100000000000ABC";
    h.write("mod/item.bin", b"mod");
    h.write("mod/._ignore", b"");
    let first = h.ok(&["upload-mod", tid, "mod"]);
    assert_eq!(first["uploaded"], 1);
    assert_eq!(first["skipped_junk"], 1);
    let target = "/kaihen/contents/0100000000000abc/romfs/item.bin";
    assert_eq!(sd.get(target), b"mod");
    h.write(&format!("wrapped/{tid}/romfs/item.bin"), b"second");
    h.ok(&["upload-mod", tid, "wrapped"]);
    assert_eq!(sd.get(target), b"second");
    h.error(&["upload-mod", "invalid", "mod"]);
    h.write("mod/中文.bin", b"");
    h.error(&["upload-mod", tid, "mod"]);
    let games = ["1001][v1", "0800][v65536", "0000][v0"]
        .map(|s| format!("Demo 游戏 [010000000000{s}].nsz"));
    for file in &games {
        h.write(file, file.as_bytes());
    }
    let pushed = h.events(
        &[
            "push",
            "--storage",
            "ftp_nsp",
            &games[0],
            &games[1],
            &games[2],
        ],
        0,
    );
    assert_eq!(pushed.last().unwrap()["count"], 3);
    let files: Vec<_> = pushed
        .iter()
        .filter(|row| row["event"] == "file_done")
        .map(|r| r["file"].as_str().unwrap())
        .collect();
    assert_eq!(
        files,
        [
            "Demo[0100000000000000][v0].nsz",
            "Demo[0100000000000800][v65536].nsz",
            "Demo[0100000000001001][v1].nsz"
        ]
    );
    assert_eq!(
        sd.get(&format!("/switch/seedswap/nsp/{}", files[0])),
        games[2].as_bytes()
    );
    h.write("invalid.nup", b"invalid");
    let before = sd.log();
    h.error(&["push", "--storage", "ftp_nsp", "invalid.nup"]);
    fs::File::create(h.root.join("big.nsz"))
        .unwrap()
        .set_len(1 << 32)
        .unwrap();
    h.error(&["fs-upload", "/", "big.nsz"]);
    // Only use the loopback FTP server here. MTP limits are tested on
    // Queue::prepare without opening a USB session, even if a check regresses.
    assert!(h
        .error(&["push", "--storage", "ftp_nsp", &games[0], "big.nsz"])
        .contains("FAT32"));
    assert_eq!(sd.log(), before);
    h.decode(None);
}

#[test]
fn album_usb_argument_guards() {
    let h = Harness::new();
    h.raw(&["album-thumbs", "--cache-dir", "c"], 2);
    h.raw(
        &[
            "album-export",
            "--out-dir",
            "out",
            "--organize",
            "bad",
            "id",
        ],
        2,
    );
    h.error(&["album-fetch", "invalid-id", "out.jpg"]);
    h.decode(None);
}
