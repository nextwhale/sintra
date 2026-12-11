//! 界面侧视图模型：把 `ls-core` 的发现结果翻成界面要的字段。

use ls_core::discovery::Peer as NetPeer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
    Linux,
    Android,
    Ios,
    /// 平板（原生 App）
    Pad,
    /// 手机浏览器接入的网页设备
    Web,
    /// 平板浏览器接入的网页设备
    WebPad,
}

/// 头像徽标用的设备大类
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Pc,
    Mobile,
    Pad,
}

impl Platform {
    /// 广播里传的是字符串，认不出来的一律当 Windows
    pub fn from_key(key: &str) -> Self {
        match key {
            "mac" | "macos" => Self::Mac,
            "linux" => Self::Linux,
            "android" => Self::Android,
            "ios" => Self::Ios,
            "ipad" | "pad" => Self::Pad,
            "web" | "web-mobile" => Self::Web,
            "web-pad" => Self::WebPad,
            _ => Self::Windows,
        }
    }

    /// 浏览器接入的设备：文字走宿主的 /api/push，文件不支持
    pub fn is_web(self) -> bool {
        matches!(self, Self::Web | Self::WebPad)
    }

    /// 落盘/广播用的字符串键
    pub fn key(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Mac => "mac",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Pad => "pad",
            Self::Web => "web-mobile",
            Self::WebPad => "web-pad",
        }
    }

    pub fn kind(self) -> DeviceKind {
        match self {
            Self::Windows | Self::Mac | Self::Linux => DeviceKind::Pc,
            Self::Android | Self::Ios | Self::Web => DeviceKind::Mobile,
            Self::Pad | Self::WebPad => DeviceKind::Pad,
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
    /// 对方的 X25519 公钥（hex）；老版本/网页设备为空，空则明文发送
    pub pk: String,
    /// 内置头像编号（1..=20）；0 = 按名字首字符渲染
    pub avatar: u8,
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
            pk: peer.pk,
            avatar: peer.avatar,
            trusted: false,
            online: peer.online,
            seen_secs: peer.seen_secs,
        }
    }
}
