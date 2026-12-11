//! 网段发现：为「连接网段」设置页找出候选网段。
//!
//! 两条来源，互补覆盖：
//! 1. 系统路由表：docker/VPN/双网卡产生的其他网段路由是现成的，零探测；
//! 2. 网关探测：对常见私网 /24 的 .1 做轻量 TCP 探测，连上或被拒都算「网关活着」，
//!    覆盖路由器串联、掩码不同但 /16 互通这类路由表里看不到的场景。
//!
//! 选中的网段由 discovery 周期性做单播 announce 扫描——对方收到单播与收到广播
//! 走同一条处理路径，天然兼容。

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use ls_proto::DISCOVER_PORT;
use if_addrs::IfAddr;

/// /24 掩码：网段统一收敛到 /24 粒度（扫描成本可控，254 包一段）
const NET24: u32 = 0xFFFF_FF00;

/// 探测网关用的端口：路由器管理页几乎必开 80；本应用端口顺带命中「网关就是一台对端」
const PROBE_PORTS: [u16; 2] = [80, DISCOVER_PORT];

/// 探测并发线程数与单个连接超时：约 5-10 秒扫完全部候选网关
const PROBE_WORKERS: usize = 96;
const PROBE_TIMEOUT: Duration = Duration::from_millis(900);

/* ---------- 网段解析与展示 ---------- */

/// RFC1918 私网判断：网段配置只认私有地址
fn is_private(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();

    a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
}

/// 解析成 /24 网络号：接受 `192.168.23.0/24`、`192.168.23.5`（按所在 /24 收敛）
pub fn parse_subnet(text: &str) -> Option<u32> {
    let base = text.split('/').next()?.trim();
    let ip: Ipv4Addr = base.parse().ok()?;

    if !is_private(ip) {
        return None;
    }

    Some(u32::from(ip) & NET24)
}

/// /24 网络号转展示文本
pub fn format_subnet(net: u32) -> String {
    format!("{}/24", Ipv4Addr::from(net))
}

/* ---------- 本机网段 ---------- */

/// 本机真实网卡的 /24 网段（排除回环与虚拟网卡），升序
pub fn own_segments() -> Vec<String> {
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        let mut nets: BTreeSet<u32> = interfaces
            .into_iter()
            .filter_map(|interface| match interface.addr {
                IfAddr::V4(v4) => {
                    if crate::naming::is_lan_candidate(v4.ip)
                        && !crate::naming::is_virtual_interface(&interface.name)
                    {
                        Some(u32::from(v4.ip) & NET24)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();

        nets.remove(&0u32); // 0.0.0.0 兜底
        return nets.into_iter().map(format_subnet).collect();
    }

    Vec::new()
}

/* ---------- 路由表候选 ---------- */

/// 系统路由表里的其他私有网段：docker 网桥、VPN、双网卡的路由是现成的
pub fn route_segments(own: &BTreeSet<u32>) -> Vec<String> {
    let mut nets: BTreeSet<u32> = parse_routes()
        .into_iter()
        .filter(|net| !own.contains(net))
        .collect();

    nets.remove(&0u32);
    nets.into_iter().map(format_subnet).collect()
}

#[cfg(windows)]
fn parse_routes() -> Vec<u32> {
    let Ok(output) = std::process::Command::new("route").args(["print", "-4"]).output() else {
        return Vec::new();
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut nets = Vec::new();

    // 行格式：目的地址 掩码 网关 接口 跃点
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dest), Some(mask)) = (parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(ip), Ok(mask)) = (dest.parse::<Ipv4Addr>(), mask.parse::<Ipv4Addr>()) else {
            continue;
        };

        // 掩码短于 /24 也收敛进所在 /24（docker 的 /16 取前 254 个地址那段）
        let net = (u32::from(ip) & u32::from(mask)) & NET24;

        if is_private(Ipv4Addr::from(net)) {
            nets.push(net);
        }
    }

    nets
}

#[cfg(target_os = "macos")]
fn parse_routes() -> Vec<u32> {
    let Ok(output) = std::process::Command::new("netstat")
        .args(["-rn", "-f", "inet"])
        .output()
    else {
        return Vec::new();
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut nets = Vec::new();

    // 目的地可能是 `192.168.23/24`、`10.0.0.0/8` 这类缩写
    for line in text.lines() {
        let Some(token) = line.split_whitespace().next() else {
            continue;
        };

        let (base, prefix) = match token.split_once('/') {
            Some((base, prefix)) => (base, prefix),
            None => continue,
        };

        let Ok(ip) = base.parse::<Ipv4Addr>() else {
            continue;
        };
        let Ok(prefix) = prefix.parse::<u8>() else {
            continue;
        };

        if prefix >= 24 && is_private(ip) {
            nets.push(u32::from(ip) & NET24);
        }
    }

    nets
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn parse_routes() -> Vec<u32> {
    parse_proc_route()
}

#[cfg(target_env = "ohos")]
fn parse_routes() -> Vec<u32> {
    parse_proc_route()
}

#[cfg(any(target_os = "linux", target_env = "ohos"))]
fn parse_proc_route() -> Vec<u32> {
    let Ok(text) = std::fs::read_to_string("/proc/net/route") else {
        return Vec::new();
    };

    let mut nets = Vec::new();

    // 字段是小端十六进制：destination / gateway / flags / ... / mask
    for line in text.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();

        if parts.len() < 8 {
            continue;
        }

        let (Ok(dest), Ok(mask)) = (
            u32::from_str_radix(parts[1], 16),
            u32::from_str_radix(parts[7], 16),
        ) else {
            continue;
        };

        let (dest, mask) = (dest.swap_bytes(), mask.swap_bytes());
        let ip = Ipv4Addr::from((dest & mask) & NET24);

        if mask != 0 && is_private(ip) {
            nets.push(u32::from(ip));
        }
    }

    nets
}

/* ---------- 网关探测 ---------- */

/// RFC1918 常见 /24 的网关 .1，排除本机网段
fn candidate_gateways(own: &BTreeSet<u32>) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    let mut ranges: Vec<(u8, u8)> = vec![(192, 168)];

    for b in 16..=31 {
        ranges.push((172, b));
    }

    for b in 0..=255u8 {
        ranges.push((10, b));
    }

    for (a, b) in ranges {
        let ip = Ipv4Addr::new(a, b, 0, 1);

        if !own.contains(&(u32::from(ip) & NET24)) {
            out.push(ip);
        }
    }

    out
}

/// 探测可达网段：候选网关的 80/本应用端口「连上或被拒」都算网关活着。
/// 返回排除本机网段后的候选 /24 列表，升序。
pub fn probe_segments(own: &[String]) -> Vec<String> {
    let own_set: BTreeSet<u32> = own.iter().filter_map(|text| parse_subnet(text)).collect();
    let gateways = candidate_gateways(&own_set);

    // 路由表候选直接收编，不用探测
    let mut found: BTreeSet<u32> = route_segments(&own_set)
        .into_iter()
        .filter_map(|text| parse_subnet(&text))
        .collect();

    let total = gateways.len() * PROBE_PORTS.len();
    let next = AtomicUsize::new(0);
    let alive: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

    std::thread::scope(|scope| {
        for _ in 0..PROBE_WORKERS {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);

                if index >= total {
                    break;
                }

                let ip = gateways[index / PROBE_PORTS.len()];
                let port = PROBE_PORTS[index % PROBE_PORTS.len()];
                let addr = SocketAddr::from((ip, port));

                // 连上（有服务）或被拒（主机在、端口关）都证明网关存在；
                // 超时/不可达多半是网段不通
                match TcpStream::connect_timeout(&addr, PROBE_TIMEOUT) {
                    Ok(_) => {
                        if let Ok(mut set) = alive.lock() {
                            set.insert(u32::from(ip) & NET24);
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::ConnectionRefused => {
                        if let Ok(mut set) = alive.lock() {
                            set.insert(u32::from(ip) & NET24);
                        }
                    }
                    Err(_) => {}
                }
            });
        }
    });

    if let Ok(set) = alive.lock() {
        found.extend(set.iter().copied());
    }

    found.remove(&0u32);
    found.into_iter().map(format_subnet).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_subnet_accepts_cidr_and_bare_ip() {
        assert_eq!(parse_subnet("192.168.23.0/24"), Some(u32::from(Ipv4Addr::new(192, 168, 23, 0))));
        assert_eq!(parse_subnet("192.168.23.57"), parse_subnet("192.168.23.0/24"));
        assert_eq!(parse_subnet(" 172.17.0.0 /24 "), parse_subnet("172.17.0.0/24"));
        // 公网/回环不认
        assert_eq!(parse_subnet("8.8.8.8/24"), None);
        assert_eq!(parse_subnet("127.0.0.1"), None);
        assert_eq!(parse_subnet("not-an-ip"), None);
    }

    #[test]
    fn own_segments_exclude_loopback_and_virtual() {
        // 本机至少有回环；回环不该出现在结果里
        let own = own_segments();

        assert!(!own.iter().any(|net| net.starts_with("127.")));
    }

    #[test]
    fn candidate_gateways_skip_own_segment() {
        let own: BTreeSet<u32> = vec![u32::from(Ipv4Addr::new(192, 168, 1, 0))]
            .into_iter()
            .collect();
        let list = candidate_gateways(&own);

        // 192.168.1.1 被排除，192.168.0.1 / 10.0.0.1 还在
        assert!(!list.contains(&Ipv4Addr::new(192, 168, 1, 1)));
        assert!(list.contains(&Ipv4Addr::new(192, 168, 0, 1)));
        assert!(list.contains(&Ipv4Addr::new(10, 0, 0, 1)));
        assert!(list.contains(&Ipv4Addr::new(172, 17, 0, 1)));
    }

    #[test]
    fn format_subnet_is_cidr() {
        assert_eq!(format_subnet(u32::from(Ipv4Addr::new(10, 1, 2, 0))), "10.1.2.0/24");
    }
}
