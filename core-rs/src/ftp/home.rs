use super::{child, connect, optional_list, read_limited, Cli, FtpStream};
use anyhow::Result;
use serde_json::{json, Value};

const NSP: &str = "/switch/seedswap/nsp";
const HOME: &str = "/switch/seedswap/home";

fn parse_ini(text: &str, name: &str) -> Value {
    let mut info = json!({});
    let mut keys = vec![];
    let mut codes = vec![];
    let mut dlc = 0;
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        match k {
            "key" => {
                keys.push(v);
                if v.get(24..26) == Some("82") {
                    dlc += 1;
                }
            }
            "codeinfo" => codes.push(v),
            "content" => {}
            _ => info[k] = json!(v),
        }
    }
    info["keys"] = json!(keys);
    info["codeinfos"] = json!(codes);
    info["dlc_count"] = json!(dlc);
    info["ini_file"] = json!(name);
    info
}
fn leftovers(f: &mut FtpStream) -> Result<Vec<Value>> {
    let mut files = optional_list(f, NSP)?;
    files.retain(|item| item["is_dir"] == false);
    Ok(files)
}
pub fn overview(cli: &Cli) -> Result<Value> {
    let mut f = connect(cli, 6)?;
    let mut homes = vec![];
    for item in optional_list(&mut f, HOME)? {
        let name = item["name"].as_str().unwrap();
        if item["is_dir"] == false && name.ends_with(".ini") {
            let data = read_limited(&mut f, &child(HOME, name), 10 * 1024 * 1024)?;
            homes.push(parse_ini(&String::from_utf8_lossy(&data), name));
        }
    }
    homes.sort_by_cached_key(|v| v["name"].as_str().unwrap_or("").to_lowercase());
    let files = leftovers(&mut f)?;
    let mut mods: Vec<_> = optional_list(&mut f, "/kaihen/contents")?
        .into_iter()
        .filter(|v| v["is_dir"] == true)
        .map(|v| v["name"].as_str().unwrap().to_owned())
        .collect();
    mods.sort();
    let sig = read_limited(&mut f, "/kaihen/seedswap-sig-status.txt", 524288).unwrap_or_default();
    Ok(
        json!({"ok":true,"homes":homes,"nsp_leftovers":files,"mod_tids":mods,"sig_status":String::from_utf8_lossy(&sig).trim()}),
    )
}
pub fn clean(cli: &Cli, names: &[String]) -> Result<Value> {
    let mut f = connect(cli, 6)?;
    let mut deleted = vec![];
    for name in names {
        if matches!(name.as_str(), "" | "." | "..") || name.contains(['/', '\\', '\r', '\n', '\0'])
        {
            continue;
        }
        f.rm(child(NSP, name))?;
        deleted.push(name);
    }
    Ok(json!({"ok":true,"deleted":deleted,"remaining":leftovers(&mut f)?}))
}
