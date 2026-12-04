//! 默认设备名：`形容词 + 名词 + IP 尾号`，跟随界面语言取词表。
//!
//! 名字只是展示层；身份始终是 `device_id`，重名消解在展示时做。

mod words;

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::OnceLock;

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
/// 不能只认默认路由出口：装了代理/VPN 的机器上默认路由会指向 TUN 网卡的
/// 198.18.0.1，手机根本连不到。这里枚举主机名解析出的全部地址，
/// 按「像不像真实局域网」排序后取最好的那个，并缓存结果。
pub fn local_ipv4() -> Option<Ipv4Addr> {
    static CACHE: OnceLock<Option<Ipv4Addr>> = OnceLock::new();

    *CACHE.get_or_init(resolve_local_ipv4)
}

fn resolve_local_ipv4() -> Option<Ipv4Addr> {
    let mut candidates: Vec<Ipv4Addr> = Vec::new();

    // Windows / Linux 解析本机名都会把各网卡地址一起返回（含虚拟网卡）
    let hostname = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok());

    if let Some(hostname) = hostname {
        if let Ok(addrs) = (hostname.as_str(), 0).to_socket_addrs() {
            candidates.extend(addrs.filter_map(|addr| match addr.ip() {
                IpAddr::V4(ip) => Some(ip),
                IpAddr::V6(_) => None,
            }));
        }
    }

    // 兜底：默认路由出口
    if let Some(ip) = default_route_ipv4() {
        candidates.push(ip);
    }

    candidates
        .into_iter()
        .filter(|ip| is_lan_candidate(*ip))
        .min_by_key(|ip| (rank(*ip), u8::from(ip.octets()[3] == 1)))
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
fn is_lan_candidate(ip: Ipv4Addr) -> bool {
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
