//! File handles and private answers live in the broker. The page gets bounded windows only.
use crate::{store::Allowed, Broker};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{recipe::Conflict, ApiField, ApiRequest, FfError, Result};
use ff_mail::local_client::{self, Redactor};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use ts_rs::TS;

const MAX: u64 = 100 << 20;
const WINDOW: usize = 64 << 10;
fn invalid(message: &str) -> FfError {
    FfError::invalid(message)
}
fn large() -> FfError {
    invalid("Keep uploaded files within 100 MiB. Choose a smaller file.")
}
fn missing() -> FfError {
    invalid("This answer is no longer available. Send the request again.")
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ApiUpload {
    pub field: String,
    pub handle: String,
}

struct Attachment {
    field: String,
    name: String,
    file: File,
    length: u64,
}
impl Attachment {
    fn check(&self, selected: &ff_export::Identity) -> Result<()> {
        // The name can be changed twice during open. Verify the descriptor we will read.
        if ff_export::Identity::of_file(&self.file)? != *selected {
            return Err(FfError::InputChanged);
        }
        Ok(())
    }

    fn open(field: &str, name: &str, path: &Path) -> Result<Self> {
        if [field, name]
            .iter()
            .any(|v| v.len() > 512 || v.contains(['"', '\\']) || v.chars().any(char::is_control))
            || name.contains('/')
        {
            return Err(invalid(
                "Use a simple file name and field name without quotes or line breaks.",
            ));
        }
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX {
            return Err(large());
        }
        Ok(Self {
            field: field.into(),
            name: name.into(),
            file,
            length: metadata.len(),
        })
    }
}

/// A sequence of small headers and open file descriptors. File contents never become page data.
pub struct ApiBody {
    parts: VecDeque<Box<dyn Read + Send>>,
    pub length: u64,
    pub content_type: Option<String>,
}
impl Read for ApiBody {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while let Some(part) = self.parts.front_mut() {
            let n = part.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            self.parts.pop_front();
        }
        Ok(0)
    }
}
impl ApiBody {
    /// Share the same body encoders without opening desktop file handles.
    pub fn for_cli(r: &ApiRequest) -> Result<Self> {
        Self::build(r, vec![])
    }

    fn add_text(&mut self, text: String) -> Result<()> {
        self.length += text.len() as u64;
        if self.length > MAX + (1 << 20) {
            return Err(large());
        }
        self.parts.push_back(Box::new(Cursor::new(text.into_bytes())));
        Ok(())
    }
    fn file(&mut self, attachment: Attachment) {
        self.length += attachment.length;
        self.parts.push_back(Box::new(attachment.file.take(attachment.length)))
    }
    fn build(r: &ApiRequest, mut files: Vec<Attachment>) -> Result<Self> {
        let fields = r.fields.as_deref().unwrap_or_default();
        if files.len() > 100 || files.iter().map(|f| f.length).sum::<u64>() > MAX {
            return Err(large());
        }
        if fields.len() > 2000 || r.body.len() > 1 << 20 || r.variables.as_ref().is_some_and(|s| s.len() > 1 << 20) {
            return Err(invalid(
                "Keep text fields within 1 MiB. Choose a file for larger content.",
            ));
        }
        if !files.is_empty() && !matches!(r.format.as_str(), "file" | "multipart") {
            return Err(invalid("Choose File or Multipart before attaching a file."));
        }
        let mut body = Self {
            parts: VecDeque::new(),
            length: 0,
            content_type: None,
        };
        fn raw(f: &ApiField) -> Result<(&str, &str)> {
            match f {
                ApiField::Plain { name, value } => Ok((name.as_str(), value.as_str())),
                _ => Err(invalid("Enter the missing secret value.")),
            }
        }
        let mut text = r.body.clone();
        let kind = match r.format.as_str() {
            "multipart" => {
                let boundary = format!("----{}", ff_jobs::id());
                for field in fields {
                    let (key, value) = raw(field)?;
                    if key.trim().is_empty()
                        || key.len() > 512
                        || key.contains(['"', '\\'])
                        || key.chars().any(char::is_control)
                    {
                        return Err(invalid("Give each field a name without quotes or line breaks."));
                    }
                    body.add_text(format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
                    ))?;
                    if body.length > 1 << 20 {
                        return Err(invalid("Keep the multipart text fields within 1 MiB."));
                    }
                }
                for file in files {
                    if file.field.trim().is_empty() {
                        return Err(invalid("Give each file field a name."));
                    }
                    body.add_text(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",file.field,file.name))?;
                    body.file(file);
                    body.add_text("\r\n".into())?;
                }
                body.add_text(format!("--{boundary}--\r\n"))?;
                body.content_type = Some(format!("multipart/form-data; boundary={boundary}"));
                return Ok(body);
            }
            "file" => {
                if files.len() != 1 {
                    return Err(invalid("Choose one file to send."));
                }
                body.file(files.remove(0));
                body.content_type = Some("application/octet-stream".into());
                return Ok(body);
            }
            "graphql" => {
                let vars = r.variables.as_deref().unwrap_or("").trim();
                let variables = if vars.is_empty() {
                    json!({})
                } else {
                    serde_json::from_str::<Value>(vars)
                        .ok()
                        .filter(Value::is_object)
                        .ok_or_else(|| invalid("Enter GraphQL variables as a JSON object."))?
                };
                text = json!({"query":text,"variables":variables}).to_string();
                "application/json"
            }
            "form" => {
                if !fields.is_empty() {
                    text.clear();
                    for f in fields {
                        let (key, value) = raw(f)?;
                        if !text.is_empty() {
                            text.push('&')
                        }
                        text.push_str(&local_client::encode(key));
                        text.push('=');
                        text.push_str(&local_client::encode(value));
                        if text.len() > 1 << 20 {
                            return Err(invalid("Keep the encoded form within 1 MiB."));
                        }
                    }
                }
                "application/x-www-form-urlencoded"
            }
            "xml" => "application/xml",
            "json" => "application/json",
            "text" => "text/plain",
            _ => return Err(invalid("Choose a supported request body.")),
        };
        if text.len() > 1 << 20 {
            return Err(invalid("Keep text within 1 MiB or send it as a file."));
        }
        if !text.is_empty() {
            body.content_type = Some(kind.into());
            body.add_text(text)?
        }
        Ok(body)
    }
}

struct PrivateFile(PathBuf);
impl Drop for PrivateFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Answer {
    path: PrivateFile,
    size: u64,
    binary: bool,
}
impl Answer {
    fn window(&self, offset: u64, limit: usize) -> Result<Value> {
        if offset > self.size || !(1..=4 * WINDOW).contains(&limit) {
            return Err(invalid("Choose a smaller part of the answer."));
        }
        let mut file = File::open(&self.path.0)?;
        file.seek(SeekFrom::Start(offset))?;
        let count = (self.size - offset).min(limit as u64) as usize;
        let mut buf = vec![0; count];
        file.read_exact(&mut buf)?;
        let (body, n) = if self.binary {
            (STANDARD.encode(&buf), buf.len())
        } else {
            let text = match std::str::from_utf8(&buf) {
                Ok(v) => v,
                Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 && offset + (count as u64) < self.size => {
                    std::str::from_utf8(&buf[..e.valid_up_to()]).map_err(|_| missing())?
                }
                Err(_) => return Err(invalid("This part is not UTF-8 text. Download the answer to read it.")),
            };
            (text.to_owned(), text.len())
        };
        let next = offset + n as u64;
        Ok(json!({"body":body,"binary":self.binary,"more":next<self.size,"next":next,"offset":offset}))
    }
}

// The HTTP date is in GMT. Convert once so the running clock can expire this
// session cookie without consulting the local time zone or parsing on every send.
fn expires_in(value: &str) -> Option<i64> {
    let (_, date) = value.split_once(',')?;
    let fields = date.split([' ', '-']).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let [day, month, year, clock, zone] = fields.as_slice() else {
        return None;
    };
    if !zone.eq_ignore_ascii_case("GMT") {
        return None;
    }
    let day = day.parse::<i64>().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| m.eq_ignore_ascii_case(month))?;
    let year = match year.parse::<i64>().ok()? {
        n @ 0..=69 => 2000 + n,
        n @ 70..=99 => 1900 + n,
        n @ 1601..=9999 => n,
        _ => return None,
    };
    let mut time = clock.split(':');
    let hour = time.next()?.parse::<u8>().ok()?;
    let minute = time.next()?.parse::<u8>().ok()?;
    let second = time.next()?.parse::<u8>().ok()?;
    if hour > 23 || minute > 59 || second > 59 || time.next().is_some() {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [31, 28 + i64::from(leap), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=lengths[month]).contains(&day) {
        return None;
    }
    let leap_days = |y: i64| y / 4 - y / 100 + y / 400;
    let days =
        (year - 1970) * 365 + leap_days(year - 1) - leap_days(1969) + lengths[..month].iter().sum::<i64>() + day - 1;
    let stamp = days * 86400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(stamp - now.as_secs() as i64)
}

struct Cookie {
    env: String,
    origin: String,
    path: String,
    name: String,
    value: String,
    secure: bool,
    http_only: bool,
    expires: Option<Instant>,
}
impl Cookie {
    fn valid(&self) -> bool {
        self.expires.is_none_or(|end| Instant::now() < end)
    }
    fn matches(&self, environment: &str, origin: &str, path: &str) -> bool {
        self.env == environment
            && self.origin == origin
            && self.valid()
            && (!self.secure || origin.starts_with("https://"))
            && (path == self.path
                || path
                    .strip_prefix(&self.path)
                    .is_some_and(|rest| rest.starts_with('/') || self.path.ends_with('/')))
    }
    fn description(&self) -> Value {
        json!({"name":self.name,"origin":self.origin,"path":self.path,"secure":self.secure,"httpOnly":self.http_only})
    }
}

#[derive(Default)]
struct State {
    active: HashMap<String, Arc<AtomicBool>>,
    answers: VecDeque<(String, Arc<Answer>)>,
    cookies: Vec<Cookie>,
}
#[derive(Clone, Default)]
pub(crate) struct Transfers(Arc<Mutex<State>>);
impl Transfers {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn begin(
        &self,
        scratch: &Path,
        operation: &str,
        environment: &str,
        omit_session_cookies: bool,
    ) -> Result<ApiOperation> {
        let key = if operation.is_empty() {
            ff_jobs::id()
        } else {
            operation.to_owned()
        };
        let mut state = self.lock();
        if key.len() > 256 || environment.len() > 1024 || state.active.len() >= 50 || state.active.contains_key(&key) {
            return Err(invalid(
                "This request is already running or the run is full. Wait or cancel it first.",
            ));
        }
        let flag = Arc::new(AtomicBool::new(false));
        state.active.insert(key.clone(), flag.clone());
        Ok(ApiOperation {
            transfers: self.clone(),
            key,
            environment: environment.into(),
            omit_session_cookies,
            flag,
            scratch: scratch.into(),
        })
    }
    pub(crate) fn cancel(&self, key: &str) -> bool {
        if let Some(flag) = self.lock().active.get(key) {
            flag.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }
    fn answer(&self, id: &str) -> Result<Arc<Answer>> {
        self.lock()
            .answers
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, a)| a.clone())
            .ok_or_else(missing)
    }
    pub(crate) fn window(&self, id: &str, offset: usize, limit: usize) -> Result<Value> {
        self.answer(id)?.window(offset as u64, limit)
    }
    pub(crate) fn forget(&self, id: &str) {
        self.lock().answers.retain(|(k, _)| k != id)
    }
    pub(crate) fn cookies(&self, environment: &str) -> Value {
        Value::Array(
            self.lock()
                .cookies
                .iter()
                .filter(|c| c.env == environment && c.valid())
                .map(Cookie::description)
                .collect(),
        )
    }
    pub(crate) fn delete(&self, environment: &str, origin: &str, path: &str, name: &str) {
        self.lock()
            .cookies
            .retain(|c| c.env != environment || c.origin != origin || c.path != path || c.name != name)
    }
}

pub struct ApiOperation {
    key: String,
    environment: String,
    omit_session_cookies: bool,
    transfers: Transfers,
    scratch: PathBuf,
    flag: Arc<AtomicBool>,
}
impl Drop for ApiOperation {
    fn drop(&mut self) {
        self.transfers.lock().active.remove(&self.key);
    }
}
impl ApiOperation {
    pub fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
    /// Both HTTP transports protect explicit headers even if the page supplied no secrets.
    /// A server can return a single credential, without the header name, scheme or cookie name.
    pub fn request_secrets(headers: &[ApiField], secrets: &mut Vec<String>) -> Result<()> {
        use base64::engine::general_purpose::STANDARD_PAD_INDIFFERENT;

        let large = || invalid("Use fewer or shorter secret values.");
        let mut bytes = secrets.iter().map(String::len).sum::<usize>();
        if secrets.len() > 128 || bytes > 65536 {
            return Err(large());
        }
        let mut add = |text: &str| -> Result<()> {
            if !text.is_empty() && !secrets.iter().any(|s| s == text) {
                if secrets.len() == 128 || text.len() > 65536 - bytes {
                    return Err(large());
                }
                bytes += text.len();
                secrets.push(text.to_owned());
            }
            Ok(())
        };
        for field in headers {
            let ApiField::Plain { name, value } = field else {
                continue;
            };
            if name.eq_ignore_ascii_case("cookie") {
                add(value)?;
                for pair in value.split(';') {
                    if let Some((_, cookie)) = pair.split_once('=') {
                        add(cookie.trim().trim_matches('"'))?;
                    }
                }
            } else if name.eq_ignore_ascii_case("authorization") || name.eq_ignore_ascii_case("proxy-authorization") {
                add(value)?;
                let text = value.trim();
                let (scheme, key) = text.split_once(char::is_whitespace).unwrap_or(("", text));
                let key = key.trim();
                add(key)?;
                if scheme.eq_ignore_ascii_case("basic") {
                    if let Ok(pair) = STANDARD_PAD_INDIFFERENT.decode(key) {
                        if let Some((_, password)) = String::from_utf8_lossy(&pair).split_once(':') {
                            add(password)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub fn cookie_header(&self, origin: &str, path: &str, redirect_secrets: Option<&mut Vec<String>>) -> String {
        if self.omit_session_cookies && redirect_secrets.is_none() {
            return String::new();
        }
        let state = self.transfers.lock();
        let mut matched = state
            .cookies
            .iter()
            .filter(|c| c.matches(&self.environment, origin, path))
            .collect::<Vec<_>>();
        if matched.is_empty() {
            return String::new();
        }
        matched.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        let header = matched
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        // A redirect must not carry a known cookie value in its URL, even when the header is omitted.
        if let Some(secrets) = redirect_secrets {
            secrets.push(header.clone());
            secrets.extend(matched.iter().map(|c| c.value.clone()));
        }
        if self.omit_session_cookies {
            String::new()
        } else {
            header
        }
    }
    pub fn capture(&self, origin: &str, path: &str, headers: &[(String, String)], secrets: &[String]) -> Result<()> {
        self.protect(origin, path, headers, secrets).map(|_| ())
    }

    fn store_cookies(&self, origin: &str, path: &str, headers: &[(String, String)], hide: &Redactor) {
        if self.omit_session_cookies || self.cancelled() || origin.len() > 2048 || path.len() > 16384 {
            return;
        }
        let mut state = self.transfers.lock();
        state.cookies.retain(Cookie::valid);
        let host = origin
            .split_once("://")
            .map_or("", |(_, host)| host)
            .split(':')
            .next()
            .unwrap_or("");
        for (_, raw) in headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie")) {
            if raw.len() > 4096 || raw.chars().any(char::is_control) {
                continue;
            }
            let mut pieces = raw.split(';').map(str::trim);
            let Some((name, value)) = pieces.next().and_then(|s| s.split_once('=')) else {
                continue;
            };
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            {
                continue;
            }
            let default_path = path
                .rsplit_once('/')
                .map(|(p, _)| p)
                .filter(|p| !p.is_empty())
                .unwrap_or("/");
            let mut cookie = Cookie {
                env: self.environment.clone(),
                origin: origin.into(),
                name: name.into(),
                value: value.into(),
                path: default_path.into(),
                secure: false,
                http_only: false,
                expires: None,
            };
            let mut allowed = true;
            let mut age = None;
            let mut expires = None;
            let mut root = false;
            let mut domain = false;
            for entry in pieces {
                let (key, v) = entry.split_once('=').unwrap_or((entry, ""));
                match key.trim().to_ascii_lowercase().as_str() {
                    "path" if v.starts_with('/') => {
                        root = v == "/";
                        cookie.path = v.to_owned();
                    }
                    "secure" => cookie.secure = true,
                    "httponly" => cookie.http_only = true,
                    "domain" => {
                        domain = true;
                        allowed &= host.eq_ignore_ascii_case(v.trim_start_matches('.'));
                    }
                    "expires" => expires = expires_in(v),
                    "max-age" => age = v.parse::<i64>().ok(),
                    _ => {}
                }
            }
            if !allowed
                || cookie.secure && !origin.starts_with("https://")
                || name.starts_with("__Secure-") && !cookie.secure
                || name.starts_with("__Host-") && (!cookie.secure || domain || !root)
            {
                continue;
            }
            if let Some(seconds) = age.or(expires) {
                cookie.expires = Instant::now().checked_add(Duration::from_secs(seconds.max(0) as u64));
            }
            state.cookies.retain(|c| {
                c.env != cookie.env || c.origin != cookie.origin || c.path != cookie.path || c.name != cookie.name
            });
            // The page shows these two fields. Neither a default path derived from
            // an expanded URL nor a server-supplied attribute may reveal credentials.
            if cookie.valid()
                && state.cookies.len() < 500
                && hide.text(&cookie.name) == cookie.name
                && hide.text(&cookie.path) == cookie.path
            {
                state.cookies.push(cookie)
            }
        }
    }
    fn protect(&self, origin: &str, path: &str, headers: &[(String, String)], secrets: &[String]) -> Result<Redactor> {
        if self.cancelled() {
            return Err(FfError::Cancelled);
        }
        if headers.len() > 1024 || headers.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() > 65536 {
            return Err(invalid("The response headers are too large. Check the server."));
        }
        let mut values = secrets.to_vec();
        values.extend(
            self.transfers
                .lock()
                .cookies
                .iter()
                .filter(|c| c.env == self.environment && c.origin == origin)
                .map(|c| c.value.clone()),
        );
        for (name, value) in headers {
            if name.eq_ignore_ascii_case("set-cookie") {
                if let Some((_, v)) = value.split(';').next().and_then(|s| s.split_once('=')) {
                    values.push(v.to_owned())
                }
            } else if sensitive(name) {
                values.push(value.clone())
            }
        }
        let hide = Redactor::new(&values)?;
        if !secrets.iter().any(|value| !value.is_empty() && origin.contains(value)) {
            self.store_cookies(origin, path, headers, &hide);
        }
        Ok(hide)
    }

    pub fn sink(
        &self,
        origin: &str,
        path: &str,
        headers: Vec<(String, String)>,
        secrets: &[String],
    ) -> Result<ApiSink> {
        let hide = self.protect(origin, path, &headers, secrets)?;
        let mut mime = String::new();
        let mut protected = vec![];
        for (name, value) in headers {
            if name.eq_ignore_ascii_case("content-type") {
                mime = hide
                    .text(value.split(';').next().unwrap_or("").trim())
                    .to_ascii_lowercase();
            }
            protected.push([
                hide.text(&name),
                if sensitive(&name) {
                    "*".into()
                } else {
                    hide.text(&value)
                },
            ]);
        }
        let to = self.scratch.join(ff_jobs::id());
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&to)?;
        Ok(ApiSink {
            file,
            path: PrivateFile(to),
            transfers: self.transfers.clone(),
            flag: self.flag.clone(),
            mime,
            headers: protected,
            hide,
            pending: vec![],
            bytes: 0,
        })
    }
}
fn sensitive(name: &str) -> bool {
    let key = name.to_ascii_lowercase();
    matches!(
        key.as_str(),
        "set-cookie" | "cookie" | "authorization" | "proxy-authorization"
    ) || ["token", "api-key", "apikey", "secret", "password"]
        .iter()
        .any(|s| key.contains(s))
}

pub struct ApiSink {
    file: File,
    path: PrivateFile,
    transfers: Transfers,
    flag: Arc<AtomicBool>,
    headers: Vec<[String; 2]>,
    mime: String,
    hide: Redactor,
    pending: Vec<u8>,
    bytes: u64,
}
impl Write for ApiSink {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.flag.load(Ordering::Acquire) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        if data.len() as u64 > MAX - self.bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let n = data.len().min(WINDOW);
        self.pending.extend_from_slice(&data[..n]);
        if self.pending.len() >= WINDOW {
            self.hide.write_ready(&mut self.pending, false, &mut self.file)?;
        }
        self.bytes += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
impl ApiSink {
    pub fn finish(mut self, status: u16, elapsed: Duration) -> Result<Value> {
        if self.flag.load(Ordering::Acquire) {
            return Err(FfError::Cancelled);
        }
        self.hide.write_ready(&mut self.pending, true, &mut self.file)?;
        self.file.flush()?;
        let size = self.file.metadata()?.len();
        drop(self.file);
        let mut sample = vec![0; size.min(WINDOW as u64) as usize];
        File::open(&self.path.0)?.read_exact(&mut sample)?;
        let binary = self.mime.starts_with("image/")
            || matches!(self.mime.as_str(), "application/pdf" | "application/octet-stream")
            || sample.contains(&0)
            || std::str::from_utf8(&sample).is_err_and(|e| e.error_len().is_some() || size <= WINDOW as u64);
        let answer = Arc::new(Answer {
            path: self.path,
            size,
            binary,
        });
        let id = ff_jobs::id();
        let mut result = answer.window(0, WINDOW)?;
        let fields = json!({"id":id,"status":status,"elapsed":elapsed.as_millis() as u64,"bytes":self.bytes,"headers":self.headers,"mime":self.mime});
        if let (Value::Object(target), Value::Object(fields)) = (&mut result, fields) {
            target.extend(fields)
        }
        let mut state = self.transfers.lock();
        if self.flag.load(Ordering::Acquire) {
            return Err(FfError::Cancelled);
        }
        state.answers.push_back((id, answer));
        while state.answers.len() > 500 {
            state.answers.pop_front();
        }
        Ok(result)
    }
}

impl Broker {
    pub fn api_begin(&self, operation: &str, environment: &str, omit_session_cookies: bool) -> Result<ApiOperation> {
        self.api_transfer
            .begin(&self.scratch, operation, environment, omit_session_cookies)
    }
    pub fn api_body(&self, request: &ApiRequest, uploads: &[ApiUpload]) -> Result<ApiBody> {
        if uploads.len() > 100 {
            return Err(large());
        }
        let mut files = vec![];
        for upload in uploads {
            let file = self.file(&upload.handle)?;
            file.identity.check(&file.path)?;
            let attachment = Attachment::open(&upload.field, &file.name, &file.path)?;
            file.identity.check(&file.path)?;
            attachment.check(&file.identity)?;
            files.push(attachment);
        }
        ApiBody::build(request, files)
    }
    pub(crate) fn api_sheet(&self, id: &str, secrets: &[String]) -> Result<ff_core::OpenedFile> {
        use ff_core::protocol::{Ask, Input};
        let answer = self.api_transfer.answer(id)?;
        if answer.binary {
            return Err(invalid("Choose an answer with records or CSV text."));
        }
        if secrets.len() > 4096 || secrets.iter().map(String::len).sum::<usize>() > 1 << 20 {
            return Err(invalid("Use fewer or shorter secret values."));
        }
        let folder = self.scratch.join(ff_jobs::id());
        fs::create_dir(&folder)?;
        let dest = folder.join("Response.csv");
        let run = || {
            let input = Input {
                path: answer.path.0.clone(),
                name: "Answer".into(),
                ..Default::default()
            };
            let (ff_core::protocol::Answer::Tool(Value::Bool(true)), _) = self.compares.ask(
                None,
                Ask::RunTool {
                    kind: "api.table".into(),
                    inputs: vec![input],
                    params: json!({ "secrets": secrets }),
                    out: Some(dest.clone()),
                },
            )?
            else {
                return Err(FfError::WorkerCrashed);
            };
            self.add(vec![dest.clone()])
                .pop()
                .filter(|f| f.error.is_none())
                .ok_or_else(missing)
        };
        let result = run();
        if result.is_err() {
            let _ = fs::remove_file(dest);
            let _ = fs::remove_dir(folder);
        }
        result
    }
    pub(crate) fn api_download(&self, id: &str, grant: &str) -> Result<()> {
        let answer = self.api_transfer.answer(id)?;
        let Allowed::File(to) = self.allowed(grant)? else {
            return Err(invalid("Choose a file for the answer."));
        };
        let dir = to.parent().ok_or_else(|| invalid("Choose a folder for the answer."))?;
        let name = to
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid("Choose a file name."))?;
        ff_export::publish(&answer.path.0, dir, name, Conflict::Ask, &[])?;
        Ok(())
    }
    pub(crate) fn send_local(
        &self,
        (mut request, source): (ApiRequest, Option<crate::ApiHistorySource>),
        mut secrets: Vec<String>,
        uploads: &[ApiUpload],
        environment: &str,
        operation: &str,
        omit_session_cookies: bool,
    ) -> Result<Value> {
        let mut attempt = self.api_attempt(&request.method, true).with_source(source);
        let result = (|| {
            let (origin, path, port) = local_client::location(&request.address)?;
            ApiOperation::request_secrets(&request.headers, &mut secrets)?;
            let op = self.api_begin(operation, environment, omit_session_cookies)?;
            let body = self.api_body(&request, uploads)?;
            let multipart = request.format == "multipart";
            let has_header = |key: &str| {
                request
                    .headers
                    .iter()
                    .any(|f| matches!(f,ApiField::Plain{name,..} if name.eq_ignore_ascii_case(key)))
            };
            let has_type = has_header("content-type");
            let has_cookie = has_header("cookie");
            if let Some(value) = &body.content_type {
                if multipart && has_type {
                    request
                        .headers
                        .retain(|f| !matches!(f,ApiField::Plain{name,..} if name.eq_ignore_ascii_case("content-type")));
                }
                if multipart || !has_type {
                    request.headers.push(ApiField::Plain {
                        name: "Content-Type".into(),
                        value: value.clone(),
                    })
                }
            }
            let cookie = op.cookie_header(&origin, &path, None);
            if !has_cookie && !cookie.is_empty() {
                request.headers.push(ApiField::Plain {
                    name: "Cookie".into(),
                    value: cookie,
                })
            }
            for field in request.headers.iter().chain(&request.query) {
                if let ApiField::Plain { name, value } = field {
                    if sensitive(name) {
                        secrets.push(value.clone())
                    }
                }
            }
            if self
                .mock
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|mock| mock.port() == port)
                && {
                    let hide = Redactor::new(&secrets)?;
                    hide.holds(&request.body)
                        || request.variables.as_deref().is_some_and(|v| hide.holds(v))
                        || request
                            .fields
                            .iter()
                            .flatten()
                            .any(|f| matches!(f,ApiField::Plain{value,..} if hide.holds(value)))
                }
            {
                return Err(invalid("Keep secrets out of mock data. Use a request header instead."));
            }
            let length = body.length;
            let (sink, status, elapsed) = local_client::send_stream_observed(
                &request,
                body,
                length,
                || op.cancelled(),
                |headers| op.sink(&origin, &path, headers, &secrets),
                |status| attempt.observe(status),
            )?;
            sink.finish(status, elapsed)
        })();
        attempt.finish(result)
    }
}

impl Broker {
    /// Responses are untrusted documents. Only worker-rendered pixels are sent to the page.
    pub(crate) fn api_preview(&self, key: &str, page: usize) -> Result<Value> {
        use ff_core::{
            protocol::{Answer, Ask, Input},
            Inspection,
        };
        let item = self.api_transfer.answer(key)?;
        let input = Input {
            path: item.path.0.clone(),
            name: "Answer".into(),
            ..Default::default()
        };
        let mut pages = 1;
        let mut signature = [0u8; 5];
        let pdf = File::open(&item.path.0)?.read_exact(&mut signature).is_ok() && signature == *b"%PDF-";
        let result = if pdf {
            let id = ff_jobs::id();
            let opened = self
                .thumbs
                .ask(
                    None,
                    Ask::Open {
                        id: id.clone(),
                        input,
                        edits: vec![],
                        at: 0,
                    },
                )?
                .0;
            let image = (|| {
                let Answer::Info {
                    info: Inspection::Pdf(info),
                    ..
                } = opened
                else {
                    return Err(invalid("This PDF cannot be previewed. Download it instead."));
                };
                pages = info.pages.len();
                let size = info.pages.get(page).ok_or_else(missing)?;
                let scale = (1024. / size.width.max(size.height).max(1.)).min(4.);
                let dimension = |n: f32| (n * scale).round().clamp(1., 1024.) as u32;
                self.thumbs.ask(
                    None,
                    Ask::Tile {
                        id: id.clone(),
                        page,
                        scale,
                        x: 0,
                        y: 0,
                        w: dimension(size.width),
                        h: dimension(size.height),
                        draft: false,
                        before: false,
                    },
                )
            })();
            let _ = self.thumbs.ask(None, Ask::Close { id });
            image?
        } else {
            self.thumbs.ask(None, Ask::Thumb { input, max: 1024 })?
        };
        let (Answer::Pixels { width, height, .. }, pixels) = result else {
            return Err(FfError::WorkerCrashed);
        };
        if width > 1024
            || height > 1024
            || width == 0
            || height == 0
            || pixels.len() != width as usize * height as usize * 4
        {
            return Err(invalid("This preview is too large. Download the answer instead."));
        }
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        image::ImageEncoder::write_image(encoder, &pixels, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|_| invalid("The answer could not be previewed. Download it instead."))?;
        Ok(json!({"pages":pages,"dataUrl":ff_mail::store::png_data_url(&png)}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        fs,
        io::{Read, Write},
    };

    fn request(format: &str) -> ApiRequest {
        serde_json::from_value(json!({"name":"Orders","address":"http://localhost:9001/orders","method":"POST","body":"","format":format,"query":[],"headers":[]})).unwrap()
    }
    #[test]
    fn body_formats_are_encoded_once_and_file_bytes_are_streamed() {
        let mut r = request("form");
        r.fields = Some(vec![ApiField::Plain {
            name: "note".into(),
            value: "x & y".into(),
        }]);
        let mut form = ApiBody::for_cli(&r).unwrap();
        let mut out = String::new();
        form.read_to_string(&mut out).unwrap();
        assert_eq!(out, "note=x%20%26%20y");
        r.format = "graphql".into();
        r.body = "query A($n:Int!){order(n:$n)}".into();
        r.variables = Some(r#"{"n":3}"#.into());
        let mut body = ApiBody::build(&r, vec![]).unwrap();
        out.clear();
        body.read_to_string(&mut out).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&out).unwrap(),
            json!({"query":r.body,"variables":{"n":3}})
        );
        r.variables = Some("[]".into());
        assert!(ApiBody::build(&r, vec![]).is_err());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("photo.png");
        fs::write(&file, b"\xff\0data").unwrap();
        r.format = "multipart".into();
        r.body.clear();
        let mut multi = ApiBody::build(&r, vec![Attachment::open("photo", "photo.png", &file).unwrap()]).unwrap();
        let mut buf = Vec::new();
        multi.read_to_end(&mut buf).unwrap();
        assert_eq!(multi.length, buf.len() as u64);
        assert!(buf.windows(6).any(|w| w == b"\xff\0data"));
        let text = String::from_utf8_lossy(&buf);
        assert!(text.contains("filename=\"photo.png\""));
        assert!(!text.contains(dir.path().to_str().unwrap()));
        assert!(Attachment::open("x\r\nInjected: yes", "photo.png", &file).is_err());
        fs::File::create(&file).unwrap().set_len(MAX + 1).unwrap();
        assert!(Attachment::open("photo", "photo.png", &file).is_err());
    }

    #[test]
    fn explicit_header_credentials_are_hidden_before_the_answer_reaches_disk() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "one", "env", true).unwrap();
        let headers = [
            ("cOokIe", "a=abc==; id = \"synthetic-cookie\"; empty=; last=xyz".into()),
            ("AUTHORIZATION", "  Bearer   synthetic-token  ".into()),
            (
                "Authorization",
                format!("Basic {}", STANDARD.encode("user:synthetic:password")),
            ),
        ]
        .map(|(name, value)| ApiField::Plain {
            name: name.into(),
            value,
        });
        let mut secrets = vec![];
        ApiOperation::request_secrets(&headers, &mut secrets).unwrap();
        let fields = vec![("X-Reply".into(), "synthetic-token".into())];
        let mut sink = op.sink("http://localhost", "/", fields, &secrets).unwrap();
        sink.write_all(br#"[{"label":"synthetic-cookie","note":"abc== xyz synthetic%2Dtoken synthetic:password"}]"#)
            .unwrap();
        let reply = sink.finish(200, Duration::ZERO).unwrap();
        assert_eq!(reply["headers"][0][1], "*");
        let expected = r#"[{"label":"*","note":"* * * *"}]"#;
        assert_eq!(reply["body"], expected);
        let answer = state.answer(reply["id"].as_str().unwrap()).unwrap();
        assert_eq!(fs::read_to_string(&answer.path.0).unwrap(), expected);
    }

    #[test]
    fn explicit_header_components_count_toward_the_request_limits_once() {
        let cookie = |value| ApiField::Plain {
            name: "Cookie".into(),
            value,
        };
        let pairs = (0..127)
            .map(|i| format!("id{i}=value{i}"))
            .collect::<Vec<_>>()
            .join(";");
        let mut secrets = vec![pairs.clone(), "value5".into()];
        ApiOperation::request_secrets(&[cookie(pairs)], &mut secrets).unwrap();
        assert_eq!(secrets.len(), 128);
        assert!(ApiOperation::request_secrets(&[cookie("extra=other".into())], &mut secrets).is_err());
        let long = cookie(format!("id={}", "é".repeat(17000)));
        assert!(ApiOperation::request_secrets(&[long], &mut vec![]).is_err());
    }

    #[test]
    fn secrets_are_masked_before_disk_cookies_are_scoped_and_windows_do_not_cut_unicode() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "one", "env", false).unwrap();
        let origin = "https://example.test";
        let headers = vec![
            ("Content-Type".into(), "application/json".into()),
            (
                "Set-Cookie".into(),
                "session=private-cookie; Secure; HttpOnly; Path=/orders".into(),
            ),
            ("X-Reply".into(), "private-token".into()),
        ];
        let mut sink = op.sink(origin, "/orders", headers, &["private-token".into()]).unwrap();
        sink.write_all(&vec![b'a'; (64 << 10) - 1]).unwrap();
        sink.write_all("éprivate-".as_bytes()).unwrap();
        sink.write_all(b"token / private-cookie").unwrap();
        let answer = sink.finish(200, Duration::from_secs(2)).unwrap();
        assert!(!answer.to_string().contains("private-"));
        assert_eq!(answer["next"], (64 << 10) - 1);
        assert_eq!(answer["more"], true);
        let id = answer["id"].as_str().unwrap();
        let item = state.answer(id).unwrap();
        assert_eq!(
            item.window(answer["next"].as_u64().unwrap(), 200).unwrap()["body"],
            "é* / *"
        );
        assert!(!fs::read_to_string(&item.path.0).unwrap().contains("private-"));
        assert_eq!(op.cookie_header(origin, "/orders/7", None), "session=private-cookie");
        assert_eq!(op.cookie_header(origin, "/orders-old", None), "");
        assert_eq!(op.cookie_header("https://example.test:8443", "/orders", None), "");
        assert_eq!(
            state
                .begin(dir.path(), "two", "other", false)
                .unwrap()
                .cookie_header(origin, "/orders", None),
            ""
        );
        assert!(!state.cookies("env").to_string().contains("private-cookie"));
        state.delete("env", origin, "/orders", "session");
        assert_eq!(op.cookie_header(origin, "/orders", None), "");
        drop(item);
        state.forget(id);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn omitting_session_cookies_leaves_the_jar_unchanged_and_still_masks_replies() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let normal = state.begin(dir.path(), "one", "env", false).unwrap();
        let omit = state.begin(dir.path(), "two", "env", true).unwrap();
        let origin = "https://example.test";
        let cookie = |value: &str| ("Set-Cookie".into(), value.to_owned());
        normal.capture(origin, "/", &[cookie("id=private-old")], &[]).unwrap();
        assert_eq!(omit.cookie_header(origin, "/", None), "");
        let mut secrets = vec![];
        assert_eq!(omit.cookie_header(origin, "/", Some(&mut secrets)), "");
        assert!(secrets.iter().any(|value| value == "private-old"));
        omit.capture(origin, "/", &[cookie("id=gone; Max-Age=0")], &[]).unwrap();
        let mut sink = omit.sink(origin, "/", vec![cookie("next=private-new")], &[]).unwrap();
        sink.write_all(b"private-old / private-new").unwrap();
        let reply = sink.finish(200, Duration::ZERO).unwrap();
        assert_eq!(reply["body"], "* / *");
        assert!(!reply.to_string().contains("private-"));
        assert_eq!(normal.cookie_header(origin, "/", None), "id=private-old");
    }

    #[test]
    fn cancellation_and_failure_discard_private_answers() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "one", "env", false).unwrap();
        assert!(state.begin(dir.path(), "one", "env", false).is_err());
        let mut sink = op.sink("http://localhost", "/", vec![], &[]).unwrap();
        sink.write_all(b"unfinished").unwrap();
        assert!(state.cancel("one"));
        assert!(op.cancelled());
        assert!(sink.finish(200, Duration::ZERO).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_hundred_mebibytes_stay_private_and_only_a_small_binary_window_is_returned() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "large", "dev", false).unwrap();
        let mut sink = op
            .sink(
                "http://localhost",
                "/",
                vec![("Content-Type".into(), "image/png".into())],
                &[],
            )
            .unwrap();
        let start = std::time::Instant::now();
        std::io::copy(&mut std::io::repeat(255).take(MAX), &mut sink).unwrap();
        assert!(sink.write_all(&[1]).is_err());
        let answer = sink.finish(200, start.elapsed()).unwrap();
        assert!(answer["id"].is_string());
        assert_eq!(answer["bytes"], MAX);
        assert_eq!(answer["more"], true);
        assert_eq!(answer["binary"], true);
        assert!(answer.to_string().len() < 128 << 10);
        let item = state.answer(answer["id"].as_str().unwrap()).unwrap();
        assert_eq!(item.window(MAX - 3, 3).unwrap()["body"], "////");
        assert!(item.window(0, MAX as usize).is_err());
        println!(
            "100 MiB private sink and first window: {} ms",
            start.elapsed().as_millis()
        );
    }

    #[test]
    fn loopback_streams_one_hundred_mebibytes_to_a_private_answer() {
        use std::{io::BufRead, net::TcpListener};
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "transfer", "dev", false).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut r = request("text");
        r.method = "GET".into();
        r.address = format!("http://{}/report", listener.local_addr().unwrap());
        let (origin, path, _) = local_client::location(&r.address).unwrap();
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(&mut client);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut head).unwrap() > 0)
            }
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {MAX}\r\nConnection: close\r\n\r\n").unwrap();
            let bytes = vec![0xff; WINDOW];
            for _ in 0..MAX / WINDOW as u64 {
                client.write_all(&bytes).unwrap()
            }
        });
        let start = Instant::now();
        let (sink, status, time) = local_client::send_stream(
            &r,
            std::io::empty(),
            0,
            || op.cancelled(),
            |headers| op.sink(&origin, &path, headers, &[]),
        )
        .unwrap();
        let answer = sink.finish(status, time).unwrap();
        let duration = start.elapsed();
        assert_eq!(answer["status"], 200);
        assert_eq!(answer["bytes"], MAX);
        assert_eq!(answer["next"], WINDOW);
        assert_eq!(answer["binary"], true);
        assert!(answer.to_string().len() < 128 << 10);
        let id = answer["id"].as_str().unwrap();
        assert_eq!(state.window(id, MAX as usize - 3, 3).unwrap()["body"], "////");
        state.forget(id);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        server.join().unwrap();
        println!(
            "100 MiB loopback HTTP to private file and first window: {} ms",
            duration.as_millis()
        );
    }

    #[test]
    fn expired_cookies_and_invalid_host_prefixes_are_not_replayed() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "test", "dev", false).unwrap();
        let origin = "https://example.test";
        for value in [
            "gone=abc; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
            "expired=abc; Expires=Sat, 30 Jun 2012 12:00:00 GMT",
            "__Host-wrong=abc; Path=/; Secure; Domain=example.test",
            "__Host-missing=abc; Secure",
            "kept=yes; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Max-Age=300",
            "__Host-good=yes; Secure; Path=/",
        ] {
            op.capture(origin, "/test", &[("Set-Cookie".into(), value.into())], &[])
                .unwrap();
        }
        assert_eq!(op.cookie_header(origin, "/", None), "kept=yes; __Host-good=yes");
    }

    #[test]
    fn the_open_upload_must_match_the_selected_file_even_when_the_path_is_restored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("item.bin");
        let saved = dir.path().join("selected.bin");
        fs::write(&path, b"chosen").unwrap();
        let identity = ff_export::Identity::of(&path).unwrap();
        let chosen = Attachment::open("file", "item.bin", &path).unwrap();
        chosen.check(&identity).unwrap();
        fs::rename(&path, &saved).unwrap();
        fs::write(&path, b"second").unwrap();
        let swapped = Attachment::open("file", "item.bin", &path).unwrap();
        fs::rename(&path, dir.path().join("second.bin")).unwrap();
        fs::rename(&saved, &path).unwrap();
        identity.check(&path).unwrap();
        assert!(matches!(swapped.check(&identity), Err(FfError::InputChanged)));
    }

    #[test]
    fn cookie_metadata_never_reveals_secret_names_or_paths_from_a_reply_or_redirect() {
        let dir = tempfile::tempdir().unwrap();
        let state = Transfers::default();
        let op = state.begin(dir.path(), "check", "local", false).unwrap();
        let origin = "https://example.test";
        let secrets = ["private-code".to_string(), "hidden path".to_string()];
        let headers = [
            "regular=value; Path=/orders; Secure",
            "scoped=value; Secure",
            "detail=value; Path=/orders/hidden%20path",
            "private-code=value; Path=/",
            "another=private-cookie; Path=/private-cookie",
        ]
        .into_iter()
        .map(|value| ("Set-Cookie".into(), value.into()))
        .collect::<Vec<_>>();
        let path = "/orders/private-code/one";
        let sink = op.sink(origin, path, headers.clone(), &secrets).unwrap();
        let reply = sink.finish(200, Duration::ZERO).unwrap();
        assert!(!reply.to_string().contains("private-"));
        assert_eq!(state.cookies("local").as_array().unwrap().len(), 1);
        assert_eq!(op.cookie_header(origin, path, None), "regular=value");
        state.delete("local", origin, "/orders", "regular");
        op.capture(origin, path, &headers, &secrets).unwrap();
        assert_eq!(state.cookies("local").as_array().unwrap().len(), 1);
        assert_eq!(op.cookie_header(origin, path, None), "regular=value");
    }
}
