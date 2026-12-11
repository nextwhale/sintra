//! 主数据库：设置、收藏、聊天联系人等「非聊天消息」的持久化。
//!
//! 文件和聊天消息分开：`main.db` 放这些小而重要的数据，
//! `chats.db`（见 [`crate::chatdb`]）只放消息，坏了删掉也只丢消息。
//! 目录用应用英文名（`%APPDATA%/{app}`），改名后目录跟着变。

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::Deserialize;

use crate::contacts::{now_seconds, ChatContact, Contact};
use crate::settings::Settings;

/// 旧版 JSON 文件的结构（只用于一次性导入）
#[derive(Deserialize)]
struct LegacyContactFile {
    #[serde(default)]
    contacts: Vec<Contact>,
}

#[derive(Deserialize)]
struct LegacyChatFile {
    #[serde(default)]
    chats: Vec<ChatContact>,
}

pub struct MainDb {
    conn: Connection,
}

impl MainDb {
    /// `%APPDATA%/{应用英文名}/main.db`
    pub fn default_path() -> PathBuf {
        super::settings::app_dir().join("main.db")
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }

        let conn = Connection::open(path)?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS settings (
               id INTEGER PRIMARY KEY CHECK (id = 1),
               json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS contacts (
               peer_id TEXT PRIMARY KEY,
               name TEXT NOT NULL DEFAULT '',
               favorited_at INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS chat_contacts (
               peer_id TEXT PRIMARY KEY,
               name TEXT NOT NULL DEFAULT '',
               platform TEXT NOT NULL DEFAULT '',
               chat_at INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS chat_ttl (
               peer_id TEXT PRIMARY KEY,
               ttl_minutes INTEGER NOT NULL DEFAULT 0
             );",
        )?;

        Ok(Self { conn })
    }

    /* ---------- 设置 ---------- */

    pub fn load_settings(&self) -> Option<Settings> {
        let json: String = self
            .conn
            .query_row("SELECT json FROM settings WHERE id = 1", [], |row| {
                row.get(0)
            })
            .ok()?;

        serde_json::from_str(&json).ok()
    }

    pub fn save_settings(&self, settings: &Settings) -> rusqlite::Result<()> {
        let json = serde_json::to_string(settings)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;

        self.conn.execute(
            "INSERT OR REPLACE INTO settings (id, json) VALUES (1, ?1)",
            params![json],
        )?;

        Ok(())
    }

    /* ---------- 收藏 ---------- */

    pub fn load_contacts(&self) -> Vec<Contact> {
        let Ok(mut statement) = self
            .conn
            .prepare("SELECT peer_id, name, favorited_at FROM contacts ORDER BY favorited_at")
        else {
            return Vec::new();
        };

        let rows = statement.query_map([], |row| {
            Ok(Contact {
                peer_id: row.get(0)?,
                name: row.get(1)?,
                favorited_at: row.get::<_, i64>(2)?.max(0) as u64,
            })
        });

        match rows {
            Ok(rows) => rows.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    fn save_contacts(&self, contacts: &[Contact]) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM contacts", [])?;

        let mut statement = self.conn.prepare(
            "INSERT OR REPLACE INTO contacts (peer_id, name, favorited_at) VALUES (?1, ?2, ?3)",
        )?;

        for contact in contacts {
            statement.execute(params![
                contact.peer_id,
                contact.name,
                contact.favorited_at as i64
            ])?;
        }

        Ok(())
    }

    /// 返回切换后的状态：true = 已收藏
    pub fn toggle_favorite(&self, peer_id: &str, name: &str) -> rusqlite::Result<bool> {
        let mut contacts = self.load_contacts();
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

        self.save_contacts(&contacts)?;
        Ok(now_favorite)
    }

    /* ---------- 聊天联系人 ---------- */

    pub fn load_chats(&self) -> Vec<ChatContact> {
        let Ok(mut statement) = self.conn.prepare(
            "SELECT peer_id, name, platform, chat_at FROM chat_contacts ORDER BY chat_at",
        ) else {
            return Vec::new();
        };

        let rows = statement.query_map([], |row| {
            Ok(ChatContact {
                peer_id: row.get(0)?,
                name: row.get(1)?,
                platform: row.get(2)?,
                chat_at: row.get::<_, i64>(3)?.max(0) as u64,
            })
        });

        match rows {
            Ok(rows) => rows.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    fn save_chats(&self, chats: &[ChatContact]) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM chat_contacts", [])?;

        let mut statement = self.conn.prepare(
            "INSERT OR REPLACE INTO chat_contacts (peer_id, name, platform, chat_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;

        for chat in chats {
            statement.execute(params![
                chat.peer_id,
                chat.name,
                chat.platform,
                chat.chat_at as i64
            ])?;
        }

        Ok(())
    }

    /// 发过消息后调用：新条目追加，老条目刷新名字和时间
    pub fn upsert_chat(&self, peer_id: &str, name: &str, platform: &str) -> rusqlite::Result<()> {
        if peer_id.is_empty() {
            return Ok(());
        }

        let mut chats = self.load_chats();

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

        self.save_chats(&chats)
    }

    /* ---------- 阅后即焚时效 ---------- */

    /// 每个联系人的阅后即焚时效（分钟）；0 = 关闭
    pub fn load_ttls(&self) -> Vec<(String, i64)> {
        let Ok(mut statement) = self
            .conn
            .prepare("SELECT peer_id, ttl_minutes FROM chat_ttl")
        else {
            return Vec::new();
        };

        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?.max(0)))
        });

        match rows {
            Ok(rows) => rows.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn set_ttl(&self, peer_id: &str, ttl_minutes: u64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO chat_ttl (peer_id, ttl_minutes) VALUES (?1, ?2)",
            params![peer_id, ttl_minutes as i64],
        )?;

        Ok(())
    }

    /* ---------- 旧版 JSON 导入 ---------- */

    /// 把旧版 `settings.json / contacts.json / chats.json` 搬进库里。
    ///
    /// 只在对应的表还是空的时候导入一次；旧文件留着当备份，不做删除。
    pub fn import_legacy_json(&self, dir: &Path) {
        if self.load_settings().is_none() {
            if let Ok(bytes) = std::fs::read(dir.join("settings.json")) {
                if let Ok(settings) = serde_json::from_slice::<Settings>(&bytes) {
                    if let Err(err) = self.save_settings(&settings) {
                        log::warn!("旧设置导入失败：{err}");
                    }
                }
            }
        }

        if self.load_contacts().is_empty() {
            if let Ok(bytes) = std::fs::read(dir.join("contacts.json")) {
                if let Ok(file) = serde_json::from_slice::<LegacyContactFile>(&bytes) {
                    if let Err(err) = self.save_contacts(&file.contacts) {
                        log::warn!("旧收藏导入失败：{err}");
                    }
                }
            }
        }

        if self.load_chats().is_empty() {
            if let Ok(bytes) = std::fs::read(dir.join("chats.json")) {
                if let Ok(file) = serde_json::from_slice::<LegacyChatFile>(&bytes) {
                    if let Err(err) = self.save_chats(&file.chats) {
                        log::warn!("旧聊天联系人导入失败：{err}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_temp(dir: &tempfile::TempDir) -> MainDb {
        MainDb::open(&dir.path().join("main.db")).unwrap()
    }

    #[test]
    fn settings_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_temp(&dir);
        let mut settings = Settings::default();
        settings.device_name = "书房台式".into();
        settings.pet_position = Some((120.0, 340.0));

        assert!(db.load_settings().is_none());
        db.save_settings(&settings).unwrap();

        let again = open_temp(&dir);
        assert_eq!(again.load_settings(), Some(settings));
    }

    #[test]
    fn favorite_toggle_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_temp(&dir);

        assert!(db.load_contacts().is_empty());
        assert!(db.toggle_favorite("p1", "书房台式").unwrap());

        let again = open_temp(&dir);
        let contacts = again.load_contacts();
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].name, "书房台式");

        assert!(!again.toggle_favorite("p1", "书房台式").unwrap());
        assert!(again.load_contacts().is_empty());
    }

    #[test]
    fn chat_upsert_updates_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_temp(&dir);

        db.upsert_chat("p1", "书房台式", "windows").unwrap();
        db.upsert_chat("web-9", "活泼小鹿", "web-mobile").unwrap();
        db.upsert_chat("p1", "书房电脑", "windows").unwrap();
        db.upsert_chat("", "无名", "").unwrap();

        let chats = open_temp(&dir).load_chats();

        assert_eq!(chats.len(), 2, "空 id 不记录，重复 id 只刷新");
        let p1 = chats.iter().find(|c| c.peer_id == "p1").unwrap();
        assert_eq!(p1.name, "书房电脑");
        let web = chats.iter().find(|c| c.peer_id == "web-9").unwrap();
        assert_eq!(web.platform, "web-mobile");
    }

    #[test]
    fn legacy_json_is_imported_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"device_id":"old","device_name":"旧昵称"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("chats.json"),
            r#"{"chats":[{"peer_id":"p1","name":"书房","platform":"windows","chat_at":7}]}"#,
        )
        .unwrap();

        let db = open_temp(&dir);
        db.import_legacy_json(dir.path());

        assert_eq!(
            db.load_settings().map(|settings| settings.device_name),
            Some("旧昵称".to_owned())
        );
        assert_eq!(db.load_chats().len(), 1);

        // 再导入一次不会覆盖库里的新数据
        db.upsert_chat("p2", "新设备", "mac").unwrap();
        db.import_legacy_json(dir.path());
        assert_eq!(db.load_chats().len(), 2);
    }
}
