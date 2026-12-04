//! 界面侧视图模型：把 `ls-core` 的发现结果翻成界面要的字段。

use ls_core::discovery::Peer as NetPeer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
    Linux,
    Android,
    Ios,
}

impl Platform {
    /// 广播里传的是字符串，认不出来的一律当 Windows
    pub fn from_key(key: &str) -> Self {
        match key {
            "mac" | "macos" => Self::Mac,
            "linux" => Self::Linux,
            "android" => Self::Android,
            "ios" => Self::Ios,
            _ => Self::Windows,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub platform: Platform,
    pub ip: String,
    /// 对方收文件的端口（0 表示老版本，按默认端口发）
    pub port: u16,
    /// 是否已在信任列表（信任后自动接收）
    pub trusted: bool,
    pub online: bool,
    /// 距上次在线秒数，用于展示「刚刚在线」
    pub seen_secs: u64,
}

impl From<NetPeer> for Device {
    fn from(peer: NetPeer) -> Self {
        Self {
            id: peer.id,
            name: peer.name,
            platform: Platform::from_key(&peer.platform),
            ip: peer.ip,
            port: peer.port,
            trusted: false,
            online: peer.online,
            seen_secs: peer.seen_secs,
        }
    }
}
