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

        Ok(Self { conn })
    }

    pub fn load(&self) -> rusqlite::Result<Vec<StoredMessage>> {
        let mut statement = self.conn.prepare(
            "SELECT id, peer_id, outgoing, text, at_ms, status, mid,
                    file_name, file_path, reply_id, reply_text
             FROM messages ORDER BY id ASC",
        )?;

        let rows = statement.query_map([], |row| {
            Ok(StoredMessage {
                id: row.get(0)?,
                peer_id: row.get(1)?,
                outgoing: row.get::<_, i64>(2)? != 0,
                text: row.get(3)?,
                at_ms: row.get(4)?,
                status: row.get(5)?,
                mid: row.get(6)?,
                file_name: row.get(7)?,
                file_path: row.get(8)?,
                reply_id: row.get(9)?,
                reply_text: row.get(10)?,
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
              file_name, file_path, reply_id, reply_text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                message.id,
                message.peer_id,
                message.outgoing as i64,
                message.text,
                message.at_ms,
                message.status,
                message.mid,
                message.file_name,
                message.file_path,
                message.reply_id,
                message.reply_text,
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
}
