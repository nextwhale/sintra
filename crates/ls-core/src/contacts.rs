//! 联系人相关的数据类型：收藏与「聊过的设备」。
//!
//! 名字要存下来，设备离线后就取不到在线表了；在线时仍以设备表的实时名字为准。
//! 落盘在 `main.db`（见 [`crate::maindb`]）。

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub peer_id: String,
    /// 收藏时的名字（离线时用它显示）
    #[serde(default)]
    pub name: String,
    pub favorited_at: u64,
}

/* ---------- 聊天联系人：发过消息的设备也要记下来 ---------- */

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatContact {
    pub peer_id: String,
    pub name: String,
    /// 记录时的平台（离线后按它渲染设备徽标）
    #[serde(default)]
    pub platform: String,
    pub chat_at: u64,
}

pub(crate) fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}
