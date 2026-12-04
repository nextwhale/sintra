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
}
