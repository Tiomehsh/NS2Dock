use super::{fallback, json, number, text, Cli, Result, Value};
use crate::ftp;
use std::{path::Path, sync::LazyLock};

struct File {
    path: String,
    lower: String,
    size: i64,
}
#[derive(Default)]
pub(super) struct Card {
    files: Vec<File>,
    kaihen: String,
    sphaira: String,
    pub plugins: String,
}
fn version(v: &str) -> &str {
    v.trim_start_matches(['v', 'V']).trim()
}
fn stem(p: &str) -> &str {
    Path::new(p)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
}
fn compact(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect()
}
fn state(a: &str, b: &str) -> &'static str {
    if version(a) == version(b) {
        "up_to_date"
    } else {
        "update_available"
    }
}
impl Card {
    pub fn read(cli: &Cli) -> Result<Self> {
        let mut f = ftp::connect(cli, 4)?;
        let mut card = Card::default();
        let mut dirs = vec![
            "/kaihen/plugins".to_string(),
            "/kaihen/lib".into(),
            "/switch".into(),
        ];
        while let Some(dir) = dirs.pop() {
            for e in ftp::optional_list(&mut f, &dir)? {
                let path = ftp::child(&dir, text(&e["name"]));
                if e["is_dir"] == true {
                    if dir == "/switch" {
                        dirs.push(path);
                    }
                } else {
                    card.files.push(File {
                        lower: path.to_lowercase(),
                        path,
                        size: number(&e["size"]),
                    });
                }
            }
        }
        if let Ok(data) = ftp::optional_read(&mut f, "/kaihen/system.json", 1048576) {
            if let Ok(v) = serde_json::from_slice::<Value>(&data) {
                card.kaihen = text(&v["version"]).trim().to_owned();
            }
        }
        if let Ok(data) = ftp::optional_read(&mut f, "/kaihen/plugin-status.txt", 1048576) {
            card.plugins = String::from_utf8_lossy(&data).trim().to_owned();
        }
        let sphaira = "/switch/sphaira/sphaira.nro";
        if card.files.iter().any(|item| item.lower == sphaira) {
            if let Ok(data) = ftp::read_limited(&mut f, sphaira, 64 * 1024 * 1024) {
                if let Some(m) =
                    regex::bytes::Regex::new(r"sphaira v([0-9]+\.[0-9]+\.[0-9]+)")?.captures(&data)
                {
                    card.sphaira = String::from_utf8_lossy(&m[1]).into_owned();
                }
            }
        }
        Ok(card)
    }
    pub fn connected(&self) -> bool {
        !self.files.is_empty() || !self.kaihen.is_empty()
    }
    fn locate<'a>(&'a self, p: &'a Value, receipt: &'a Value) -> (&'a str, &'a str, &'static str) {
        if self.files.is_empty() {
            return ("", "", "available");
        }
        let name = text(&p["name"]);
        let ver = text(&p["version"]);
        let missing = ("", "", "not_installed");
        if name == "kaihen" {
            return if self.kaihen.is_empty() {
                missing
            } else {
                (
                    "/kaihen/system.json",
                    &self.kaihen,
                    state(&self.kaihen, ver),
                )
            };
        }
        let find = |s: &str| self.files.iter().find(|f| f.lower == s.to_lowercase());
        if receipt["files"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| find(text(v)).is_some()))
        {
            let path = fallback(text(&receipt["nro_files"][0]), text(&receipt["files"][0]));
            let old = text(&receipt["version"]);
            let sha = text(&p["sha256"]);
            if !sha.is_empty() && sha.eq_ignore_ascii_case(text(&receipt["sha256"]))
                || !old.is_empty() && version(old) == version(ver)
            {
                return (path, fallback(old, ver), "up_to_date");
            }
            return (path, fallback(old, "已安装（旧版）"), "update_available");
        }
        let asset = text(&p["asset"]).trim().to_lowercase();
        let target = text(&p["target"]).to_lowercase();
        let own = !matches!(
            target.as_str(),
            "/" | "/switch" | "/kaihen" | "/kaihen/lib" | "/kaihen/bin" | "/kaihen/plugins"
        );
        let direct = !asset.is_empty()
            && ![".zip", ".gz", ".xz"]
                .iter()
                .any(|ext| asset.ends_with(ext));
        let sub = format!("/switch/{}", name.to_lowercase());
        let file = if direct {
            static SUFFIX: LazyLock<regex::Regex> =
                LazyLock::new(|| regex::Regex::new(r"[-_]?v?\d+\.\d+.*$").unwrap());
            let base = SUFFIX.replace(stem(&asset), "");
            [&target, "/switch", &sub]
                .iter()
                .find_map(|dir| find(&format!("{dir}/{asset}")))
                .or_else(|| {
                    self.files.iter().find(|f| {
                        f.lower.ends_with(".nro")
                            && ((own && f.lower.rsplit_once('/').unwrap().0 == target)
                                || (base.len() >= 3 && stem(&f.lower) == base))
                    })
                })
        } else {
            let plugin = compact(&name.to_lowercase().replace("-plugin", ""));
            self.files
                .iter()
                .find(|f| {
                    let dir = f.lower.rsplit_once('/').unwrap().0;
                    f.lower.ends_with(".nro") && (dir == sub || (own && dir == target))
                })
                .or_else(|| {
                    self.files.iter().find(|f| {
                        plugin.len() >= 4
                            && f.lower.starts_with("/kaihen/plugins/")
                            && f.lower.ends_with(".nso")
                            && compact(stem(&f.lower)) == plugin
                    })
                })
        };
        let Some(file) = file else { return missing };
        let size = number(&p["size"]);
        if direct && size > 0 {
            if file.size == size {
                (&file.path, ver, "up_to_date")
            } else {
                (&file.path, "已安装（版本不同）", "update_available")
            }
        } else if name == "sphaira" {
            (&file.path, "已安装", "installed_check")
        } else {
            (&file.path, "已安装", "up_to_date")
        }
    }
    pub fn annotate(&self, p: &mut Value, receipt: &Value) {
        let (path, mut ver, mut status) = self.locate(p, receipt);
        let installed = !path.is_empty();
        if installed && p["name"] == "sphaira" && !self.sphaira.is_empty() {
            ver = &self.sphaira;
            status = state(ver, text(&p["version"]));
        }
        let mut running = None;
        if installed {
            for file in receipt["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(text)
                .chain([path])
            {
                let file = file.to_lowercase();
                if file.starts_with("/kaihen/plugins/") && file.ends_with(".nso") {
                    let active = self
                        .plugins
                        .to_lowercase()
                        .contains(&format!("{}: running", stem(&file)));
                    running = Some(running.unwrap_or(false) || active);
                }
            }
        }
        let fields = json!({"installed":installed,"installed_version":ver,"sd_path":path,"state":status,"is_plugin":running.is_some(),"plugin_running":running});
        if let Value::Object(fields) = fields {
            p.as_object_mut().unwrap().extend(fields);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plugin_receipt_and_status() {
        let path = "/kaihen/plugins/test.nso";
        let card = Card {
            files: vec![File {
                path: path.into(),
                lower: path.into(),
                size: 7,
            }],
            plugins: "Test: running".into(),
            ..Default::default()
        };
        let mut item = json!({"name":"test-plugin","asset":"test.zip","version":"1","target":"/kaihen/plugins"});
        card.annotate(&mut item, &json!({"files":[path],"version":"v1"}));
        assert_eq!(item["plugin_running"], true);
        assert_eq!(item["state"], "up_to_date");
        card.annotate(&mut item, &json!({"files":[path],"version":"v0"}));
        assert_eq!(item["state"], "update_available");
    }
}
