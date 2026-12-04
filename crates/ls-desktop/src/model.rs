//! 界面侧视图模型。
//!
//! 目前是脱离网络内核也能独立运行的 mock 数据；接入 `ls-core` 后，
//! 这里的数据结构由 `CoreEvent` 驱动填充，字段命名保持不变。
//!
//! 阶段 0–2 期间视图只用到其中一部分，接上真实内核后未使用项自然消失。
#![allow(dead_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
    Linux,
    Android,
    Ios,
}

impl Platform {
    pub fn short(self) -> &'static str {
        match self {
            Platform::Windows => "Win",
            Platform::Mac => "Mac",
            Platform::Linux => "Linux",
            Platform::Android => "安卓",
            Platform::Ios => "iOS",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub platform: Platform,
    pub ip: String,
    /// 是否已在信任列表（信任后自动接收）
    pub trusted: bool,
    /// 距上次在线秒数，用于展示「刚刚在线」
    pub seen_secs: u64,
}

/// 接入内核前用于预览界面的示例设备
pub fn mock_devices() -> Vec<Device> {
    vec![
        Device {
            id: "mock-mac".into(),
            name: "晓伟的 MacBook".into(),
            platform: Platform::Mac,
            ip: "192.168.1.23".into(),
            trusted: true,
            seen_secs: 0,
        },
        Device {
            id: "mock-win".into(),
            name: "办公室 Windows".into(),
            platform: Platform::Windows,
            ip: "192.168.1.51".into(),
            trusted: false,
            seen_secs: 4,
        },
        Device {
            id: "mock-phone".into(),
            name: "Pixel 8".into(),
            platform: Platform::Android,
            ip: "192.168.1.88".into(),
            trusted: false,
            seen_secs: 12,
        },
        Device {
            id: "mock-iphone".into(),
            name: "小周的 iPhone".into(),
            platform: Platform::Ios,
            ip: "192.168.1.92".into(),
            trusted: true,
            seen_secs: 30,
        },
    ]
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;

    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_ago(seconds: u64) -> String {
    match seconds {
        0..=2 => "刚刚在线".to_string(),
        3..=59 => format!("{seconds} 秒前"),
        60..=3599 => format!("{} 分钟前", seconds / 60),
        _ => format!("{} 小时前", seconds / 3600),
    }
}
