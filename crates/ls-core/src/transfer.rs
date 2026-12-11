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

use crate::webpeers::WebHub;
use ls_proto::WebPeer;

/// 联系人镜像的一条：界面线程写入，传输线程读取，供 H5 的 `/api/peers`、`/api/relay` 用
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorPeer {
    pub id: String,
    pub name: String,
    /// 平台键，如 `windows` / `web-mobile`（`web-` 前缀即网页设备）
    pub platform: String,
    pub ip: String,
    pub port: u16,
    pub online: bool,
}

/// 发现表的只读镜像；`serve` 只读它，界面线程负责刷新
pub type PeerMirror = Arc<Mutex<Vec<MirrorPeer>>>;

pub fn mirror() -> PeerMirror {
    Arc::new(Mutex::new(Vec::new()))
}

/// 整表覆盖（500ms 一轮，不做增量）
pub fn set_mirror(mirror: &PeerMirror, peers: Vec<MirrorPeer>) {
    if let Ok(mut list) = mirror.lock() {
        *list = peers;
    }
}

/// 本机 X25519 密钥对（hex）：传给 serve 后，/api/text 的 E2E 解密、
/// /api/poll 对网页设备的加密下发、/m 页面注入宿主公钥都靠它
#[derive(Debug, Clone)]
pub struct CryptoKeys {
    pub sk: String,
    pub pk: String,
}

/// 在 `port` 上收东西；`download_dir` 是文件落盘目录。
/// `keys` 是本机 X25519 密钥对：桌面 E2E 解密与网页设备加密下发都用它
pub fn serve(
    inbox: Inbox,
    offers: Offers,
    web: WebHub,
    mirror: PeerMirror,
    download_dir: PathBuf,
    port: u16,
    keys: Option<CryptoKeys>,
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
                        let web = web.clone();
                        let mirror = Arc::clone(&mirror);
                        let dir = download_dir.clone();
                        let keys = keys.clone();

                        std::thread::spawn(move || {
                            handle(stream, inbox, offers, web, mirror, dir, keys)
                        });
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

fn handle(
    mut stream: TcpStream,
    inbox: Inbox,
    offers: Offers,
    web: WebHub,
    mirror: PeerMirror,
    dir: PathBuf,
    keys: Option<CryptoKeys>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let Some(request) = read_request(&mut stream) else {
        return;
    };

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => respond(&mut stream, 302, "text/plain; charset=utf-8", b"", Some("/m")),
        ("GET", "/m") => {
            // 宿主公钥进页面：浏览器拿它做 X25519 协商，老页面没有这个变量走明文
            let host_pk = keys.as_ref().map(|k| k.pk.as_str()).unwrap_or("");
            let mut page = format!(r#"<script>window.__LS_HOST_PK="{host_pk}"</script>"#);

            // 页面初始文案是中文，语言先按 Accept-Language（浏览器网页语言列表）定，
            // 脚本里没有再退到 navigator.language
            if let Some(lang) = request.header("accept-language").as_deref().and_then(page_lang) {
                page.push_str(&format!(r#"<script>window.__LS_LANG="{lang}"</script>"#));
            }

            page.push_str(ls_web::INDEX);

            respond(&mut stream, 200, "text/html; charset=utf-8", page.as_bytes(), None);
        }
        ("POST", "/api/text") => {
            let mut text = String::from_utf8_lossy(&request.body).trim().to_owned();

            // 端到端密文：用发送方公钥（查询参数 pk）+ 本机私钥解出；
            // 解不开/缺材料保持原文，界面上不至于丢消息
            if text.starts_with(crate::crypto::MARKER) {
                if let (Some(keys), Some(pk)) = (keys.as_ref(), request.query("pk").as_deref()) {
                    if let Some(key) = crate::crypto::shared_key(&keys.sk, pk) {
                        if let Some(decrypted) = crate::crypto::open(&key, &text) {
                            text = decrypted;
                        }
                    }
                }
            }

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
        // 网页设备注册/心跳：id 是浏览器指纹，device 是 mobile|pad，pk 是浏览器 X25519 公钥
        ("POST", "/api/hello") => {
            let id = request.query("id").unwrap_or_default();
            let name = request
                .query("name")
                .unwrap_or_else(|| "手机".to_owned())
                .chars()
                .take(24)
                .collect();
            let device = match request.query("device").as_deref() {
                Some("pad") => "pad".to_owned(),
                _ => "mobile".to_owned(),
            };

            web.set_pk(&id, &request.query("pk").unwrap_or_default());
            web.register(WebPeer { id, name, device });
            respond(&mut stream, 200, "application/json", br#"{"ok":true}"#, None);
        }
        // 桌面→网页：消息暂存在宿主，等手机轮询取走；mid 是发送端消息 id，供去重
        ("POST", "/api/push") => {
            let id = request.query("id").unwrap_or_default();
            let mid = request.query("mid").unwrap_or_default();
            let from = request.query("from").unwrap_or_else(|| "电脑".to_owned());
            let text = String::from_utf8_lossy(&request.body).trim().to_owned();

            if id.is_empty() || text.is_empty() {
                respond(&mut stream, 400, "application/json", br#"{"ok":false}"#, None);
                return;
            }

            let seq = web.push(&id, &mid, from, text);
            let body = format!(r#"{{"ok":true,"seq":{seq}}}"#);
            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
        ("GET", "/api/poll") => {
            let id = request.query("id").unwrap_or_default();
            let since = request
                .query("since")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            let (next, msgs) = web.poll(&id, since);

            // 浏览器注册过公钥 → 用协商密钥加密下发；老页面没有公钥，明文回退
            let web_key = keys.as_ref().and_then(|k| {
                web.pk_of(&id)
                    .and_then(|pk| crate::crypto::shared_key(&k.sk, &pk))
            });

            let list: Vec<String> = msgs
                .iter()
                .map(|msg| {
                    let text = match web_key {
                        Some(key) => crate::crypto::seal(&key, &msg.text)
                            .unwrap_or_else(|| msg.text.clone()),
                        None => msg.text.clone(),
                    };

                    format!(
                        r#"{{"id":"{}","from":"{}","text":"{}"}}"#,
                        json_escape(&msg.id),
                        json_escape(&msg.from),
                        json_escape(&text)
                    )
                })
                .collect();
            let body = format!(r#"{{"ok":true,"next":{next},"msgs":[{}]}}"#, list.join(","));

            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
        // 发送端查询：seq 及之前的消息是否已被手机取走
        ("GET", "/api/acked") => {
            let id = request.query("id").unwrap_or_default();
            let seq = request
                .query("seq")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            let delivered = web.acked(&id) >= seq;
            let body = format!(r#"{{"ok":true,"delivered":{delivered}}}"#);

            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
        // H5 联系人列表：把发现表镜像吐出去，网页端复用桌面端的联系人视图
        ("GET", "/api/peers") => {
            let list = mirror.lock().map(|l| l.clone()).unwrap_or_default();
            let items: Vec<String> = list
                .iter()
                .map(|p| {
                    format!(
                        r#"{{"id":"{}","name":"{}","platform":"{}","online":{}}}"#,
                        json_escape(&p.id),
                        json_escape(&p.name),
                        json_escape(&p.platform),
                        p.online
                    )
                })
                .collect();
            let body = format!(r#"{{"ok":true,"peers":[{}]}}"#, items.join(","));

            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
        // H5 会话发消息：宿主代转——网页设备走 web.push，桌面设备走 send_text
        ("POST", "/api/relay") => {
            let to = request.query("to").unwrap_or_default();
            let from = request.query("from").unwrap_or_else(|| "手机".to_owned());
            let from_id = request.query("id").unwrap_or_default();
            let mut text = String::from_utf8_lossy(&request.body).trim().to_owned();

            // 浏览器密文：用它的公钥 + 本机私钥解出；老页面是明文
            if text.starts_with(crate::crypto::MARKER) {
                if let Some(keys) = keys.as_ref() {
                    if let Some(pk) = web.pk_of(&from_id) {
                        if let Some(key) = crate::crypto::shared_key(&keys.sk, &pk) {
                            if let Some(decrypted) = crate::crypto::open(&key, &text) {
                                text = decrypted;
                            }
                        }
                    }
                }
            }

            if to.is_empty() || text.is_empty() {
                respond(&mut stream, 400, "application/json", br#"{"ok":false}"#, None);
                return;
            }

            let entry = mirror
                .lock()
                .ok()
                .and_then(|l| l.iter().find(|p| p.id == to).cloned());

            let mid = request.query("mid").unwrap_or_default();

            let ok = match entry {
                Some(peer) if peer.platform.starts_with("web-") => {
                    web.push(&to, &mid, from, text);
                    true
                }
                Some(peer) => {
                    let port = if peer.port == 0 { PORT } else { peer.port };

                    send_text(&peer.ip, port, &from, &from_id, &text, "").is_ok()
                }
                // 镜像里没有：多半是同一宿主上的另一台网页设备，直接暂存
                None => {
                    web.push(&to, &mid, from, text);
                    true
                }
            };

            let body = format!(r#"{{"ok":{ok}}}"#);
            respond(&mut stream, 200, "application/json", body.as_bytes(), None);
        }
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
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    /// 请求头取值（名字大小写不敏感）
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }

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
    let mut headers = Vec::new();

    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_owned();

            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }

            headers.push((name, value.trim().to_owned()));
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
        headers,
        body,
    })
}

/// Accept-Language → 页面语言：取权重最高的第一项，zh* 算中文，其余非空算英文
fn page_lang(header: &str) -> Option<&'static str> {
    let first = header.split(',').next()?.split(';').next()?.trim().to_lowercase();

    if first.is_empty() {
        return None;
    }

    Some(if first.starts_with("zh") { "zh" } else { "en" })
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
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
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
    pk: &str,
) -> std::io::Result<()> {
    // pk 非空时随请求带上：接收端用它派生对称密钥解 LSE1: 密文
    let pk_param = if pk.is_empty() {
        String::new()
    } else {
        format!("&pk={}", percent_encode(pk))
    };
    let request = format!(
        "POST /api/text?from={}&id={}{} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        percent_encode(from),
        percent_encode(from_id),
        pk_param,
        text.len(),
        text
    );

    post(addr, port, request.as_bytes())
}

/// 桌面→网页设备：消息打到宿主的 `/api/push`，手机轮询取走。
/// 返回宿主分配的序号，配合 `query_acked` 判断是否已被取走
pub fn send_text_web(
    addr: &str,
    port: u16,
    web_id: &str,
    mid: &str,
    from: &str,
    text: &str,
) -> std::io::Result<u64> {
    let request = format!(
        "POST /api/push?id={}&mid={}&from={} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        percent_encode(web_id),
        percent_encode(mid),
        percent_encode(from),
        text.len(),
        text
    );

    let reply = exchange(addr, port, request.as_bytes())?;

    json_num(&reply, "seq").ok_or_else(|| std::io::Error::other("宿主没有返回序号"))
}

/// 查询某台网页设备是否已取走 `seq` 及之前的消息；查不到按未送达算
pub fn query_acked(addr: &str, port: u16, web_id: &str, seq: u64) -> bool {
    let request = format!(
        "GET /api/acked?id={}&seq={seq} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
        percent_encode(web_id),
    );

    match exchange(addr, port, request.as_bytes()) {
        Ok(body) => body.contains("\"delivered\":true"),
        Err(_) => false,
    }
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

/// 数字字段：`"seq":12`
fn json_num(body: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\":");
    let start = body.find(&needle)? + needle.len();
    let digits = body[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect::<String>();

    digits.parse().ok()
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

/// 塞进 JSON 字符串字段前转义（只处理我们可能遇到的字符）
fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());

    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }

    out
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
            WebHub::new(),
            mirror(),
            download.clone(),
            port,
            None,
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
    fn web_hello_push_poll_roundtrip() {
        let port = free_port();
        let dir = tempfile::tempdir().unwrap();
        let _server = serve(
            inbox(),
            offers(),
            WebHub::new(),
            mirror(),
            dir.path().join("downloads"),
            port,
            None,
        )
        .unwrap();

        let seq =
            send_text_web("127.0.0.1", port, "web-abc", "m-1", "客厅台式", "你好手机").unwrap();
        assert_eq!(seq, 1);

        // 取走前不该算送达
        assert!(!query_acked("127.0.0.1", port, "web-abc", seq));

        let poll = format!("GET /api/poll?id=web-abc&since=0 HTTP/1.1\r\nHost: x\r\n\r\n");
        let reply = exchange("127.0.0.1", port, poll.as_bytes()).unwrap();

        assert!(reply.contains("\"ok\":true"));
        assert!(reply.contains("客厅台式"));
        assert!(reply.contains("你好手机"));
        assert!(reply.contains("\"id\":\"m-1\""), "poll 要带消息 id 供去重");

        // 手机取走后 acked 应推进
        assert!(query_acked("127.0.0.1", port, "web-abc", seq));

        // 取走后再轮询不该重复
        let again = format!("GET /api/poll?id=web-abc&since={seq} HTTP/1.1\r\nHost: x\r\n\r\n");
        let reply2 = exchange("127.0.0.1", port, again.as_bytes()).unwrap();

        assert!(!reply2.contains("你好手机"));
    }

    #[test]
    fn peers_and_relay_roundtrip() {
        let port = free_port();
        let dir = tempfile::tempdir().unwrap();
        let hub = WebHub::new();
        let mir = mirror();
        set_mirror(
            &mir,
            vec![
                MirrorPeer {
                    id: "dev-1".into(),
                    name: "客厅台式".into(),
                    platform: "windows".into(),
                    ip: "127.0.0.1".into(),
                    port,
                    online: true,
                },
                MirrorPeer {
                    id: "web-x".into(),
                    name: "活泼小鹿".into(),
                    platform: "web-mobile".into(),
                    ip: String::new(),
                    port: 0,
                    online: true,
                },
            ],
        );
        let _server = serve(
            inbox(),
            offers(),
            hub.clone(),
            mir,
            dir.path().join("downloads"),
            port,
            None,
        )
        .unwrap();

        let reply = exchange(
            "127.0.0.1",
            port,
            b"GET /api/peers HTTP/1.1\r\nHost: x\r\n\r\n",
        )
        .unwrap();

        assert!(reply.contains("\"ok\":true"));
        assert!(reply.contains("客厅台式"));
        assert!(reply.contains("web-mobile"));

        // 转发到网页设备：进宿主暂存箱，手机轮询能取到
        let relay = "POST /api/relay?to=web-x&from=%E5%AE%A2%E5%8E%85&id=dev-1 HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 6\r\nConnection: close\r\n\r\n你好";
        let reply = exchange("127.0.0.1", port, relay.as_bytes()).unwrap();

        assert!(reply.contains("\"ok\":true"));

        let (seq, msgs) = hub.poll("web-x", 0);

        assert_eq!(seq, 1);
        assert_eq!(msgs[0].from, "客厅");
        assert_eq!(msgs[0].text, "你好");
    }

    #[test]
    fn page_lang_follows_first_accept_language() {
        assert_eq!(page_lang("en-US,en;q=0.9,zh-CN;q=0.8"), Some("en"));
        assert_eq!(page_lang("zh-CN,zh;q=0.9"), Some("zh"));
        assert_eq!(page_lang("zh-TW"), Some("zh"));
        assert_eq!(page_lang(""), None);
    }

    /// 端到端加密文字：发送方封密文带公钥，接收方用私钥解出明文
    #[test]
    fn encrypted_text_roundtrip() {
        let port = free_port();
        let inbox = inbox();
        let dir = tempfile::tempdir().unwrap();
        let (sk_sender, pk_sender) = crate::crypto::keypair();
        let (sk_receiver, pk_receiver) = crate::crypto::keypair();
        let _server = serve(
            Arc::clone(&inbox),
            offers(),
            WebHub::new(),
            mirror(),
            dir.path().join("downloads"),
            port,
            Some(CryptoKeys {
                sk: sk_receiver,
                pk: pk_receiver.clone(),
            }),
        )
        .unwrap();

        // 发送方用自己的私钥 + 对方公钥派生密钥，封出密文
        let key = crate::crypto::shared_key(&sk_sender, &pk_receiver).unwrap();
        let sealed = crate::crypto::seal(&key, "悄悄话").unwrap();
        send_text("127.0.0.1", port, "甲", "dev-a", &sealed, &pk_sender).unwrap();

        for _ in 0..100 {
            let items = inbox.lock().unwrap();

            if !items.is_empty() {
                assert_eq!(items[0].text, "悄悄话", "接收端要能解出明文");
                return;
            }

            drop(items);
            std::thread::sleep(Duration::from_millis(20));
        }

        panic!("加密消息没到达");
    }

    /// 网页链路加密：浏览器注册公钥后 poll 下发密文、relay 收密文解出明文
    #[test]
    fn web_leg_encrypts_for_browser() {
        let port = free_port();
        let dir = tempfile::tempdir().unwrap();
        let (sk_host, pk_host) = crate::crypto::keypair();
        let (sk_browser, pk_browser) = crate::crypto::keypair();
        let hub = WebHub::new();
        hub.set_pk("web-enc", &pk_browser);
        hub.register(WebPeer {
            id: "web-enc".into(),
            name: "手机".into(),
            device: "mobile".into(),
        });
        let _server = serve(
            inbox(),
            offers(),
            hub.clone(),
            mirror(),
            dir.path().join("downloads"),
            port,
            Some(CryptoKeys {
                sk: sk_host.clone(),
                pk: pk_host.clone(),
            }),
        )
        .unwrap();

        let browser_key = crate::crypto::shared_key(&sk_browser, &pk_host).unwrap();

        // 宿主暂存一条给浏览器：poll 下发应是密文，浏览器能解
        hub.push("web-enc", "m-1", "电脑".into(), "机密".into());

        let reply = exchange(
            "127.0.0.1",
            port,
            b"GET /api/poll?id=web-enc&since=0 HTTP/1.1\r\nHost: x\r\n\r\n",
        )
        .unwrap();

        assert!(reply.contains("LSE1:"), "下发应加密：{reply}");

        let start = reply.find("LSE1:").unwrap();
        let end = reply[start..].find('"').unwrap() + start;
        let payload = &reply[start..end];

        assert_eq!(crate::crypto::open(&browser_key, payload).as_deref(), Some("机密"));

        // 浏览器发密文：宿主解出明文代转（镜像里没有 → 暂存给另一台网页设备）
        let sealed = crate::crypto::seal(&browser_key, "回复").unwrap();
        let relay = format!(
            "POST /api/relay?to=web-other&from=%E6%89%8B%E6%9C%BA&id=web-enc HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            sealed.len(),
            sealed
        );
        let reply = exchange("127.0.0.1", port, relay.as_bytes()).unwrap();

        assert!(reply.contains("\"ok\":true"));

        let (_, msgs) = hub.poll("web-other", 0);

        assert_eq!(msgs[0].text, "回复");
    }

    #[test]
    fn declined_file_never_lands_on_disk() {
        let (result, items, download, _guard) = run_offer(false);

        assert_eq!(result, FileResult::Declined);
        assert!(items.is_empty());
        assert!(!download.join("报告.txt").exists(), "拒绝后不应写文件");
    }
}
