//! 默认设备名：`形容词 + 名词 + IP 尾号`，跟随界面语言取词表。
//!
//! 名字只是展示层；身份始终是 `device_id`，重名消解在展示时做。

mod words;

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::OnceLock;

use if_addrs::IfAddr;

use crate::i18n::Lang;

/// 用 `seed` 在词表里挑一对词，再接上 IP 最后一段。
pub fn generate(lang: Lang, seed: &str, ip: Ipv4Addr) -> String {
    let pool = words::pool(lang);
    let nouns = pool.nouns();

    let mut hasher = DefaultHasher::new();
    seed.hash(&mut hasher);
    let hash = hasher.finish();

    let adjective = pool.adjectives[(hash % 12) as usize];
    let noun = nouns[((hash >> 32) % 12) as usize];

    let body = if noun_first(lang) {
        join(lang, noun, adjective)
    } else {
        join(lang, adjective, noun)
    };

    let tail = ip.octets()[3];

    if no_space(lang) {
        format!("{body}{tail}")
    } else {
        format!("{body} {tail}")
    }
}

/// 越南语 / 印尼语 / 阿语 / 泰语把名词放在形容词前（「海豚勇敢」）
fn noun_first(lang: Lang) -> bool {
    matches!(lang, Lang::Vi | Lang::Id | Lang::Ar | Lang::Th)
}

/// 中日韩泰不用空格分隔
fn no_space(lang: Lang) -> bool {
    matches!(lang, Lang::ZhHans | Lang::ZhHant | Lang::Ja | Lang::Th)
}

/// 中日韩泰不用空格分隔，词与 IP 尾号也直接拼
fn join(lang: Lang, first: &str, second: &str) -> String {
    if no_space(lang) {
        format!("{first}{second}")
    } else {
        format!("{first} {second}")
    }
}

/// 本机局域网 IPv4；离线时返回 `None`，调用方自行回退。
///
/// 先枚举网卡，再退回主机名解析与默认路由。macOS 既没有 COMPUTERNAME /
/// HOSTNAME 环境变量，`gethostname()` 也常常只解析到 127.0.0.1；默认出口
/// 又可能被 VPN 的 198.18.0.1 占据。只靠后两者会把二维码指向回环地址。
pub fn local_ipv4() -> Option<Ipv4Addr> {
    static CACHE: OnceLock<Option<Ipv4Addr>> = OnceLock::new();

    *CACHE.get_or_init(resolve_local_ipv4)
}

fn resolve_local_ipv4() -> Option<Ipv4Addr> {    let mut candidates: Vec<(String, Ipv4Addr)> = Vec::new();

    // 真实网卡优先：这才是手机和同一 Wi-Fi 下的其它机器能到的地址
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for interface in interfaces {
            if let IfAddr::V4(ipv4) = interface.addr {
                candidates.push((interface.name, ipv4.ip));
            }
        }
    }

    // Windows / Linux 解析本机名会返回各网卡地址，可作为网卡枚举的补充
    let hostname = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok());

    if let Some(hostname) = hostname {
        if let Ok(addrs) = (hostname.as_str(), 0).to_socket_addrs() {
            candidates.extend(addrs.filter_map(|addr| match addr.ip() {
                IpAddr::V4(ip) => Some(("hostname".to_owned(), ip)),
                IpAddr::V6(_) => None,
            }));
        }
    }

    if let Some(ip) = default_route_ipv4() {
        candidates.push(("default-route".to_owned(), ip));
    }

    pick_lan_ip(&candidates)
}

/// 本机 IPv6：全局单播（2000::/3）优先，退而求其次接受唯一本地地址（fc00::/7）；
/// 回环、链路本地（fe80::/10）与虚拟网卡一律跳过；没有就返回 `None`。
pub fn local_ipv6() -> Option<Ipv6Addr> {
    static CACHE: OnceLock<Option<Ipv6Addr>> = OnceLock::new();

    *CACHE.get_or_init(|| {
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|interface| match interface.addr {
                IfAddr::V6(ipv6) => Some((interface.name, ipv6.ip)),
                IfAddr::V4(_) => None,
            })
            .filter(|(name, ip)| {
                let first = ip.segments()[0];
                let link_local = (first & 0xffc0) == 0xfe80;

                !is_virtual_interface(name) && !ip.is_loopback() && !link_local
            })
            .min_by_key(|(name, ip)| {
                let first = ip.segments()[0];

                (
                    u8::from(is_virtual_interface(name)),
                    // 全局单播（2000::/3）排前面，其余（ULA 等）靠后
                    u8::from((first & 0xe000) != 0x2000),
                )
            })
            .map(|(_, ip)| ip)
    })
}

/// 从候选地址里挑最像局域网的一个；实体网卡胜过虚拟网卡。
fn pick_lan_ip(candidates: &[(String, Ipv4Addr)]) -> Option<Ipv4Addr> {
    candidates
        .iter()
        .filter(|(_, ip)| is_lan_candidate(*ip))
        .min_by_key(|(name, ip)| {
            (
                rank(*ip),
                u8::from(is_virtual_interface(name)),
                u8::from(ip.octets()[3] == 1),
            )
        })
        .map(|(_, ip)| *ip)
}

pub(crate) fn is_virtual_interface(name: &str) -> bool {
    const VIRTUAL: [&str; 11] = [
        "utun", "tun", "tap", "vmnet", "vbox", "bridge", "docker", "wsl", "veth", "awdl", "llw",
    ];

    let name = name.to_ascii_lowercase();

    VIRTUAL.iter().any(|prefix| name.starts_with(prefix))
}

fn default_route_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // connect 只用于让系统选出默认出口网卡，不会真的发包
    socket.connect("8.8.8.8:80").ok()?;

    match socket.local_addr().ok()? {
        SocketAddr::V4(addr) => Some(*addr.ip()),
        SocketAddr::V6(_) => None,
    }
}

/// 排除回环、自动私有地址（169.254）、代理的 fake-IP 段（198.18/15）
pub(crate) fn is_lan_candidate(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();

    match a {
        0 | 127 => false,
        169 if b == 254 => false,
        198 if b == 18 || b == 19 => false,
        224..=255 => false,
        _ => true,
    }
}

/// 越像真实局域网排越前：192.168 > 10 > 172.16-31 > 其它
fn rank(ip: Ipv4Addr) -> u8 {
    let [a, b, ..] = ip.octets();

    match a {
        192 if b == 168 => 0,
        10 => 1,
        172 if (16..=31).contains(&b) => 2,
        _ => 3,
    }
}

/// 按 `device_id` 字典序去重：第一个保留原名，其余追加 `-2`、`-3`。
pub fn dedupe<'a>(items: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(&'a str, String)> {
    let mut items: Vec<(&str, &str)> = items.collect();
    items.sort_by(|left, right| left.0.cmp(right.0));

    let mut seen: HashMap<&str, usize> = HashMap::new();

    items
        .into_iter()
        .map(|(id, name)| {
            let count = seen.entry(name).or_insert(0);
            *count += 1;

            let display = if *count == 1 {
                name.to_string()
            } else {
                format!("{name}-{count}")
            };

            (id, display)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_and_link_local_ranges_are_not_lan() {
        assert!(!is_lan_candidate(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(!is_lan_candidate(Ipv4Addr::new(169, 254, 3, 4)));
        assert!(!is_lan_candidate(Ipv4Addr::new(127, 0, 0, 1)));
        assert!(is_lan_candidate(Ipv4Addr::new(192, 168, 1, 41)));
    }

    #[test]
    fn real_lan_beats_virtual_adapters() {
        assert!(rank(Ipv4Addr::new(192, 168, 1, 41)) < rank(Ipv4Addr::new(172, 20, 32, 1)));
        assert!(rank(Ipv4Addr::new(10, 1, 2, 3)) < rank(Ipv4Addr::new(172, 20, 32, 1)));
    }

    #[test]
    fn lan_ip_comes_from_nic_not_vpn_default_route() {
        let candidates = vec![
            ("lo0".to_owned(), Ipv4Addr::new(127, 0, 0, 1)),
            ("utun1024".to_owned(), Ipv4Addr::new(198, 18, 0, 1)),
            ("en0".to_owned(), Ipv4Addr::new(192, 168, 1, 100)),
            ("default-route".to_owned(), Ipv4Addr::new(198, 18, 0, 1)),
        ];

        assert_eq!(
            pick_lan_ip(&candidates),
            Some(Ipv4Addr::new(192, 168, 1, 100))
        );
    }

    #[test]
    fn lan_ip_prefers_physical_nic_over_virtual_adapter() {
        let candidates = vec![
            ("vmnet8".to_owned(), Ipv4Addr::new(192, 168, 136, 1)),
            ("en0".to_owned(), Ipv4Addr::new(192, 168, 1, 100)),
        ];

        assert_eq!(
            pick_lan_ip(&candidates),
            Some(Ipv4Addr::new(192, 168, 1, 100))
        );
    }

    #[test]
    fn lan_ip_is_none_with_only_loopback_and_vpn() {
        let candidates = vec![
            ("lo0".to_owned(), Ipv4Addr::new(127, 0, 0, 1)),
            ("utun1024".to_owned(), Ipv4Addr::new(198, 18, 0, 1)),
        ];

        assert_eq!(pick_lan_ip(&candidates), None);
    }
    #[test]
    fn name_is_stable_and_carries_ip_tail() {
        let ip: Ipv4Addr = "192.168.1.137".parse().unwrap();
        let a = generate(Lang::ZhHans, "device-a", ip);
        let b = generate(Lang::ZhHans, "device-a", ip);
        assert_eq!(a, b);
        assert!(a.ends_with("137"), "名字应带 IP 尾号：{a}");
        assert_ne!(generate(Lang::ZhHans, "device-b", ip), a);
    }

    #[test]
    fn latin_languages_use_spaces() {
        let ip: Ipv4Addr = "10.0.0.42".parse().unwrap();
        let name = generate(Lang::En, "seed", ip);
        assert_eq!(
            name.split_whitespace().count(),
            3,
            "英文名应为 形容词 名词 尾号：{name}"
        );
    }

    #[test]
    fn noun_first_languages_put_noun_before_adjective() {
        let ip: Ipv4Addr = "10.0.0.7".parse().unwrap();
        let name = generate(Lang::Id, "seed", ip);
        let pool = words::pool(Lang::Id);
        let nouns = pool.nouns();

        assert!(
            nouns.iter().any(|noun| name.starts_with(noun)),
            "印尼语名字应以名词开头：{name}"
        );
        assert_eq!(name.split_whitespace().count(), 3, "{name}");
    }

    #[test]
    fn dedupe_suffixes_after_the_first() {
        let items = vec![("b", "海豚137"), ("a", "海豚137"), ("c", "海豚137")];
        let out = dedupe(items.into_iter());
        assert_eq!(
            out,
            vec![
                ("a", "海豚137".to_string()),
                ("b", "海豚137-2".to_string()),
                ("c", "海豚137-3".to_string()),
            ]
        );
    }
}
