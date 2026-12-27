use super::{device::Card, Harness};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::symlink, path::Path};

#[test]
fn config_round_trip_and_tamper_checks() {
    let sd = Card::new();
    let h = Harness::with_card(&sd);
    sd.put("/kaihen/system.json", b"{}");
    sd.put("/kaihen/exclude.bin", b"not config");
    assert_eq!(h.ok(&["backup-list"])["configs"], json!([]));
    let partial = h.ok(&["backup-config"]);
    assert_eq!(partial["written"], 1);
    h.ok(&["backup-delete", partial["id"].as_str().unwrap()]);
    sd.put("/config/sub/test", b"stored");
    sd.put("/config/sub/._ignore", b"metadata");
    let created = h.ok(&["backup-config"]);
    assert_eq!(created["written"], 2);
    let id = created["id"].as_str().unwrap();
    let list = h.ok(&["backup-list"]);
    assert_eq!(list["configs"][0]["id"], id);
    let base = Path::new(list["backup_root"].as_str().unwrap());
    assert!(base.starts_with(&h.root));
    let dir = base.join("configs").join(id);
    let path = dir.join("manifest.json");
    let bytes = fs::read(&path).unwrap();
    let manifest: Value = serde_json::from_slice(&bytes).unwrap();
    for item in manifest["files"].as_array().unwrap() {
        let file = sd.get(item["remote_path"].as_str().unwrap());
        assert_eq!(item["sha256"], hex::encode(Sha256::digest(&file)));
        assert_eq!(
            fs::read(dir.join(item["rel_path"].as_str().unwrap())).unwrap(),
            file
        );
    }
    sd.put("/config/sub/test", b"changed");
    h.ok(&["backup-restore", id]);
    assert_eq!(sd.get("/config/sub/test"), b"stored");
    let before = sd.log();
    let last = dir.join(manifest["files"][1]["rel_path"].as_str().unwrap());
    let saved = fs::read(&last).unwrap();
    fs::write(&last, vec![b'x'; saved.len()]).unwrap();
    assert!(h.error(&["backup-restore", id]).contains("SHA-256"));
    fs::write(&last, &saved).unwrap();
    for (field, value) in [
        ("sha256", json!("")),
        ("rel_path", json!("../outside")),
        ("remote_path", json!("/config/../bad")),
        ("size", json!(1u64 << 32)),
    ] {
        let mut damaged = manifest.clone();
        damaged["files"][1][field] = value;
        fs::write(&path, serde_json::to_vec(&damaged).unwrap()).unwrap();
        h.error(&["backup-restore", id]);
    }
    fs::write(&path, bytes).unwrap();
    fs::remove_file(&last).unwrap();
    h.write("other", &saved);
    symlink(h.root.join("other"), &last).unwrap();
    h.error(&["backup-restore", id]);
    h.error(&["backup-delete", "../escape"]);
    assert_eq!(sd.log(), before, "invalid snapshots must never reach FTP");
    h.ok(&["backup-delete", id]);
    assert!(!dir.exists());
    assert_eq!(h.read("other"), saved);
    assert_eq!(h.ok(&["backup-list"])["configs"], json!([]));
    h.decode(None);
}
