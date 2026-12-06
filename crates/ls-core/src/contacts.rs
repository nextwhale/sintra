//! 收藏（联系人）：存 `peer_id` 和收藏时的名字。
//!
//! 名字要存下来，设备离线后就取不到在线表了；在线时仍以设备表的实时名字为准。
//! 写入同样走「临时文件 + rename」。

use std::io;
use std::path::{Path, PathBuf};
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

#[derive(Debug, Default, Serialize, Deserialize)]
struct ContactFile {
    #[serde(default)]
    contacts: Vec<Contact>,
}

pub struct ContactStore {
    path: PathBuf,
}

impl ContactStore {
    pub fn default_path() -> PathBuf {
        crate::settings::app_dir().join("contacts.json")
    }

    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 文件缺失或损坏时当作空收藏，不报错
    pub fn load(&self) -> Vec<Contact> {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ContactFile>(&bytes).ok())
            .map(|file| file.contacts)
            .unwrap_or_default()
    }

    pub fn is_favorite(&self, peer_id: &str) -> bool {
        self.load().iter().any(|contact| contact.peer_id == peer_id)
    }

    /// 返回切换后的状态：true = 已收藏
    pub fn toggle(&self, peer_id: &str, name: &str) -> io::Result<bool> {
        let mut contacts = self.load();
        let now_favorite = match contacts.iter().position(|c| c.peer_id == peer_id) {
            Some(index) => {
                contacts.remove(index);
                false
            }
            None => {
                contacts.push(Contact {
                    peer_id: peer_id.to_string(),
                    name: name.to_string(),
                    favorited_at: now_seconds(),
                });
                true
            }
        };

        self.save(&contacts)?;
        Ok(now_favorite)
    }

    fn save(&self, contacts: &[Contact]) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let tmp = self.path.with_extension("json.tmp");
        let file = ContactFile {
            contacts: contacts.to_vec(),
        };
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

        {
            use std::io::Write;
            let mut handle = std::fs::File::create(&tmp)?;
            handle.write_all(&bytes)?;
            handle.sync_all()?;
        }

        std::fs::rename(&tmp, &self.path)
    }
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

#[derive(Debug, Default, Serialize, Deserialize)]
struct ChatFile {
    #[serde(default)]
    chats: Vec<ChatContact>,
}

pub struct ChatStore {
    path: PathBuf,
}

impl ChatStore {
    pub fn default_path() -> PathBuf {
        crate::settings::app_dir().join("chats.json")
    }

    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Vec<ChatContact> {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ChatFile>(&bytes).ok())
            .map(|file| file.chats)
            .unwrap_or_default()
    }

    /// 发过消息后调用：新条目追加，老条目刷新名字和时间
    pub fn upsert(&self, peer_id: &str, name: &str, platform: &str) -> io::Result<()> {
        if peer_id.is_empty() {
            return Ok(());
        }

        let mut chats = self.load();

        match chats.iter_mut().find(|chat| chat.peer_id == peer_id) {
            Some(chat) => {
                chat.name = name.to_string();
                if !platform.is_empty() {
                    chat.platform = platform.to_string();
                }
                chat.chat_at = now_seconds();
            }
            None => chats.push(ChatContact {
                peer_id: peer_id.to_string(),
                name: name.to_string(),
                platform: platform.to_string(),
                chat_at: now_seconds(),
            }),
        }

        self.save(&chats)
    }

    fn save(&self, chats: &[ChatContact]) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(&ChatFile {
            chats: chats.to_vec(),
        })
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

        {
            use std::io::Write;
            let mut handle = std::fs::File::create(&tmp)?;
            handle.write_all(&bytes)?;
            handle.sync_all()?;
        }

        std::fs::rename(&tmp, &self.path)
    }
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorite_toggle_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContactStore::new(dir.path().join("contacts.json"));
        assert!(!store.is_favorite("p1"));
        assert!(store.toggle("p1", "书房台式").unwrap());
        assert!(ContactStore::new(store.path()).is_favorite("p1"));
        assert!(!store.toggle("p1", "书房台式").unwrap());
    }

    #[test]
    fn favorite_keeps_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContactStore::new(dir.path().join("contacts.json"));
        store.toggle("p1", "晓伟的 MacBook").unwrap();

        let contacts = store.load();

        assert_eq!(contacts[0].name, "晓伟的 MacBook");
    }

    #[test]
    fn missing_file_means_no_contacts() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContactStore::new(dir.path().join("nope.json"));
        assert!(store.load().is_empty());
    }

    #[test]
    fn chat_upsert_updates_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let store = ChatStore::new(dir.path().join("chats.json"));

        store.upsert("p1", "书房台式", "windows").unwrap();
        store.upsert("web-9", "活泼小鹿", "web-mobile").unwrap();
        store.upsert("p1", "书房电脑", "windows").unwrap();
        store.upsert("", "无名", "").unwrap();

        let chats = ChatStore::new(store.path()).load();

        assert_eq!(chats.len(), 2, "空 id 不记录，重复 id 只刷新");
        let p1 = chats.iter().find(|c| c.peer_id == "p1").unwrap();
        assert_eq!(p1.name, "书房电脑");
        let web = chats.iter().find(|c| c.peer_id == "web-9").unwrap();
        assert_eq!(web.platform, "web-mobile");
    }
}
