//! 聊天消息落地：本地 SQLite（数据目录下的 chats.db）。
//!
//! 只放消息；设置、收藏、联系人等在 `main.db`（见 [`crate::maindb`]）。
//! 一条消息一行，id 由应用分配并在重启后继续递增，
//! 引用回复用 `reply_id` 指回原消息。消息量很小，不做分页。

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

/// 一条持久化的消息
#[derive(Debug, Clone)]
pub struct StoredMessage {
    pub id: i64,
    pub peer_id: String,
    pub outgoing: bool,
    pub text: String,
    /// Unix 毫秒时间戳
    pub at_ms: i64,
    /// 0 发送中 / 1 已送达 / 2 失败
    pub status: i32,
    pub mid: String,
    pub file_name: Option<String>,
    pub file_path: Option<String>,
    pub reply_id: Option<i64>,
    pub reply_text: Option<String>,
    /// 被查看的 Unix 毫秒时刻；0 = 还没看过（阅后即焚从这里起算）
    pub viewed_at: i64,
}

pub struct ChatDb {
    conn: Connection,
}

impl ChatDb {
    /// `%APPDATA%/{应用英文名}/chats.db`
    pub fn default_path() -> PathBuf {
        super::settings::app_dir().join("chats.db")
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }

        let conn = Connection::open(path)?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS messages (
               id INTEGER PRIMARY KEY,
               peer_id TEXT NOT NULL,
               outgoing INTEGER NOT NULL,
               text TEXT NOT NULL,
               at_ms INTEGER NOT NULL,
               status INTEGER NOT NULL,
               mid TEXT NOT NULL DEFAULT '',
               file_name TEXT,
               file_path TEXT,
               reply_id INTEGER,
               reply_text TEXT
             );
             CREATE INDEX IF NOT EXISTS messages_peer ON messages(peer_id, id);",
        )?;

        // 阅后即焚：老库补列（已存在时报错，忽略即可）
        let _ = conn.execute_batch(
            "ALTER TABLE messages ADD COLUMN viewed_at INTEGER NOT NULL DEFAULT 0;",
        );

        Ok(Self { conn })
    }

    pub fn load(&self) -> rusqlite::Result<Vec<StoredMessage>> {
        let mut statement = self.conn.prepare(
            "SELECT id, peer_id, outgoing, text, at_ms, status, mid,
                    file_name, file_path, reply_id, reply_text, viewed_at
             FROM messages ORDER BY id ASC",
        )?;

        let rows = statement.query_map([], |row| {
            Ok(StoredMessage {
                id: row.get(0)?,
                peer_id: row.get(1)?,
                outgoing: row.get::<_, i64>(2)? != 0,
                // 库里是密文：读出来解；不带前缀的旧数据原样放行
                text: super::crypto::storage_open(&row.get::<_, String>(3)?),
                at_ms: row.get(4)?,
                status: row.get(5)?,
                mid: row.get(6)?,
                file_name: row
                    .get::<_, Option<String>>(7)?
                    .map(|name| super::crypto::storage_open(&name)),
                file_path: row.get(8)?,
                reply_id: row.get(9)?,
                reply_text: row
                    .get::<_, Option<String>>(10)?
                    .map(|text| super::crypto::storage_open(&text)),
                viewed_at: row.get::<_, i64>(11).unwrap_or(0),
            })
        })?;

        rows.collect()
    }

    /// 已用过的最大行号：重启后从这里继续发号
    pub fn max_id(&self) -> i64 {
        self.conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |row| {
                row.get(0)
            })
            .unwrap_or(0)
    }

    pub fn insert(&self, message: &StoredMessage) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO messages
             (id, peer_id, outgoing, text, at_ms, status, mid,
              file_name, file_path, reply_id, reply_text, viewed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                message.id,
                message.peer_id,
                message.outgoing as i64,
                super::crypto::storage_seal(&message.text),
                message.at_ms,
                message.status,
                message.mid,
                message
                    .file_name
                    .as_ref()
                    .map(|name| super::crypto::storage_seal(name)),
                message.file_path,
                message.reply_id,
                message
                    .reply_text
                    .as_ref()
                    .map(|text| super::crypto::storage_seal(text)),
                message.viewed_at,
            ],
        )?;

        Ok(())
    }

    pub fn update_status(&self, id: i64, status: i32) {
        let _ = self.conn.execute(
            "UPDATE messages SET status = ?1 WHERE id = ?2",
            params![status, id],
        );
    }

    /// 消息被查看：记下时刻，阅后即焚从这里起算
    pub fn set_viewed(&self, ids: &[i64], viewed_at_ms: i64) {
        for id in ids {
            let _ = self.conn.execute(
                "UPDATE messages SET viewed_at = ?1 WHERE id = ?2",
                params![viewed_at_ms, id],
            );
        }
    }

    /// 销毁：阅后即焚到时直接删行
    pub fn delete(&self, ids: &[i64]) {
        for id in ids {
            let _ = self
                .conn
                .execute("DELETE FROM messages WHERE id = ?1", params![id]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: i64, text: &str) -> StoredMessage {
        StoredMessage {
            id,
            peer_id: "peer-1".into(),
            outgoing: false,
            text: text.into(),
            at_ms: 1000,
            status: 1,
            mid: format!("mid-{id}"),
            file_name: None,
            file_path: None,
            reply_id: None,
            reply_text: None,
            viewed_at: 0,
        }
    }

    #[test]
    fn rows_roundtrip_through_encryption() {
        let dir = tempfile::tempdir().unwrap();
        let db = ChatDb::open(&dir.path().join("chats.db")).unwrap();

        db.insert(&sample(1, "端到端之前先加密落盘")).unwrap();
        db.insert(&sample(2, "第二条")).unwrap();

        let rows = db.load().unwrap();

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text, "端到端之前先加密落盘");
        assert_eq!(rows[0].viewed_at, 0);
    }

    #[test]
    fn viewed_and_delete_work() {
        let dir = tempfile::tempdir().unwrap();
        let db = ChatDb::open(&dir.path().join("chats.db")).unwrap();

        db.insert(&sample(1, "会销毁的")).unwrap();
        db.insert(&sample(2, "也会销毁的")).unwrap();
        db.set_viewed(&[1, 2], 5000);

        let rows = db.load().unwrap();
        assert!(rows.iter().all(|row| row.viewed_at == 5000));

        db.delete(&[1]);
        db.update_status(2, 2);

        let rows = db.load().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 2);
        assert_eq!(rows[0].status, 2);
    }

    #[test]
    fn old_table_without_viewed_column_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chats.db");

        // 手工建一张旧结构的表，模拟老版本数据库
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE messages (
                   id INTEGER PRIMARY KEY,
                   peer_id TEXT NOT NULL,
                   outgoing INTEGER NOT NULL,
                   text TEXT NOT NULL,
                   at_ms INTEGER NOT NULL,
                   status INTEGER NOT NULL,
                   mid TEXT NOT NULL DEFAULT '',
                   file_name TEXT,
                   file_path TEXT,
                   reply_id INTEGER,
                   reply_text TEXT
                 );
                 INSERT INTO messages (id, peer_id, outgoing, text, at_ms, status)
                 VALUES (9, 'p', 0, '旧版明文', 7, 1);",
            )
            .unwrap();
        }

        let db = ChatDb::open(&path).unwrap();
        let rows = db.load().unwrap();

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "旧版明文");
        assert_eq!(rows[0].viewed_at, 0);
    }
}
