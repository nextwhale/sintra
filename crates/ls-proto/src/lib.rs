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
        /// X25519 公钥（hex）：端到端加密的密钥协商；老版本没有，serde 默认空
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pk: String,
        /// 内置头像编号（1..=20）；0 = 未设置，对方按名字首字符画头像。
        /// 老版本没有这个字段，serde 默认 0
        #[serde(default, skip_serializing_if = "is_zero")]
        avatar: u8,
    },
    /// 先走了，别等超时
    Bye { version: u16, id: String },
}

/// `skip_serializing_if` 用的 0 值判断
fn is_zero(value: &u8) -> bool {
    *value == 0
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
            pk: String::new(),
            avatar: 0,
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

    /// 带公钥：端到端加密的密钥协商材料
    pub fn with_pk(mut self, pk: &str) -> Self {
        if let Self::Announce { pk: slot, .. } = &mut self {
            *slot = pk.to_owned();
        }

        self
    }

    /// 带内置头像编号：对方按编号渲染同样的头像
    pub fn with_avatar(mut self, avatar: u8) -> Self {
        if let Self::Announce { avatar: slot, .. } = &mut self {
            *slot = avatar;
        }

        self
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
    fn avatar_travels_with_announce_and_defaults_zero() {
        let with = Message::from_bytes(
            &Message::announce("a", "甲", "windows", 0, true)
                .with_avatar(7)
                .to_bytes(),
        )
        .unwrap();

        match with {
            Message::Announce { avatar, .. } => assert_eq!(avatar, 7),
            other => panic!("unexpected: {other:?}"),
        }

        // 旧版广播没有 avatar 字段也能解析，按首字符头像兜底
        let old = Message::from_bytes(
            r#"{"kind":"announce","version":1,"id":"x","name":"旧版","platform":"linux","port":0,"accepting":true}"#.as_bytes(),
        )
        .unwrap();

        match old {
            Message::Announce { avatar, .. } => assert_eq!(avatar, 0),
            other => panic!("unexpected: {other:?}"),
        }

        // 编号 0 不随包发送，保持广播包精简
        let bare = Message::announce("a", "甲", "windows", 0, true).to_bytes();

        assert!(!bare.windows(8).any(|w| w == b"\"avatar\""));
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

    #[test]
    fn pk_travels_with_announce_and_defaults_empty() {
        let with = Message::from_bytes(
            &Message::announce("a", "甲", "windows", 0, true)
                .with_pk("aa11")
                .to_bytes(),
        )
        .unwrap();

        match with {
            Message::Announce { pk, .. } => assert_eq!(pk, "aa11"),
            other => panic!("unexpected: {other:?}"),
        }

        // 旧版广播没有 pk 字段也能解析
        let old = Message::from_bytes(
            r#"{"kind":"announce","version":1,"id":"x","name":"旧版","platform":"linux","port":0,"accepting":true}"#.as_bytes(),
        )
        .unwrap();

        match old {
            Message::Announce { pk, .. } => assert!(pk.is_empty()),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
