//! 协议层：纯数据结构，不做 IO、不依赖 UI。

use serde::{Deserialize, Serialize};

pub const PROTO_VERSION: u16 = 1;
/// 发现用的 UDP 端口（局域网广播）
pub const DISCOVER_PORT: u16 = 53316;
/// 广播间隔（秒）
pub const ANNOUNCE_SECS: u64 = 2;
/// 多久没收到广播就算离线（秒）
pub const EXPIRE_SECS: u64 = 7;

/// 宿主电脑替它捎带广播的网页设备（手机浏览器扫码接入）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPeer {
    /// 浏览器指纹生成的稳定 id
    pub id: String,
    pub name: String,
    /// "mobile" | "pad"
    pub device: String,
}

/// 发现阶段的消息；传输层消息以后另开枚举
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    /// 我在这
    Announce {
        version: u16,
        id: String,
        name: String,
        platform: String,
        /// 收文件的 TCP 端口，还没做传输时为 0
        port: u16,
        accepting: bool,
        /// 我代播的网页设备；老版本没有这个字段，serde 默认空
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        web: Vec<WebPeer>,
    },
    /// 先走了，别等超时
    Bye { version: u16, id: String },
}

impl Message {
    pub fn announce(id: &str, name: &str, platform: &str, port: u16, accepting: bool) -> Self {
        Self::Announce {
            version: PROTO_VERSION,
            id: id.to_owned(),
            name: name.to_owned(),
            platform: platform.to_owned(),
            port,
            accepting,
            web: Vec::new(),
        }
    }

    /// 带网页设备捎带的广播
    pub fn announce_with_web(
        id: &str,
        name: &str,
        platform: &str,
        port: u16,
        accepting: bool,
        web: Vec<WebPeer>,
    ) -> Self {
        let mut message = Self::announce(id, name, platform, port, accepting);

        if let Self::Announce { web: slot, .. } = &mut message {
            *slot = web;
        }

        message
    }

    pub fn bye(id: &str) -> Self {
        Self::Bye {
            version: PROTO_VERSION,
            id: id.to_owned(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announce_roundtrip() {
        let message = Message::announce("abc", "热情袋鼠41", "windows", 0, true);
        let back = Message::from_bytes(&message.to_bytes()).unwrap();

        assert_eq!(back, message);
    }

    #[test]
    fn announce_with_web_roundtrip() {
        let message = Message::announce_with_web(
            "abc",
            "客厅台式",
            "windows",
            53317,
            true,
            vec![WebPeer {
                id: "web-a1b2".into(),
                name: "活泼小鹿07".into(),
                device: "mobile".into(),
            }],
        );

        let back = Message::from_bytes(&message.to_bytes()).unwrap();
        assert_eq!(back, message);
    }

    #[test]
    fn old_announce_without_web_still_parses() {
        let old = r#"{"kind":"announce","version":1,"id":"x","name":"旧版","platform":"linux","port":0,"accepting":true}"#;

        let message = Message::from_bytes(old.as_bytes()).unwrap();

        match message {
            Message::Announce { web, .. } => assert!(web.is_empty()),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn bye_roundtrip() {
        let message = Message::bye("abc");

        assert_eq!(Message::from_bytes(&message.to_bytes()), Some(message));
    }

    #[test]
    fn garbage_is_ignored() {
        assert_eq!(Message::from_bytes(b"not json"), None);
        assert_eq!(Message::from_bytes(br#"{"kind":"nope"}"#), None);
    }

    #[test]
    fn proto_version_is_one() {
        assert_eq!(PROTO_VERSION, 1);
    }
}
