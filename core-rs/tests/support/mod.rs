pub mod device;
mod packages;
mod snapshots;
mod store;

use serde_json::Value;
use std::{
    cell::RefCell,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;

pub struct Harness {
    _tmp: TempDir,
    pub root: PathBuf,
    pub bin: PathBuf,
    port: Option<u16>,
    records: RefCell<Vec<u8>>,
}
impl Harness {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let bin = env::var_os("NS2DOCK_TEST_CORE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_ns2dock-core")));
        Self {
            _tmp: tmp,
            root,
            bin: bin.canonicalize().unwrap(),
            port: None,
            records: RefCell::default(),
        }
    }
    pub fn with_card(card: &device::Card) -> Self {
        Self {
            port: Some(card.port()),
            ..Self::new()
        }
    }
    pub fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.root.join(name);
        assert!(path.starts_with(&self.root));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    pub fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.root.join(name)).unwrap()
    }
    fn cache(&self, name: &str, data: &Value) {
        self.write(
            &format!("Library/Caches/NS2RomTool/{name}.json"),
            &serde_json::to_vec(data).unwrap(),
        )
    }
    pub fn raw(&self, args: &[&str], expected: i32) -> String {
        let mut cmd = Command::new(&self.bin);
        cmd.env_clear()
            .env("HOME", &self.root)
            .env("TMPDIR", &self.root)
            .env("PATH", self.root.join("no-helpers"))
            // All HTTP fixtures are local. Never fetch a real catalog or
            // title database if a fixture is incomplete.
            .env("NO_PROXY", std::net::Ipv4Addr::LOCALHOST.to_string())
            .env(
                "ALL_PROXY",
                format!("http://{}:0", std::net::Ipv4Addr::LOCALHOST),
            )
            .current_dir(&self.root);
        if let Some(port) = self.port {
            cmd.args([
                "--ip",
                &std::net::Ipv4Addr::LOCALHOST.to_string(),
                "--port",
                &port.to_string(),
            ]);
        }
        let out = cmd.args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(expected), "args={args:?}\n{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
    pub fn events(&self, args: &[&str], status: i32) -> Vec<Value> {
        let stdout = self.raw(args, status);
        assert!(
            stdout.ends_with('\n'),
            "{args:?}: empty or unterminated response"
        );
        self.records
            .borrow_mut()
            .extend_from_slice(stdout.as_bytes());
        let events: Vec<Value> = stdout
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let last = events.last().unwrap();
        for e in &events {
            if let Some(pct) = e.get("pct") {
                assert!((0.0..=100.0).contains(&pct.as_f64().unwrap()));
            }
            for field in ["elapsed", "speed_mibs", "avg_mibs"] {
                if let Some(n) = e.get(field) {
                    assert!(n.as_f64().unwrap() >= 0.0);
                }
            }
        }
        if status != 0 {
            assert_eq!(last["ok"], false);
            assert_eq!(last["event"], "error");
            assert!(!events.iter().any(|e| e["event"] == "done"));
        } else if last.get("event").is_some() {
            assert_eq!(last["event"], "done", "{args:?}");
            assert_ne!(last["ok"], false);
        } else {
            assert_eq!(last["ok"], true, "{args:?}");
        }
        events
    }
    pub fn ok(&self, args: &[&str]) -> Value {
        self.events(args, 0).pop().unwrap()
    }
    pub fn error(&self, args: &[&str]) -> String {
        self.events(args, 1).pop().unwrap()["error"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    pub fn decode(&self, flag: Option<&str>) {
        let Some(bin) = env::var_os("NS2DOCK_TEST_DECODER") else {
            return;
        };
        let mut child = Command::new(Path::new(&bin))
            .args(flag)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let records = self.records.borrow();
        child.stdin.take().unwrap().write_all(&records).unwrap();
        assert!(child.wait().unwrap().success());
        println!(
            "{} Swift decoded records",
            records.iter().filter(|b| **b == b'\n').count()
        );
    }
}
