//! 设计令牌（颜色 / 圆角 / 间距 / 字号）。
//!
//! 视图里不写死颜色，一律引用这里的函数或常量。

use nsh_core::color::{rgb, Rgba};

/* ---------- 颜色 ---------- */

/// 主文字
pub const TEXT: u32 = 0xf3f6fb;
/// 次文字
pub const TEXT_MUTED: u32 = 0x9aa4b5;
/// 深色模式下的正文
pub const TEXT_DARK: u32 = 0x101418;
pub const BRAND: u32 = 0x3b82f6;
pub const SUCCESS: u32 = 0x22c55e;
pub const WARNING: u32 = 0xf59e0b;
pub const DANGER: u32 = 0xef4444;

/* ---------- 圆角 / 间距 / 字号 ---------- */

pub const RADIUS_PANEL: f32 = 22.0;
pub const RADIUS_ITEM: f32 = 14.0;
pub const GAP: f32 = 10.0;
pub const PAD: f32 = 14.0;
pub const FS_SMALL: f32 = 12.0;

/* ---------- 玻璃面板 ---------- */

/// 面板底色：rgba(22,25,32,.9)，玻璃感靠半透明叠桌面
pub fn panel_bg(dark: bool) -> Rgba {
    if dark {
        rgb(0x161920).alpha(0.90)
    } else {
        rgb(0xf6f7fa).alpha(0.94)
    }
}

/// 次级面：白 7.5%
pub fn surface(dark: bool) -> Rgba {
    if dark {
        rgb(0xffffff).alpha(0.075)
    } else {
        rgb(0x000000).alpha(0.04)
    }
}

/// 描边：白 13%
pub fn line(dark: bool) -> Rgba {
    if dark {
        rgb(0xffffff).alpha(0.13)
    } else {
        rgb(0x000000).alpha(0.10)
    }
}

/// 开关轨道（关闭态）：浅色模式下白底白轨道等于没有，这里给足灰度
pub fn track(dark: bool) -> Rgba {
    if dark {
        rgb(0xffffff).alpha(0.16)
    } else {
        rgb(0x000000).alpha(0.20)
    }
}

pub fn text_color(dark: bool) -> Rgba {
    if dark { rgb(TEXT) } else { rgb(TEXT_DARK) }
}

pub fn muted() -> Rgba {
    rgb(TEXT_MUTED)
}

pub fn brand() -> Rgba {
    rgb(BRAND)
}

pub fn success() -> Rgba {
    rgb(SUCCESS)
}

pub fn warning() -> Rgba {
    rgb(WARNING)
}

pub fn danger() -> Rgba {
    rgb(DANGER)
}

/// 微信式出站气泡绿（浅色 #95EC69，深色压暗保证白字可读）
pub fn chat_out(dark: bool) -> Rgba {
    if dark {
        rgb(0x2c5e35)
    } else {
        rgb(0x95ec69)
    }
}

pub fn white() -> Rgba {
    rgb(0xffffff)
}

pub fn clear() -> Rgba {
    rgb(0x000000).alpha(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_is_translucent_but_readable() {
        assert!(panel_bg(true).a > 0.8 && panel_bg(true).a < 1.0);
    }

    #[test]
    fn radius_tokens_match_design() {
        assert_eq!(RADIUS_PANEL, 22.0);
        assert_eq!(RADIUS_ITEM, 14.0);
    }
}
