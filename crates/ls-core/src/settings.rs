//! 设置持久化：`settings.json`。
//!
//! 写入一律「临时文件 + rename」，避免断电或崩溃留下半个文件。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 身份标识：首次启动生成后不再变，改名不影响
    pub device_id: String,
    pub device_name: String,
    /// 仅调试用；`None` = 跟随系统语言
    pub lang_override: Option<String>,
    pub download_dir: PathBuf,
    pub pet_enabled: bool,
    /// "kangaroo" | "whale" | "boat"
    pub pet_skin: String,
    pub pet_position: Option<(f32, f32)>,
    pub dark: bool,
    pub accepting: bool,
    pub accept_trusted: bool,
    pub notify: bool,
    pub subnets: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let device_id = default_device_id().to_string();
        let lang = crate::i18n::Lang::detect();
        let ip = crate::naming::local_ipv4().unwrap_or(std::net::Ipv4Addr::LOCALHOST);

        Self {
            device_name: crate::naming::generate(lang, &device_id, ip),
            device_id,
            lang_override: None,
            download_dir: default_download_dir(),
            pet_enabled: true,
            pet_skin: "kangaroo".to_string(),
            pet_position: None,
            dark: true,
            accepting: true,
            accept_trusted: true,
            notify: true,
            // 阶段 3 填默认私有网段
            subnets: Vec::new(),
        }
    }
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn default_path() -> PathBuf {
        app_dir().join("settings.json")
    }

    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 文件缺失、损坏、字段不全都回默认值，不 panic、不打印技术错误
    pub fn load(&self) -> Settings {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, settings: &Settings) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(settings)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;

        {
            use std::io::Write;
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }

        std::fs::rename(&tmp, &self.path)
    }
}

/// 配置目录：Windows 用 `%APPDATA%\轻传`，其余用 `~/.轻传`
pub(crate) fn app_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("轻传");
    }

    home().join(".轻传")
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_download_dir() -> PathBuf {
    // 收件目录两平台统一：下载目录/LightSend/received
    home().join("Downloads").join("LightSend").join("received")
}

/// 旧版默认收件目录（迁移用）：英文根目录与中文「轻传」
pub fn legacy_download_dirs() -> Vec<PathBuf> {
    let downloads = home().join("Downloads");

    vec![downloads.join("LightSend"), downloads.join("轻传")]
}

/// 进程内只生成一次：`Settings::default()` 被多处调用时保持同一个身份
fn default_device_id() -> &'static str {
    static DEVICE_ID: OnceLock<String> = OnceLock::new();
    DEVICE_ID.get_or_init(new_device_id)
}

fn new_device_id() -> String {
    use std::hash::{Hash, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);

    let mut first = std::collections::hash_map::DefaultHasher::new();
    (nanos, std::process::id()).hash(&mut first);

    let mut second = std::collections::hash_map::DefaultHasher::new();
    (nanos.rotate_left(17), std::process::id(), "轻传").hash(&mut second);

    format!("{:016x}{:016x}", first.finish(), second.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_then_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("settings.json"));
        let mut settings = Settings::default();
        settings.device_name = "书房台式".into();
        settings.pet_position = Some((120.0, 340.0));
        store.save(&settings).unwrap();
        assert_eq!(store.load(), settings);
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("nope.json"));
        assert_eq!(store.load(), Settings::default());
    }

    #[test]
    fn corrupt_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(Store::new(path).load(), Settings::default());
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = Store::new(path.clone());
        store.save(&Settings::default()).unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("json.tmp").exists());
    }
}
