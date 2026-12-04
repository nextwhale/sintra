//! 传输层：局域网内的 HTTP over TCP。
//!
//! 手机扫码打开 `/m` 页面就能发文字/传文件；桌面到桌面也用同一套接口
//! （`POST /api/text`、`POST /api/file`），所以不用再自己发明二进制协议。
//!
//! 只面向局域网、不带认证：收件放行与否由调用方（信任列表）决定，这里只负责搬字节。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 手机端与桌面端共用的端口（扫码地址里的那个）
pub const PORT: u16 = 39281;
/// 单次请求体上限：64MB
const MAX_BODY: usize = 64 * 1024 * 1024;
/// 收件箱最多留多少条
const MAX_ITEMS: usize = 50;
/// 发送方等对方点「接收」的最长时间
pub const OFFER_WAIT: Duration = Duration::from_secs(120);
/// 接收提示超过这个时间没处理就作废
const OFFER_TTL: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    File,
}

/// 收到的一条东西
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    /// 发送方名字（手机发来的记为「手机」）
    pub from: String,
    /// 发送方的 device_id；手机端没有，为空串
    pub from_id: String,
    /// 文字内容，或收到的文件名
    pub text: String,
    /// 落盘路径（文字为 None）
    pub path: Option<PathBuf>,
    /// 收到的时间（相对现在多少秒，交给界面自己算）
    pub at: Instant,
}

/// 收件箱，后台线程往里塞，界面来读
pub type Inbox = Arc<Mutex<Vec<Item>>>;

pub fn inbox() -> Inbox {
    Arc::new(Mutex::new(Vec::new()))
}

/// 接收方对文件提议的处理结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Pending,
    Accepted,
    Rejected,
}

/// 对方发来的文件提议：接收方先点「接收」，发送方才真正上传
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// 发送方轮询用的凭据
    pub id: String,
    pub name: String,
    /// 字节数，0 表示未知
    pub size: u64,
    pub from: String,
    pub from_id: String,
    pub at: Instant,
    pub state: Decision,
}

/// 待确认的文件列表，传输线程与界面共享
pub type Offers = Arc<Mutex<Vec<Offer>>>;

pub fn offers() -> Offers {
    Arc::new(Mutex::new(Vec::new()))
}

static NEXT_OFFER: AtomicU64 = AtomicU64::new(1);

fn new_offer_id() -> String {
    let seq = NEXT_OFFER.fetch_add(1, Ordering::Relaxed);

    format!("{:x}{:x}", std::process::id(), seq)
}

/// 服务端句柄：drop 时停线程
pub struct Server {
    stop: Arc<AtomicBool>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// 在 `port` 上收东西；`download_dir` 是文件落盘目录
pub fn serve(
    inbox: Inbox,
    offers: Offers,
    download_dir: PathBuf,
    port: u16,
) -> std::io::Result<Server> {
    let listener = TcpListener::bind(("0.0.0.0", port))?;

    listener.set_nonblocking(true)?;

    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);

    std::thread::Builder::new()
        .name("ls-web".into())
        .spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        // 一个请求一条连接，处理慢一点也不能卡住别人
                        let inbox = Arc::clone(&inbox);
                        let offers = Arc::clone(&offers);
                        let dir = download_dir.clone();

                        std::thread::spawn(move || handle(stream, inbox, offers, dir));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(200)),
                }
            }
        })?;

    Ok(Server { stop })
}

fn handle(mut stream: TcpStream, inbox: Inbox, offers: Offers, dir: PathBuf) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let Some(request) = read_request(&mut stream) else {
        return;
    };

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => respond(&mut stream, 302, "text/plain; charset=utf-8", b"", Some("/m")),
        ("GET", "/m") => respond(
            &mut stream,
            200,
            "text/html; charset=utf-8",
            ls_web::INDEX.as_bytes(),
            None,
        ),
        ("POST", "/api/text") => {
            let text = String::from_utf8_lossy(&request.body).trim().to_owned();

            if text.is_empty() {
                respond(&mut stream, 400, "application/json", br#"{"ok":false}"#, None);
                return;
            }

            let from = request.query("from").unwrap_or_else(|| "手机".to_owned());

            push(
                &inbox,
                Item {
                    kind: Kind::Text,
                    from,
                    from_id: request.query("id").unwrap_or_default(),
                    text,
                    path: None,
                    at: Instant::now(),
                },
            );
            respond(&mut stream, 200, "application/json", br#"{"ok":true}"#, None);
        }
        ("POST", "/api/offer") => {
            let name = safe_name(&request.query("name").unwrap_or_else(|| "未命名".to_owned()));
            let size = request
                .query("size")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            let id = new_offer_id();

            push_offer(
                &offers,
                Offer {
                    id: id.clone(),
                    name,
                    size,
                    from: request.query("from").unwrap_or_else(|| "手机".to_owned()),
                    from_id: request.query("id").unwrap_or_default(),
                    at: Instant::now(),
                    state: Decision::Pending,
                },
            );

            let body = format!(r#"{{"ok":true,"id":"{id}"}}"#);
            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
        ("GET", "/api/offer") => {
            let id = request.query("id").unwrap_or_default();
            let state = offer_state(&offers, &id);
            let body = format!(r#"{{"ok":true,"state":"{state}"}}"#);

            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
        ("POST", "/api/file") => {
            let raw = request.query("name").unwrap_or_else(|| "未命名".to_owned());
            let name = safe_name(&raw);

            if request.body.is_empty() {
                respond(&mut stream, 400, "application/json", br#"{"ok":false}"#, None);
                return;
            }

            let path = unique_path(&dir, &name);
            let written = std::fs::create_dir_all(&dir)
                .and_then(|_| std::fs::write(&path, &request.body));

            if written.is_err() {
                respond(&mut stream, 500, "application/json", br#"{"ok":false}"#, None);
                return;
            }

            // 这次上传对应的提议到此结束
            if let Some(token) = request.query("token") {
                close_offer(&offers, &token);
            }

            push(
                &inbox,
                Item {
                    kind: Kind::File,
                    from: request.query("from").unwrap_or_else(|| "手机".to_owned()),
                    from_id: request.query("id").unwrap_or_default(),
                    text: name,
                    path: Some(path),
                    at: Instant::now(),
                },
            );
            respond(&mut stream, 200, "application/json", br#"{"ok":true}"#, None);
        }
        ("GET", "/api/ping") => respond(
            &mut stream,
            200,
            "application/json",
            br#"{"ok":true,"app":"local-sender"}"#,
            None,
        ),
        _ => respond(&mut stream, 404, "text/plain; charset=utf-8", b"not found", None),
    }
}

fn push(inbox: &Inbox, item: Item) {
    let Ok(mut items) = inbox.lock() else {
        return;
    };

    items.insert(0, item);
    items.truncate(MAX_ITEMS);
}

fn push_offer(offers: &Offers, offer: Offer) {
    let Ok(mut list) = offers.lock() else {
        return;
    };

    // 过期的提议顺手清掉，列表不会越攒越长
    list.retain(|item| item.at.elapsed() < OFFER_TTL);
    list.insert(0, offer);
    list.truncate(20);
}

/// 发送方轮询时要的三个状态；找不到/过期一律算 `missing`
fn offer_state(offers: &Offers, id: &str) -> &'static str {
    let Ok(list) = offers.lock() else {
        return "missing";
    };
    let Some(offer) = list.iter().find(|item| item.id == id) else {
        return "missing";
    };

    if offer.at.elapsed() >= OFFER_TTL {
        return "missing";
    }

    match offer.state {
        Decision::Pending => "pending",
        Decision::Accepted => "accepted",
        Decision::Rejected => "rejected",
    }
}

fn close_offer(offers: &Offers, id: &str) {
    let Ok(mut list) = offers.lock() else {
        return;
    };

    list.retain(|item| item.id != id);
}

/// 界面点「接收 / 拒绝」
pub fn decide(offers: &Offers, id: &str, accept: bool) {
    let Ok(mut list) = offers.lock() else {
        return;
    };
    let Some(offer) = list.iter_mut().find(|item| item.id == id) else {
        return;
    };

    offer.state = if accept {
        Decision::Accepted
    } else {
        Decision::Rejected
    };
}

/// 还没处理的提议（界面展示用）
pub fn pending(offers: &Offers) -> Vec<Offer> {
    let Ok(list) = offers.lock() else {
        return Vec::new();
    };

    list.iter()
        .filter(|item| item.state == Decision::Pending && item.at.elapsed() < OFFER_TTL)
        .cloned()
        .collect()
}

/// 去掉路径分隔符，别让外部写到自己想写的地方
pub fn safe_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => ch,
        })
        .collect();

    let trimmed = cleaned.trim().trim_matches('.').to_owned();

    if trimmed.is_empty() {
        "未命名".to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// 同名文件加序号，别互相覆盖
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);

    if !candidate.exists() {
        return candidate;
    }

    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), format!(".{ext}")),
        _ => (name.to_owned(), String::new()),
    };

    for index in 2..1000 {
        let path = dir.join(format!("{stem} ({index}){ext}"));

        if !path.exists() {
            return path;
        }
    }

    dir.join(format!("{stem}-{}{ext}", std::process::id()))
}

/* ---------- HTTP 解析 ---------- */

struct Request {
    method: String,
    path: String,
    query: String,
    body: Vec<u8>,
}

impl Request {
    /// `?from=%E6%89%8B%E6%9C%BA` 里取一个值（已解码）
    fn query(&self, key: &str) -> Option<String> {
        for pair in self.query.split('&') {
            let Some((name, value)) = pair.split_once('=') else {
                continue;
            };

            if name == key {
                return Some(percent_decode(value));
            }
        }

        None
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let mut head_end = None;

    while head_end.is_none() {
        let read = stream.read(&mut chunk).ok()?;

        if read == 0 {
            return None;
        }

        buffer.extend_from_slice(&chunk[..read]);
        head_end = find(&buffer, b"\r\n\r\n");

        if buffer.len() > 64 * 1024 {
            return None;
        }
    }

    let head_end = head_end?;
    let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();

    let method = first.next()?.to_owned();
    let target = first.next()?.to_owned();

    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (target, String::new()),
    };

    let mut length = 0usize;

    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
    }

    if length > MAX_BODY {
        return None;
    }

    let mut body = buffer[(head_end + 4)..].to_vec();

    while body.len() < length {
        let read = stream.read(&mut chunk).ok()?;

        if read == 0 {
            break;
        }

        body.extend_from_slice(&chunk[..read]);
    }

    body.truncate(length);

    Some(Request {
        method,
        path,
        query,
        body,
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    location: Option<&str>,
) {
    let reason = match status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    };

    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );

    if let Some(location) = location {
        head.push_str(&format!("Location: {location}\r\n"));
    }

    head.push_str("\r\n");

    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/* ---------- 客户端：发给别的设备 ---------- */

pub fn send_text(
    addr: &str,
    port: u16,
    from: &str,
    from_id: &str,
    text: &str,
) -> std::io::Result<()> {
    let request = format!(
        "POST /api/text?from={}&id={} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        percent_encode(from),
        percent_encode(from_id),
        text.len(),
        text
    );

    post(addr, port, request.as_bytes())
}

/// 文件发送结果：对方接收、拒绝，或等太久
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileResult {
    Delivered,
    Declined,
    Timeout,
}

/// 两阶段发文件：先发提议，等对方点「接收」，再真正上传字节
pub fn send_file(
    addr: &str,
    port: u16,
    from: &str,
    from_id: &str,
    path: &Path,
) -> std::io::Result<FileResult> {
    let bytes = std::fs::read(path)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_owned());

    let offer = format!(
        "POST /api/offer?name={}&size={}&from={}&id={} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        percent_encode(&name),
        bytes.len(),
        percent_encode(from),
        percent_encode(from_id),
    );

    let reply = exchange(addr, port, offer.as_bytes())?;
    let token = json_field(&reply, "id")
        .ok_or_else(|| std::io::Error::other("对方没有返回文件接收凭据"))?;

    // 等对方在弹窗里点「接收」；期间每 400ms 问一次
    let deadline = Instant::now() + OFFER_WAIT;

    loop {
        if Instant::now() >= deadline {
            return Ok(FileResult::Timeout);
        }

        std::thread::sleep(Duration::from_millis(400));

        let probe = format!(
            "GET /api/offer?id={} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
            percent_encode(&token)
        );
        let reply = exchange(addr, port, probe.as_bytes())?;

        match json_field(&reply, "state").as_deref() {
            Some("accepted") => break,
            Some("rejected") | Some("missing") => return Ok(FileResult::Declined),
            _ => {}
        }
    }

    let mut request = format!(
        "POST /api/file?name={}&from={}&id={}&token={} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        percent_encode(&name),
        percent_encode(from),
        percent_encode(from_id),
        percent_encode(&token),
        bytes.len()
    )
    .into_bytes();

    request.extend_from_slice(&bytes);

    exchange(addr, port, &request)?;

    Ok(FileResult::Delivered)
}

/// 发一条请求并读回响应全文（状态行 + 头 + 体都保留，调用方自己找字段）
fn exchange(addr: &str, port: u16, request: &[u8]) -> std::io::Result<String> {
    let target = format!("{addr}:{port}");
    let socket = target.to_socket_addrs()?;
    let mut last = None;

    for candidate in socket {
        match TcpStream::connect_timeout(&candidate, Duration::from_secs(5)) {
            Ok(mut stream) => {
                stream.set_write_timeout(Some(Duration::from_secs(30)))?;
                stream.set_read_timeout(Some(Duration::from_secs(10)))?;
                stream.write_all(request)?;
                stream.flush()?;

                let mut response = Vec::new();
                let _ = stream.read_to_end(&mut response);

                return Ok(String::from_utf8_lossy(&response).to_string());
            }
            Err(err) => last = Some(err),
        }
    }

    Err(last.unwrap_or_else(|| std::io::Error::other("解析不到地址")))
}

/// 从 `{"id":"abc"}` 里取一个字符串字段（只认本协议自己的响应，够用）
fn json_field(body: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = body.find(&needle)? + needle.len();
    let rest = &body[start..];

    Some(rest.split('"').next()?.to_owned())
}

fn post(addr: &str, port: u16, request: &[u8]) -> std::io::Result<()> {
    let target = format!("{addr}:{port}");
    let socket = target.to_socket_addrs()?;

    let mut last = None;

    for candidate in socket {
        match TcpStream::connect_timeout(&candidate, Duration::from_secs(5)) {
            Ok(mut stream) => {
                stream.set_write_timeout(Some(Duration::from_secs(30)))?;
                stream.write_all(request)?;
                stream.flush()?;

                let mut status = [0u8; 12];
                let _ = stream.read(&mut status);

                return Ok(());
            }
            Err(err) => last = Some(err),
        }
    }

    Err(last.unwrap_or_else(|| std::io::Error::other("解析不到地址")))
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();

    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }

    out
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }

        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }

        index += 1;
    }

    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_name_strips_paths() {
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name("C:\\Windows\\a.txt"), "C__Windows_a.txt");
        assert_eq!(safe_name("   "), "未命名");
    }

    #[test]
    fn unique_path_avoids_overwrite() {
        let dir = std::env::temp_dir().join(format!("ls-transfer-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);

        let first = unique_path(&dir, "报告.pdf");
        std::fs::write(&first, b"x").unwrap();

        let second = unique_path(&dir, "报告.pdf");

        assert_ne!(first, second);
        assert!(second.to_string_lossy().contains("(2)"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn percent_roundtrip() {
        let raw = "晓伟的 MacBook #1";

        assert_eq!(percent_decode(&percent_encode(raw)), raw);
    }

    #[test]
    fn json_field_reads_our_own_replies() {
        let body = "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true,\"id\":\"1a2b\"}";

        assert_eq!(json_field(body, "id").as_deref(), Some("1a2b"));
        assert_eq!(json_field(body, "state"), None);
    }

    #[test]
    fn offers_can_be_accepted_once() {
        let offers = offers();

        push_offer(
            &offers,
            Offer {
                id: "t1".into(),
                name: "报告.pdf".into(),
                size: 12,
                from: "手机".into(),
                from_id: String::new(),
                at: Instant::now(),
                state: Decision::Pending,
            },
        );

        assert_eq!(pending(&offers).len(), 1);
        assert_eq!(offer_state(&offers, "t1"), "pending");

        decide(&offers, "t1", true);

        assert!(pending(&offers).is_empty(), "接收后不再对待确认列表展示");
        assert_eq!(offer_state(&offers, "t1"), "accepted");

        close_offer(&offers, "t1");
        assert_eq!(offer_state(&offers, "t1"), "missing");
    }

    fn free_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.local_addr().unwrap().port()
    }

    /// 起一个接收端，等提议出现后 `accept` 决定，返回发送线程的结论
    fn run_offer(accept: bool) -> (FileResult, Vec<Item>, PathBuf, tempfile::TempDir) {
        let port = free_port();
        let inbox = inbox();
        let offers = offers();
        let dir = tempfile::tempdir().unwrap();
        let download = dir.path().join("downloads");
        let _server = serve(
            Arc::clone(&inbox),
            Arc::clone(&offers),
            download.clone(),
            port,
        )
        .unwrap();

        let source = dir.path().join("src").join("报告.txt");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"hello").unwrap();

        let sender = std::thread::spawn(move || {
            send_file("127.0.0.1", port, "晓伟", "dev1", &source)
        });

        let mut id = None;

        for _ in 0..100 {
            if let Some(offer) = pending(&offers).first() {
                id = Some(offer.id.clone());

                break;
            }

            std::thread::sleep(Duration::from_millis(50));
        }

        let id = id.expect("发送方必须先产生一条待确认提议");
        decide(&offers, &id, accept);

        let result = sender.join().unwrap().unwrap();
        let items = inbox.lock().unwrap().clone();

        (result, items, download, dir)
    }

    #[test]
    fn file_waits_for_accept_before_upload() {
        let (result, items, download, _guard) = run_offer(true);

        assert_eq!(result, FileResult::Delivered);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "报告.txt");
        assert_eq!(
            std::fs::read(download.join("报告.txt")).unwrap(),
            b"hello",
            "接收后才落盘，内容要完整"
        );
    }

    #[test]
    fn declined_file_never_lands_on_disk() {
        let (result, items, download, _guard) = run_offer(false);

        assert_eq!(result, FileResult::Declined);
        assert!(items.is_empty());
        assert!(!download.join("报告.txt").exists(), "拒绝后不应写文件");
    }
}
