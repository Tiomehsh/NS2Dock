//! Small in-memory FTPD and HTTP fixtures, bound only to random loopback ports.
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Server {
    fn start(handler: impl Fn(TcpStream) -> io::Result<()> + Send + 'static) -> Self {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::spawn(move || {
            for stream in server.incoming() {
                if flag.load(Ordering::Acquire) {
                    break;
                }
                let conn = stream.unwrap();
                conn.set_nodelay(true).unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                conn.set_write_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                if let Err(e) = handler(conn) {
                    assert!(
                        matches!(
                            e.kind(),
                            io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                        ),
                        "{e}"
                    );
                }
            }
        });
        Self {
            port,
            stop,
            thread: Some(thread),
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        if self.thread.take().unwrap().join().is_err() && !thread::panicking() {
            panic!("fixture server terminated unexpectedly");
        }
    }
}

pub struct Assets(Server);
impl Assets {
    pub fn new(files: BTreeMap<String, Vec<u8>>) -> Self {
        Self(Server::start(move |mut conn| {
            let mut request = String::new();
            let mut lines = BufReader::new(conn.try_clone()?);
            lines.read_line(&mut request)?;
            let path = request.split_whitespace().nth(1).unwrap_or_default();
            for line in lines.lines() {
                if line?.is_empty() {
                    break;
                }
            }
            let data = &files[path];
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            )?;
            conn.write_all(data)
        }))
    }
    pub fn url(&self, asset: &str) -> String {
        format!("http://{}:{}/{}", Ipv4Addr::LOCALHOST, self.0.port, asset)
    }
}

#[derive(Default)]
struct State {
    dirs: BTreeSet<String>,
    files: BTreeMap<String, Vec<u8>>,
    commands: Vec<String>,
    fail: String,
}
impl State {
    fn add_directory(&mut self, mut path: &str) {
        while !path.is_empty() {
            self.dirs.insert(path.into());
            path = path.rsplit_once('/').unwrap().0;
        }
    }
    fn put(&mut self, path: &str, bytes: Vec<u8>) {
        self.add_directory(path.rsplit_once('/').unwrap().0);
        self.files.insert(path.into(), bytes);
    }
    fn listing(&self, dir: &str) -> Vec<u8> {
        let base = format!("{}/", dir.trim_end_matches('/'));
        let mut data = String::new();
        let mut row = |path: &str, mode: char, size: usize| {
            if let Some(name) = path
                .strip_prefix(&base)
                .filter(|n| !n.contains('/') && !n.is_empty())
            {
                data.push_str(&format!(
                    "{mode}rw-r--r-- 1 ftp ftp {size} Jan 1 00:00 {name}\r\n"
                ));
            }
        };
        for dir in &self.dirs {
            row(dir, 'd', 0);
        }
        for (path, bytes) in &self.files {
            row(path, '-', bytes.len());
        }
        data.into_bytes()
    }
}

pub struct Card {
    server: Server,
    state: Arc<Mutex<State>>,
}

impl Card {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        state.lock().unwrap().dirs.insert("/".into());
        let shared = state.clone();
        let server = Server::start(move |conn| ftp(conn, &shared));
        Self { server, state }
    }
    pub fn port(&self) -> u16 {
        self.server.port
    }
    pub fn put(&self, path: &str, bytes: &[u8]) {
        self.state.lock().unwrap().put(path, bytes.into());
    }
    pub fn get(&self, path: &str) -> Vec<u8> {
        self.state.lock().unwrap().files[path].clone()
    }
    pub fn contains(&self, path: &str) -> bool {
        self.state.lock().unwrap().files.contains_key(path)
    }
    pub fn remove(&self, path: &str) {
        self.state.lock().unwrap().files.remove(path);
    }
    pub fn log(&self) -> Vec<String> {
        self.state.lock().unwrap().commands.clone()
    }
    pub fn writes(&self) -> usize {
        self.log().iter().filter(|s| s.starts_with("STOR ")).count()
    }
    pub fn fault(&self, command: &str) {
        self.state.lock().unwrap().fail = command.into();
    }
}

fn ftp(mut ctrl: TcpStream, shared: &Mutex<State>) -> io::Result<()> {
    let mut passive = None;
    let mut rename_from = String::new();
    let reader = BufReader::new(ctrl.try_clone()?);
    let mut reply = |s: &str| write!(ctrl, "{s}\r\n");
    reply("220 Mock FTPD")?;
    for line in reader.lines() {
        let line = line?;
        let (verb, path) = line.split_once(' ').unwrap_or((&line, ""));
        let mut sd = shared.lock().unwrap();
        sd.commands.push(line.clone());
        let fail = sd.fail == line;
        match verb {
            "USER" => reply("331 Password")?,
            "PASS" => reply("230 Ready")?,
            "TYPE" => reply("200 Binary")?,
            "CWD" if sd.dirs.contains(path) => reply("250 Ready")?,
            "MKD" if !sd.dirs.contains(path) => {
                sd.add_directory(path);
                reply("257 Created")?;
            }
            "RMD" if sd.dirs.contains(path) && sd.listing(path).is_empty() => {
                sd.dirs.remove(path);
                reply("250 Removed")?;
            }
            "DELE" if sd.files.contains_key(path) && !fail => {
                sd.files.remove(path);
                reply("250 Deleted")?;
            }
            "RNFR" if sd.files.contains_key(path) => {
                rename_from = path.into();
                reply("350 Ready")?;
            }
            "RNTO" => {
                let bytes = sd.files.remove(&rename_from).unwrap();
                sd.put(path, bytes);
                reply("250 Renamed")?;
            }
            "SIZE" if fail => reply("451 Temporary failure")?,
            "SIZE" if sd.files.contains_key(path) => {
                reply(&format!("213 {}", sd.files[path].len()))?
            }
            "PASV" => {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
                let addr = listener.local_addr()?;
                reply(&format!(
                    "227 PASV ({},{},{})",
                    addr.ip().to_string().replace('.', ","),
                    addr.port() / 256,
                    addr.port() % 256
                ))?;
                passive = Some(listener);
            }
            "LIST" | "STOR" | "RETR" => {
                let mut conn = passive.take().unwrap().accept()?.0;
                conn.set_read_timeout(Some(Duration::from_secs(10)))?;
                if fail
                    || (verb == "RETR" && !sd.files.contains_key(path))
                    || (verb == "LIST" && !sd.dirs.contains(path))
                {
                    reply("550 Not available")?;
                    continue;
                }
                reply("150 Opening data")?;
                match verb {
                    "LIST" => conn.write_all(&sd.listing(path))?,
                    "RETR" => {
                        let data = &sd.files[path];
                        let len = if sd.fail == format!("SHORT {path}") {
                            data.len().saturating_sub(1)
                        } else {
                            data.len()
                        };
                        conn.write_all(&data[..len])?;
                    }
                    _ => {
                        let mut bytes = Vec::new();
                        conn.read_to_end(&mut bytes)?;
                        sd.put(path, bytes);
                    }
                }
                drop(conn);
                reply("226 Done")?;
            }
            "QUIT" => {
                reply("221 Bye")?;
                break;
            }
            _ => reply("550 Not available")?,
        }
    }
    Ok(())
}
