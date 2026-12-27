pub mod home;
pub mod transfer;
use crate::{
    cli::{Cli, Command::*},
    config, probe,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::Read,
    net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs},
    time::Duration,
};
use suppaftp::{
    types::{FileType, FtpError},
    FtpStream,
};

pub(crate) fn connect(cli: &Cli, seconds: u64) -> Result<FtpStream> {
    ensure!(!cli.ip.is_empty(), "未设置主机地址");
    let timeout = Duration::from_secs(seconds);
    let addr = (cli.ip.as_str(), cli.port)
        .to_socket_addrs()?
        .next()
        .context("无效的主机地址")?;
    connect_to(addr, timeout)
}

fn connect_to(addr: SocketAddr, timeout: Duration) -> Result<FtpStream> {
    let open = move |addr| {
        let socket = TcpStream::connect_timeout(&addr, timeout)?;
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        Ok::<_, std::io::Error>(socket)
    };
    let mut f = FtpStream::connect_with_stream(open(addr)?)?
        .passive_stream_builder(move |addr| open(addr).map_err(FtpError::ConnectionError));
    f.set_passive_nat_workaround(true);
    f.login("anonymous", "anonymous@")?;
    f.transfer_type(FileType::Binary)?;
    Ok(f)
}
pub fn status(cli: &Cli) -> Value {
    let mut v = probe();
    let keys = config::keys(cli);
    let ftp = connect(cli, 2).ok();
    v["keys_found"] = json!(keys.is_some());
    v["keys_path"] = json!(keys.unwrap_or_default());
    v["ftp_ip"] = json!(cli.ip);
    v["ftp_port"] = json!(cli.port);
    v["ftp_ready"] = json!(ftp.is_some());
    v["ftp_welcome"] = json!(ftp
        .as_ref()
        .and_then(|f| f.get_welcome_msg())
        .unwrap_or("")
        .trim());
    if let Some(mut f) = ftp {
        let _ = f.quit();
    }
    v
}
pub fn normalize(path: &str) -> Result<String> {
    ensure!(!path.contains(['\r', '\n', '\0', '\\']), "无效的文件路径");
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

fn entry(line: &str) -> Option<Value> {
    let mut rest = line.trim_start();
    let mut fields = vec![];
    for _ in 0..8 {
        let (part, tail) = rest.split_at(rest.find(char::is_whitespace)?);
        fields.push(part);
        rest = tail.trim_start()
    }
    if matches!(rest, "." | ".." | "")
        || rest.contains(['/', '\\', '\r', '\n', '\0'])
        || !fields[0].starts_with(['d', '-'])
    {
        return None;
    }
    Some(
        json!({"name":rest,"size":fields[4].parse::<u64>().unwrap_or(0),"is_dir":fields[0].starts_with('d')}),
    )
}
pub(crate) fn list(f: &mut FtpStream, path: &str) -> Result<Vec<Value>> {
    Ok(f.list(Some(path))?
        .iter()
        .filter_map(|s| entry(s))
        .collect())
}

// suppaftp 7.1 keeps the data channel marked open when an optional LIST or
// RETR receives 550 before 150. Start a clean session for subsequent reads.
// No write or delete operation is ever retried.
fn optional_transfer<T: Default>(
    f: &mut FtpStream,
    read: impl FnOnce(&mut FtpStream) -> Result<T>,
) -> Result<T> {
    match read(f) {
        Err(e)
            if matches!(e.downcast_ref::<FtpError>(),
                Some(FtpError::UnexpectedResponse(r)) if r.status == suppaftp::Status::FileUnavailable
            ) =>
        {
            let socket = f.get_ref();
            let addr = socket.peer_addr()?;
            let timeout = socket.read_timeout()?.context("FTP 连接缺少超时设置")?;
            let _ = socket.shutdown(Shutdown::Both);
            *f = connect_to(addr, timeout)?;
            Ok(T::default())
        }
        result => result,
    }
}

pub(crate) fn optional_list(f: &mut FtpStream, path: &str) -> Result<Vec<Value>> {
    optional_transfer(f, |f| list(f, path))
}

pub(crate) fn optional_read(f: &mut FtpStream, path: &str, limit: u64) -> Result<Vec<u8>> {
    optional_transfer(f, |f| read_limited(f, path, limit))
}
pub(crate) fn child(parent: &str, name: &str) -> String {
    format!("{}/{name}", parent.trim_end_matches('/'))
}

/// Absence is expected during a fresh install. Transport errors must never be
/// mistaken for permission to overwrite a file without a rollback snapshot.
pub(crate) fn optional_size(f: &mut FtpStream, path: &str) -> Result<Option<u64>> {
    match f.size(path) {
        Ok(size) => Ok(Some(size as u64)),
        Err(FtpError::UnexpectedResponse(r)) if r.status == suppaftp::Status::FileUnavailable => {
            Ok(None)
        }
        Err(e) => Err(e).with_context(|| format!("无法查询文件大小：{path}")),
    }
}
fn delete(f: &mut FtpStream, path: &str, dir: bool, depth: u32) -> Result<u64> {
    ensure!(depth < 128 && path != "/", "禁止删除 SD 卡根目录或目录过深");
    let mut count = 1;
    if dir {
        for item in list(f, path)? {
            count += delete(
                f,
                &child(path, item["name"].as_str().unwrap()),
                item["is_dir"] == true,
                depth + 1,
            )?;
        }
        f.rmdir(path)?;
    } else {
        f.rm(path)?;
    }
    Ok(count)
}
pub fn execute(cli: &Cli) -> Result<Value> {
    let session = || connect(cli, 15);
    match &cli.command {
        FsList { path } => {
            let path = normalize(path)?;
            let mut f = session()?;
            f.cwd(&path)?;
            let mut entries = list(&mut f, &path)?;
            for item in &mut entries {
                item["path"] = json!(child(&path, item["name"].as_str().unwrap()));
            }
            entries.sort_by_cached_key(|e| {
                (
                    e["is_dir"] != true,
                    e["name"].as_str().unwrap().to_lowercase(),
                )
            });
            Ok(json!({"ok":true,"path":path,"entries":entries}))
        }
        FsMkdir { path } => {
            let path = normalize(path)?;
            ensure!(path != "/", "不能创建根目录");
            session()?.mkdir(&path)?;
            Ok(json!({"ok":true,"path":path}))
        }
        FsRename { old_path, new_path } => {
            let src = normalize(old_path)?;
            let dst = normalize(new_path)?;
            ensure!(src != "/" && dst != "/", "不能重命名根目录");
            if src != dst {
                session()?.rename(&src, &dst)?;
            }
            Ok(json!({"ok":true,"old_path":src,"new_path":dst}))
        }
        FsDelete { path, dir } => {
            let path = normalize(path)?;
            ensure!(path != "/", "禁止删除 SD 卡根目录");
            let n = delete(&mut session()?, &path, *dir, 0)?;
            Ok(json!({"ok":true,"path":path,"deleted":n}))
        }
        FsReadText { path } => {
            let path = normalize(path)?;
            let mut f = session()?;
            let mut stream = f.retr_as_stream(&path)?;
            let mut bytes = Vec::new();
            (&mut stream).take(524289).read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= 524288, "文件超过 512 KiB，无法在线编辑");
            f.finalize_retr_stream(stream)?;
            Ok(
                json!({"ok":true,"path":path,"size":bytes.len(),"text":String::from_utf8_lossy(&bytes)}),
            )
        }
        FsWriteText { path, local_file } => {
            let path = normalize(path)?;
            ensure!(path != "/", "无效的文件路径");
            let file = File::open(local_file)?;
            let size = file.metadata()?.len();
            ensure!(size < 1 << 32, "FAT32 卡无法写入");
            ensure!(
                session()?.put_file(&path, &mut file.take(size))? == size,
                "写入长度不符"
            );
            Ok(json!({"ok":true,"path":path,"size":size}))
        }
        _ => unreachable!(),
    }
}
pub(crate) fn ensure_dir(f: &mut FtpStream, dir: &str) -> Result<()> {
    let mut cur = String::new();
    for name in dir.split('/').filter(|s| !s.is_empty()) {
        cur = child(&cur, name);
        if f.mkdir(&cur).is_err() {
            f.cwd(&cur)?;
        }
    }
    Ok(())
}
pub(crate) fn read_limited(f: &mut FtpStream, path: &str, limit: u64) -> Result<Vec<u8>> {
    let mut stream = f.retr_as_stream(path)?;
    let mut buf = vec![];
    (&mut stream).take(limit + 1).read_to_end(&mut buf)?;
    ensure!(buf.len() as u64 <= limit, "文件过大：{path}");
    f.finalize_retr_stream(stream)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        assert_eq!(normalize("///a/b/../..").unwrap(), "/");
        assert!(normalize("a\r\n").is_err());
    }
    #[test]
    fn listing() {
        assert_eq!(
            entry("-rw-r--r-- 1 user group 42 Jan 1 00:00 A  B.txt").unwrap()["name"],
            "A  B.txt"
        );
        assert!(entry("drwxrwxrwx 1 user group 0 Jan 1 00:00 ..").is_none());
    }
}
