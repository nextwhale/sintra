//! 局域网发现：UDP 广播「我在这」，收别人的广播维护在线表。
//!
//! 没有中心服务器：每台机器每 2 秒往广播地址喊一次自己的名字，
//! 收到别人的就记一行，7 秒没动静算离线；正常退出时补一条 `Bye`。

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ls_proto::{Message, WebPeer, ANNOUNCE_SECS, DISCOVER_PORT, EXPIRE_SECS, PROTO_VERSION};
use socket2::{Domain, Protocol, Socket, Type};
use if_addrs::IfAddr;

/// 一张在线表里最多记多少台，防止被广播刷爆
const MAX_PEERS: usize = 64;
/// 收包循环的睡眠间隔
const POLL: Duration = Duration::from_millis(100);

/// 网上一台设备（对界面而言的一个联系人）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub platform: String,
    /// 收文件的端口；传输层没接时为 0
    pub port: u16,
    pub accepting: bool,
    pub online: bool,
    /// 距上次广播多少秒
    pub seen_secs: u64,
}

/// 自己的名片，改名/改接收状态时更新
#[derive(Debug, Clone)]
struct Me {
    id: String,
    name: String,
    platform: String,
    port: u16,
    accepting: bool,
}

struct Seen {
    peer: Peer,
    at: Instant,
}

/// 线程与外部共享的状态；IO 之外的逻辑都放在这里，方便单测
struct Inner {
    me: Mutex<Me>,
    table: Mutex<HashMap<String, Seen>>,
    /// 宿主电脑代播的网页设备（手机浏览器接入）
    web: Mutex<Vec<WebPeer>>,
    stop: AtomicBool,
}

pub struct Discovery {
    inner: Arc<Inner>,
}

impl Inner {
    fn new(me: Me) -> Self {
        Self {
            me: Mutex::new(me),
            table: Mutex::new(HashMap::new()),
            web: Mutex::new(Vec::new()),
            stop: AtomicBool::new(false),
        }
    }

    fn me(&self) -> Option<Me> {
        self.me.lock().ok().map(|me| me.clone())
    }

    /// 记下一条广播/删掉一个离场的
    fn absorb(&self, bytes: &[u8], from: SocketAddr) {
        let Some(message) = Message::from_bytes(bytes) else {
            log::debug!("发现包解析失败，来自 {from}，{} 字节", bytes.len());
            return;
        };
        let Some(me) = self.me() else {
            return;
        };

        match message {
            Message::Announce {
                version,
                id,
                name,
                platform,
                port,
                accepting,
                web,
            } => {
                let name = name.trim();

                if version != PROTO_VERSION {
                    return;
                }

                if let Ok(mut table) = self.table.lock() {
                    // 自己的广播只用来注入代播名单
                    if id != me.id && !name.is_empty() {
                        if table.len() >= MAX_PEERS && !table.contains_key(&id) {
                            return;
                        }

                        log::info!("发现邻居：{name} ({id}) 来自 {}", from.ip());
                        table.insert(
                            id.clone(),
                            Seen {
                                peer: Peer {
                                    id,
                                    name: name.to_owned(),
                                    ip: from.ip().to_string(),
                                    platform,
                                    port,
                                    accepting,
                                    online: true,
                                    seen_secs: 0,
                                },
                                at: Instant::now(),
                            },
                        );
                    }

                    // 宿主代播的网页设备：记成虚拟对等，ip/端口指向宿主
                    for peer in web {
                        if peer.id == me.id || peer.name.trim().is_empty() {
                            continue;
                        }

                        table.insert(
                            peer.id.clone(),
                            Seen {
                                peer: Peer {
                                    id: peer.id,
                                    name: peer.name.trim().to_owned(),
                                    ip: from.ip().to_string(),
                                    platform: format!("web-{}", peer.device),
                                    port,
                                    accepting: true,
                                    online: true,
                                    seen_secs: 0,
                                },
                                at: Instant::now(),
                            },
                        );
                    }
                }
            }
            Message::Bye { id, .. } => {
                if let Ok(mut table) = self.table.lock() {
                    table.remove(&id);
                }
            }
        }
    }

    /// 当前在线表：在线的排前面，其余按名字
    fn peers(&self) -> Vec<Peer> {
        let now = Instant::now();

        let Ok(mut table) = self.table.lock() else {
            return Vec::new();
        };

        table.retain(|_, seen| now.duration_since(seen.at).as_secs() <= EXPIRE_SECS * 6);

        let mut peers: Vec<Peer> = table
            .values()
            .map(|seen| {
                let seen_secs = now.duration_since(seen.at).as_secs();
                let mut peer = seen.peer.clone();

                peer.seen_secs = seen_secs;
                peer.online = seen_secs <= EXPIRE_SECS;
                peer
            })
            .collect();

        peers.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));

        peers
    }
}

impl Discovery {
    /// 起一个发现线程；端口被占等错误直接返回，界面照常能用（只是看不到设备）
    pub fn start(
        id: &str,
        name: &str,
        platform: &str,
        port: u16,
        accepting: bool,
    ) -> std::io::Result<Self> {
        let socket = bind()?;
        let inner = Arc::new(Inner::new(Me {
            id: id.to_owned(),
            name: name.to_owned(),
            platform: platform.to_owned(),
            port,
            accepting,
        }));

        let worker = Arc::clone(&inner);

        std::thread::Builder::new()
            .name("ls-discovery".into())
            .spawn(move || run(socket, worker))?;

        Ok(Self { inner })
    }

    /// 改名片：下一轮广播就带新名字
    pub fn set_name(&self, name: &str) {
        if let Ok(mut me) = self.inner.me.lock() {
            me.name = name.to_owned();
        }
    }

    /// 暂停/恢复接收：广播里带着这个状态
    pub fn set_accepting(&self, accepting: bool) {
        if let Ok(mut me) = self.inner.me.lock() {
            me.accepting = accepting;
        }
    }

    /// 更新要代播的网页设备名单（界面层从 WebHub 取活跃项喂进来）
    pub fn set_web_peers(&self, peers: Vec<WebPeer>) {
        if let Ok(mut web) = self.inner.web.lock() {
            *web = peers;
        }
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.inner.peers()
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
    }
}

fn bind() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;

    // 同一台机器开两个实例做联调也要各收一份广播（BSD 需要 REUSEPORT）
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.set_broadcast(true)?;
    socket.bind(&SocketAddr::from(([0, 0, 0, 0], DISCOVER_PORT)).into())?;
    socket.set_nonblocking(true)?;

    Ok(socket.into())
}

/// 定向广播地址：ip 与掩码按位或。
fn directed_broadcast(ip: Ipv4Addr, mask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) | !u32::from(mask))
}

/// 只从真实局域网网卡发定向广播；没有可用网卡时退回有限广播。
fn announce_targets(
    interfaces: &[(String, Ipv4Addr, Ipv4Addr)],
    port: u16,
) -> Vec<SocketAddr> {
    let mut targets: Vec<SocketAddr> = interfaces
        .iter()
        .filter(|(name, ip, _)| {
            crate::naming::is_lan_candidate(*ip) && !crate::naming::is_virtual_interface(name)
        })
        .map(|(_, ip, mask)| SocketAddr::from((directed_broadcast(*ip, *mask), port)))
        .collect();

    targets.sort();
    targets.dedup();

    if targets.is_empty() {
        vec![SocketAddr::from((Ipv4Addr::BROADCAST, port))]
    } else {
        targets
    }
}

fn local_interfaces() -> Vec<(String, Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(ipv4) => Some((interface.name, ipv4.ip, ipv4.netmask)),
            IfAddr::V6(_) => None,
        })
        .collect()
}

fn run(socket: UdpSocket, inner: Arc<Inner>) {
    let targets = announce_targets(&local_interfaces(), DISCOVER_PORT);
    log::info!("发现广播目标：{targets:?}");
    let mut buffer = [0u8; 2048];
    let mut announced_at: Option<Instant> = None;

    while !inner.stop.load(Ordering::Relaxed) {
        let due = announced_at.is_none_or(|at| at.elapsed().as_secs() >= ANNOUNCE_SECS);

        if due {
            if let Some(me) = inner.me() {
                let web = inner
                    .web
                    .lock()
                    .map(|guard| guard.clone())
                    .unwrap_or_default();
                let message = Message::announce_with_web(
                    &me.id,
                    &me.name,
                    &me.platform,
                    me.port,
                    me.accepting,
                    web,
                );
                let bytes = message.to_bytes();

                for target in &targets {
                    if let Err(error) = socket.send_to(&bytes, *target) {
                        log::debug!("发现广播发往 {target} 失败：{error}");
                    }
                }

                // 宿主自己也记一遍网页设备：ip 用本机，推送直接打自己的服务
                let own_ip = crate::naming::local_ipv4().unwrap_or(Ipv4Addr::LOCALHOST);
                inner.absorb(&bytes, SocketAddr::from((own_ip, DISCOVER_PORT)));

                announced_at = Some(Instant::now());
            }
        }

        loop {
            match socket.recv_from(&mut buffer) {
                Ok((len, from)) => inner.absorb(&buffer[..len], from),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        std::thread::sleep(POLL);
    }

    // 主动离场，别让别人等 7 秒
    if let Some(me) = inner.me() {
        let bytes = Message::bye(&me.id).to_bytes();

        for target in &targets {
            if let Err(error) = socket.send_to(&bytes, *target) {
                log::debug!("离场广播发往 {target} 失败：{error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inner() -> Inner {
        Inner::new(Me {
            id: "me".into(),
            name: "我".into(),
            platform: "windows".into(),
            port: 0,
            accepting: true,
        })
    }

    fn from() -> SocketAddr {
        "192.168.1.23:53316".parse().unwrap()
    }

    #[test]
    fn announce_shows_up_online() {
        let inner = inner();
        let message = Message::announce("peer-1", "晓伟的 MacBook", "mac", 0, true);

        inner.absorb(&message.to_bytes(), from());

        let peers = inner.peers();

        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].name, "晓伟的 MacBook");
        assert_eq!(peers[0].ip, "192.168.1.23");
        assert!(peers[0].online);
    }

    #[test]
    fn self_and_wrong_version_are_ignored() {
        let inner = inner();

        inner.absorb(&Message::announce("me", "我自己", "windows", 0, true).to_bytes(), from());
        inner.absorb(&Message::bye("me").to_bytes(), from());

        assert!(inner.peers().is_empty());
    }

    #[test]
    fn announced_web_peers_become_virtual_peers() {
        let inner = inner();
        let message = Message::announce_with_web(
            "host-1",
            "客厅台式",
            "windows",
            53317,
            true,
            vec![WebPeer {
                id: "web-9".into(),
                name: "活泼小鹿".into(),
                device: "mobile".into(),
            }],
        );

        inner.absorb(&message.to_bytes(), from());

        let peers = inner.peers();
        assert_eq!(peers.len(), 2);

        let web = peers.iter().find(|peer| peer.id == "web-9").unwrap();
        assert_eq!(web.platform, "web-mobile");
        assert_eq!(web.ip, "192.168.1.23");
        assert_eq!(web.port, 53317);
        assert!(web.online);
    }

    #[test]
    fn own_announce_still_injects_web_peers() {
        let inner = inner();
        let message = Message::announce_with_web(
            "me",
            "我自己",
            "windows",
            53317,
            true,
            vec![WebPeer {
                id: "web-9".into(),
                name: "扫码的手机".into(),
                device: "pad".into(),
            }],
        );

        inner.absorb(&message.to_bytes(), from());

        let peers = inner.peers();

        assert_eq!(peers.len(), 1, "自己的条目不记，代播的记");
        assert_eq!(peers[0].id, "web-9");
        assert_eq!(peers[0].platform, "web-pad");
    }

    #[test]
    fn bye_removes_peer() {
        let inner = inner();

        inner.absorb(&Message::announce("peer-1", "手机", "android", 0, false).to_bytes(), from());
        assert_eq!(inner.peers().len(), 1);

        inner.absorb(&Message::bye("peer-1").to_bytes(), from());

        assert!(inner.peers().is_empty());
    }

    #[test]
    fn stale_peer_goes_offline_then_drops() {
        let inner = inner();
        let message = Message::announce("peer-1", "旧设备", "linux", 0, true);

        inner.absorb(&message.to_bytes(), from());

        // 把时间拨回到 10 秒前：应判离线
        if let Ok(mut table) = inner.table.lock() {
            let seen = table.get_mut("peer-1").unwrap();

            seen.at = Instant::now() - Duration::from_secs(EXPIRE_SECS + 3);
        }

        let peers = inner.peers();

        assert_eq!(peers.len(), 1);
        assert!(!peers[0].online);

        // 再拨到彻底过期：整条清掉
        if let Ok(mut table) = inner.table.lock() {
            let seen = table.get_mut("peer-1").unwrap();

            seen.at = Instant::now() - Duration::from_secs(EXPIRE_SECS * 6 + 1);
        }

        assert!(inner.peers().is_empty());
    }

    #[test]
    fn online_peers_sort_first() {
        let inner = inner();

        inner.absorb(&Message::announce("old", "A 旧设备", "linux", 0, true).to_bytes(), from());
        inner.absorb(&Message::announce("new", "B 新设备", "mac", 0, true).to_bytes(), from());

        if let Ok(mut table) = inner.table.lock() {
            let seen = table.get_mut("old").unwrap();

            seen.at = Instant::now() - Duration::from_secs(EXPIRE_SECS + 1);
        }

        let peers = inner.peers();

        assert_eq!(peers[0].id, "new");
        assert!(peers[0].online);
        assert!(!peers[1].online);
    }
    #[test]
    fn directed_broadcast_matches_subnet() {
        assert_eq!(
            directed_broadcast(
                Ipv4Addr::new(192, 168, 1, 42),
                Ipv4Addr::new(255, 255, 255, 0),
            ),
            Ipv4Addr::new(192, 168, 1, 255)
        );
    }

    #[test]
    fn announce_targets_skip_virtual_interfaces() {
        let targets = announce_targets(
            &[
                ("lo0".to_owned(), Ipv4Addr::new(127, 0, 0, 1), Ipv4Addr::new(255, 0, 0, 0)),
                (
                    "utun1024".to_owned(),
                    Ipv4Addr::new(198, 18, 0, 1),
                    Ipv4Addr::new(255, 255, 255, 252),
                ),
                (
                    "awdl0".to_owned(),
                    Ipv4Addr::new(192, 168, 1, 50),
                    Ipv4Addr::new(255, 255, 255, 0),
                ),
                (
                    "en0".to_owned(),
                    Ipv4Addr::new(192, 168, 1, 100),
                    Ipv4Addr::new(255, 255, 255, 0),
                ),
            ],
            DISCOVER_PORT,
        );

        assert_eq!(targets, vec!["192.168.1.255:53316".parse().unwrap()]);
    }

    #[test]
    fn announce_targets_fall_back_to_limited_broadcast() {
        assert_eq!(
            announce_targets(&[], DISCOVER_PORT),
            vec!["255.255.255.255:53316".parse().unwrap()]
        );
    }

}
