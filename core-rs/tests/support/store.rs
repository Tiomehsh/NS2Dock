use super::{
    device::{Assets, Card},
    Harness,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Cursor, Write},
};
use zip::{write::SimpleFileOptions, ZipWriter};

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn catalog_actions_and_favorites() {
    let sd = Card::new();
    let h = Harness::with_card(&sd);
    h.cache("brewstore_catalog",&json!({"packages":[
        {"name":"kaihen","version":"20261201.1","asset":"os.zip","url":"https://example.invalid/kaihen"},
        {"name":"example","asset":"archive.zip","version":"2","download_url":"https://example.invalid/archive.zip"},
        {"name":"demo-plugin","asset":"plugin.zip","version":"1"},{"name":"seedswap"}
    ]}));
    h.cache(
        "store_receipts",
        &json!({"example":{"version":"1","files":["/switch/demo.nro"]}}),
    );
    sd.put("/switch/demo.nro", b"old");
    sd.put("/kaihen/plugins/demo.nso", b"plugin");
    sd.put("/kaihen/plugin-status.txt", b"Demo: running");
    h.ok(&["store-favorite", "example", "on"]);
    let catalog = h.ok(&["store-catalog"]);
    assert_eq!(catalog["items"][1]["is_favorite"], true);
    assert_eq!(catalog["items"][0]["installed"], false);
    for (version, state) in [
        ("20261201.1", "up_to_date"),
        ("20261120.1", "update_available"),
        ("", "not_installed"),
    ] {
        if version.is_empty() {
            sd.remove("/kaihen/system.json");
        } else {
            sd.put(
                "/kaihen/system.json",
                json!({"version":version}).to_string().as_bytes(),
            );
        }
        let list = h.ok(&["store-catalog", "--scan-sd"]);
        assert_eq!(list["items"][0]["state"], state);
        assert_eq!(list["items"][0]["installed_version"], version);
        assert_eq!(list["items"][1]["state"], "update_available");
        assert_eq!(list["items"][2]["plugin_running"], true);
    }
    h.ok(&["store-favorite", "example", "off"]);
    assert_eq!(
        h.read("Library/Caches/NS2RomTool/store_favorites.json"),
        b"[]"
    );
    assert_eq!(sd.writes(), 0);
    h.decode(Some("--check-store-cards"));
}

#[test]
fn previews_rollback_install_and_uninstall() {
    let sd = Card::new();
    let mut h = Harness::with_card(&sd);
    let mut nro = vec![0; 4116];
    nro[16..20].copy_from_slice(b"NRO0");
    let bundle = archive(&[
        ("release/app.nro", &nro),
        ("release/opts.ini", b"new"),
        ("release/empty.bin", b""),
        ("release/../wrong", b"wrong"),
        ("release/._junk", b"junk"),
        ("release/skip.txt", b"ignore"),
        ("other/app.nro", b"other"),
    ]);
    let sphaira = archive(&[("switch/sphaira/sphaira.nro", &nro)]);
    let files = BTreeMap::from([
        ("/demo.zip".into(), bundle),
        ("/sphaira.zip".into(), sphaira),
        ("/app.nro".into(), nro.clone()),
        ("/broken.zip".into(), b"broken".to_vec()),
        ("/bad.nro".into(), b"bad".to_vec()),
    ]);
    let http = Assets::new(files.clone());
    let mut pkgs = vec![];
    for (path, bytes) in &files {
        let asset = path.trim_start_matches('/');
        let name = asset.split('.').next().unwrap();
        let mut pkg = json!({"name":name,"title":name,"asset":asset,"version":"v2","size":bytes.len(),
            "download_url":http.url(asset),"sha256":hash(bytes)});
        if name == "demo" {
            pkg["stripPrefix"] = json!("release/");
            pkg["extractOnly"] = json!(["app.nro", "opts.ini", "empty.bin"]);
            let mut shared = pkg.clone();
            shared["name"] = json!("shared");
            shared["target"] = json!("sdmc:/switch");
            shared["extractOnly"] = json!(["app.nro"]);
            pkgs.push(shared);
            let mut corrupt = pkg.clone();
            corrupt["name"] = json!("corrupt");
            corrupt["sha256"] = json!("0".repeat(64));
            pkgs.push(corrupt);
        }
        pkgs.push(pkg);
    }
    pkgs.push(json!({"name":"kaihen","title":"component","system":true}));
    h.cache("brewstore_catalog", &json!({"packages":pkgs}));
    let app = "/switch/demo/app.nro";
    let cfg = "/switch/demo/opts.ini";
    sd.put(app, b"old version");
    sd.put(cfg, b"user settings");
    let preview = h.ok(&["store-preview", "demo"]);
    assert_eq!(preview["from_cache"], false);
    assert_eq!(preview["files"].as_array().unwrap().len(), 3);
    for (i, action) in ["replace", "protect", "add"].iter().enumerate() {
        assert_eq!(preview["files"][i]["action"], *action);
    }
    assert_eq!(h.ok(&["store-preview", "demo"])["from_cache"], true);
    h.port = None;
    let offline = h.ok(&["store-preview", "demo"]);
    assert_eq!(offline["ftp_connected"], false);
    assert_eq!(offline["add_count"], 3);
    h.port = Some(sd.port());
    assert_eq!(
        h.ok(&["store-preview", "app"])["files"][0]["path"],
        "/switch/app/app.nro"
    );
    for invalid in ["bad", "broken", "corrupt"] {
        let error = h.error(&["store-preview", invalid]);
        if invalid == "corrupt" {
            assert!(error.contains("SHA-256"));
        }
    }
    assert!(!h
        .root
        .join("Library/Caches/NS2RomTool/store_downloads/corrupt/demo.zip")
        .exists());
    h.error(&["store-install", "kaihen"]);
    h.error(&["store-uninstall", "sphaira"]);
    let receipt = h.root.join("Library/Caches/NS2RomTool/store_receipts.json");
    for failure in [format!("SIZE {cfg}"), format!("RETR {app}")] {
        sd.fault(&failure);
        h.error(&["store-install", "demo"]);
        assert_eq!(sd.writes(), 0);
        assert!(!receipt.exists());
    }
    sd.fault(&format!("STOR {cfg}"));
    h.error(&["store-install", "demo", "--overwrite-configs"]);
    assert_eq!(sd.get(app), nro);
    assert!(!receipt.exists());
    sd.fault("");
    let rollback = h.ok(&["backup-list"])["rollbacks"][0].clone();
    let first = rollback["id"].as_str().unwrap();
    h.ok(&["backup-restore", first]);
    assert_eq!(sd.get(app), b"old version");
    assert_eq!(sd.get(cfg), b"user settings");
    h.ok(&["backup-delete", first]);
    let installed = h.ok(&["store-install", "demo"]);
    assert_eq!(installed["protected_skipped"], 1);
    assert_eq!(sd.get(app), nro);
    assert_eq!(sd.get(cfg), b"user settings");
    let old = installed["rollback_id"].as_str().unwrap();
    assert!(old.starts_with("rb_demo_"));
    let snapshot = h
        .root
        .join("Library/Application Support/NS2RomTool/backups/rollbacks")
        .join(old);
    assert_eq!(
        std::fs::read(snapshot.join("files/switch/demo/app.nro")).unwrap(),
        b"old version"
    );
    h.ok(&["backup-restore", old]);
    assert_eq!(sd.get(app), b"old version");
    let replaced = h.ok(&["store-install", "demo", "--overwrite-configs"]);
    assert_eq!(sd.get(cfg), b"new");
    h.ok(&["backup-restore", replaced["rollback_id"].as_str().unwrap()]);
    assert_eq!(sd.get(cfg), b"user settings");
    for _ in 0..4 {
        h.ok(&["store-install", "demo"]);
    }
    assert_eq!(
        h.ok(&["backup-list"])["rollbacks"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    h.ok(&["store-uninstall", "demo", "--nro-only"]);
    assert!(!sd.contains(app));
    assert_eq!(sd.get(cfg), b"user settings");
    h.ok(&["store-uninstall", "demo"]);
    assert!(!sd.contains(cfg));
    sd.put("/switch/app.nro", &nro);
    sd.put("/switch/keep.nro", b"other app");
    assert_eq!(
        h.ok(&["store-uninstall", "shared"])["deleted"],
        json!(["/switch/app.nro"])
    );
    assert_eq!(sd.get("/switch/keep.nro"), b"other app");
    sd.put("/config/sphaira/config.ini", b"replace_hbmenu = 1\n");
    assert_eq!(
        h.ok(&["store-preview", "sphaira"])["files"][1]["path"],
        "/hbmenu.nro"
    );
    sd.remove("/config/sphaira/config.ini");
    assert_eq!(
        h.ok(&["store-preview", "sphaira"])["files"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    sd.put("/hbmenu.nro", b"sphaira v1.0.0");
    h.ok(&["store-install", "sphaira"]);
    for file in ["/hbmenu.nro", "/switch/sphaira/sphaira.nro"] {
        assert_eq!(sd.get(file), nro);
    }
    let mut release = json!({"tag_name":"v1","assets":[{"name":"seedswap.nro","size":nro.len(),
        "browser_download_url":http.url("app.nro"),"digest":format!("sha256:{}",hash(&nro))}]});
    h.cache("seedswap_release", &release);
    assert_eq!(h.ok(&["store-preview", "seedswap"])["from_cache"], false);
    assert_eq!(h.ok(&["store-preview", "seedswap"])["from_cache"], true);
    release["assets"][0]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    h.cache("seedswap_release", &release);
    assert!(h.error(&["store-preview", "seedswap"]).contains("SHA-256"));
    let cleared = h.ok(&["store-clear-cache"]);
    assert!(cleared["freed_bytes"].as_u64().unwrap() > 0);
    assert!(!h
        .root
        .join("Library/Caches/NS2RomTool/store_downloads")
        .exists());
    let saved: Value = serde_json::from_slice(&std::fs::read(receipt).unwrap()).unwrap();
    assert_eq!(saved["sphaira"]["version"], "v2");
    h.decode(None);
}
