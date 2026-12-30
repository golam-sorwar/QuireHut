//! Usage: ff-harness [--token-stdin] <dist> <state folder> <port> [installed worker].
//! Only the test driver can queue dialog answers through `/shell`.
mod request;

use ff_broker::{Broker, Event, Places, Reply, Shell};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Bridge {
    answers: Mutex<VecDeque<Vec<PathBuf>>>,
    events: Mutex<Vec<Value>>,
    wake: Condvar,
    log: Mutex<Vec<String>>,
    /// Width and height of the plain picture on the clipboard.
    clip: Mutex<Option<(u32, u32)>>,
    /// Last picture written to the clipboard (w, h, RGBA bytes).
    copied_picture: Mutex<Option<(u32, u32, Vec<u8>)>>,
}
impl Bridge {
    fn next(&self) -> Vec<PathBuf> {
        self.answers.lock().unwrap().pop_front().unwrap_or_default()
    }
}
impl Shell for Bridge {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.next()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.next().into_iter().next()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.next().into_iter().next()
    }
    fn open(&self, p: &Path) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("open {}", p.display()));
        Ok(())
    }
    fn reveal(&self, p: &Path) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("reveal {}", p.display()));
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("visit {}", ff_broker::WEBSITE));
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h) = (*self.clip.lock().unwrap())?;
        Some((w, h, [40, 120, 200, 255].repeat((w * h) as usize)))
    }
    fn copy_picture(&self, w: u32, h: u32, px: Vec<u8>) -> std::io::Result<()> {
        let line = format!("picture {w} {h} {:?}", &px[..4]);
        self.log.lock().unwrap().push(line);
        *self.copied_picture.lock().unwrap() = Some((w, h, px));
        Ok(())
    }
    fn copy_file(&self, p: &Path) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("file {}", p.display()));
        Ok(())
    }
    fn emit(&self, e: Event) {
        self.events.lock().unwrap().push(serde_json::to_value(e).unwrap());
        self.wake.notify_all();
    }
}
/// The desktop window's policy, with this server in place of the native bridge.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self'; font-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'";
struct Answer(u16, &'static str, Vec<u8>);
fn js(v: Value, code: u16) -> Answer {
    Answer(code, "application/json", v.to_string().into_bytes())
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let token = if args.next_if(|s| s == "--token-stdin").is_some() {
        let Some(token) = request::read_token(std::io::stdin().lock()) else {
            eprintln!("Invalid harness token.");
            std::process::exit(1);
        };
        Some(token)
    } else {
        None
    };
    let (Some(dist), Some(state), Some(port)) = (
        args.next(),
        args.next(),
        args.next().and_then(|s| s.parse::<u16>().ok()),
    ) else {
        eprintln!("Usage: ff-harness [--token-stdin] <dist> <state folder> <port> [installed worker]");
        std::process::exit(1);
    };
    let (dist, state) = (PathBuf::from(dist), PathBuf::from(state));
    let worker = args.next().map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_exe()
            .unwrap()
            .with_file_name(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX))
    });
    let shell = Arc::new(Bridge::default());
    let b = Broker::new(
        shell.clone(),
        Places {
            worker,
            config: state.join("config"),
            cache: state.join("cache"),
            version: env!("CARGO_PKG_VERSION").into(),
        },
    )
    .unwrap();
    // Workflows must not depend on what is open on the computer that runs them.
    if let Ok(names) = std::env::var("FF_PROGRAMS") {
        ff_broker::pretend_programs(&names.split(',').filter(|name| !name.is_empty()).collect::<Vec<_>>());
    }
    let server = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).unwrap();
    let port = server.local_addr().unwrap().port();
    println!("ready");
    // One thread and one request per connection: slow calls and event polling never hold up another request.
    for c in server.incoming().flatten() {
        let (b, shell, dist, token) = (b.clone(), shell.clone(), dist.clone(), token.clone());
        std::thread::spawn(move || serve(c, &b, &shell, &dist, port, token.as_deref()));
    }
}

/// Parts of a video or sound file, as the application hands them to its web view.
fn play(mut c: TcpStream, b: &Broker, handle: &str, range: Option<&str>) -> Option<()> {
    let part = b.preview(handle, range, false)?;
    let (from, to) = part.range?;
    write!(
        c,
        "HTTP/1.1 206 Part\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        part.mime,
        part.size,
        part.data.len()
    )
    .ok()?;
    c.write_all(&part.data).ok()
}

fn serve(c: TcpStream, b: &Broker, shell: &Bridge, dist: &Path, port: u16, token: Option<&str>) -> Option<()> {
    c.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut r = BufReader::new(c.try_clone().ok()?);
    let Some(req) = request::read(&mut r, port, token) else {
        return reply(c, js(json!({"code":"invalidRequest"}), 403));
    };
    if let Some(handle) = req.path.strip_prefix("/ffmedia/") {
        return play(c, b, handle, req.range.as_deref());
    }
    let mut body = vec![0; req.length];
    r.read_exact(&mut body).ok()?;
    let result = match req.take {
        // Pieces are bytes, not text.
        Some(ask) => match b.take(&ask, &body) {
            Ok(v) => js(v, 200),
            Err(e) => js(serde_json::to_value(e).unwrap(), 400),
        },
        None => answer(b, shell, dist, &req.path, &String::from_utf8(body).ok()?),
    };
    reply(c, result)
}

fn reply(mut c: TcpStream, Answer(code, kind, data): Answer) -> Option<()> {
    write!(
        c,
        "HTTP/1.1 {code} Reply\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {CSP}; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",
        data.len()
    )
    .ok()?;
    c.write_all(&data).ok()
}

fn answer(b: &Broker, shell: &Bridge, dist: &Path, url: &str, body: &str) -> Answer {
    match url {
        "/call" => match serde_json::from_str(body) {
            Err(e) => js(json!({"code":"invalidRequest","detail":e.to_string()}), 400),
            // The browser harness must never dispatch a real uninstall request.
            Ok(ff_broker::Command::CareAppRemove { .. }) => {
                js(json!({"code":"invalidRequest","detail":"desktop only"}), 400)
            }
            Ok(c) => match b.run(c) {
                Ok(Reply::Json(v)) => js(v, 200),
                Ok(Reply::Pixels(p)) => Answer(200, "application/octet-stream", p),
                Err(e) => js(serde_json::to_value(e).unwrap(), 400),
            },
        },
        "/events" => {
            let from: usize = body.parse().unwrap_or(0);
            let g = shell.events.lock().unwrap();
            let (g, _) = shell
                .wake
                .wait_timeout_while(g, Duration::from_secs(10), |e| e.len() <= from)
                .unwrap();
            js(json!(g.get(from..).unwrap_or(&[])), 200)
        }
        "/shell" | "/drop" | "/open" => {
            let Ok(paths) = serde_json::from_str(body) else {
                return js(Value::Null, 400);
            };
            match url {
                "/shell" => shell.answers.lock().unwrap().push_back(paths),
                "/drop" => b.dropped(paths),
                _ => b.opened(paths),
            }
            js(Value::Null, 200)
        }
        "/quick-note" if body == "null" => {
            shell.emit(Event::QuickNote);
            js(Value::Null, 200)
        }
        "/clip" => {
            let Ok(clip) = serde_json::from_str(body) else {
                return js(Value::Null, 400);
            };
            *shell.clip.lock().unwrap() = clip;
            js(Value::Null, 200)
        }
        "/log" => js(json!(*shell.log.lock().unwrap()), 200),
        "/copied-picture" => {
            if let Some((w, h, ref px)) = *shell.copied_picture.lock().unwrap() {
                let mut out = Vec::with_capacity(8 + px.len());
                out.extend_from_slice(&w.to_be_bytes());
                out.extend_from_slice(&h.to_be_bytes());
                out.extend_from_slice(px);
                Answer(200, "application/octet-stream", out)
            } else {
                Answer(404, "application/octet-stream", vec![])
            }
        }
        u => {
            let p = dist.join(if u == "/" {
                "index.html"
            } else {
                u.trim_start_matches('/')
            });
            let kind = match p.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html",
                Some("js") => "text/javascript",
                Some("css") => "text/css",
                Some("svg") => "image/svg+xml",
                _ => "application/octet-stream",
            };
            match std::fs::read(&p) {
                Ok(d) => Answer(200, kind, d),
                _ => js(Value::Null, 404),
            }
        }
    }
}
