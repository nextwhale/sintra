//! 网络内核：发现、传输、信任、会话持久化。本阶段做了发现、传输与设置存储。
pub mod chatdb;
pub mod contacts;
pub mod crypto;
pub mod discovery;
pub mod netscan;
pub mod i18n;
pub mod maindb;
pub mod naming;
pub mod settings;
pub mod transfer;
pub mod webpeers;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
