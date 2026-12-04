//! 设计令牌（颜色 / 圆角 / 间距 / 字号）与玻璃极简样式。
//!
//! 原则：视图里不写死颜色，一律引用这里的 token 或用这里返回的样式闭包。

use iced::theme::Palette;
use iced::widget::{button, container, text_input};
use iced::{Border, Color, Shadow, Theme, Vector};

/* ---------- 颜色 ---------- */

/// 面板底色：rgba(22,25,32,.88)，玻璃感靠半透明叠桌面
pub const PANEL_BG: Color = Color::from_rgba8(22, 25, 32, 0.88);
/// 不依赖窗口 alpha 的实心底色（Windows 的交换链不向 DWM 透传 alpha）
pub const PANEL_SOLID: Color = Color::from_rgba8(20, 23, 30, 1.0);
/// 次级面：rgba(255,255,255,.075)
pub const SURFACE: Color = Color::from_rgba8(255, 255, 255, 0.075);
/// 描边：1px rgba(255,255,255,.13)
pub const LINE: Color = Color::from_rgba8(255, 255, 255, 0.13);
pub const TEXT: Color = Color::from_rgb8(0xf3, 0xf6, 0xfb);
pub const TEXT_MUTED: Color = Color::from_rgb8(0x9a, 0xa4, 0xb5);
pub const BRAND: Color = Color::from_rgb8(0x3b, 0x82, 0xf6);
pub const BRAND_PRESSED: Color = Color::from_rgb8(0x25, 0x63, 0xeb);
pub const DANGER: Color = Color::from_rgb8(0xef, 0x44, 0x44);
/// 在线小圆点
pub const SUCCESS: Color = Color::from_rgb8(0x22, 0xc5, 0x5e);
pub const WARNING: Color = Color::from_rgb8(0xf5, 0x9e, 0x0b);

/* ---------- 圆角 / 间距 / 字号 ---------- */

pub const RADIUS_PANEL: f32 = 22.0;
pub const RADIUS_ITEM: f32 = 14.0;
pub const GAP: f32 = 10.0;
pub const PAD: f32 = 14.0;
pub const FS_TITLE: f32 = 15.0;
pub const FS_BODY: f32 = 13.0;
pub const FS_SMALL: f32 = 12.0;

/// 把颜色格式化成 `#rrggbb`（alpha 不参与，便于和设计稿比对）
pub fn hex(color: Color) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(color.r),
        channel(color.g),
        channel(color.b)
    )
}

/// 按明暗构主题。浅色模式只在用户主动切换时用。
pub fn build(dark: bool) -> Theme {
    let (name, background, text) = if dark {
        ("轻传 · 深色", Color::from_rgb8(22, 25, 32), TEXT)
    } else {
        ("轻传 · 浅色", Color::from_rgb8(246, 247, 250), Color::from_rgb8(16, 20, 28))
    };

    Theme::custom(
        name.to_string(),
        Palette {
            background,
            text,
            primary: BRAND,
            success: SUCCESS,
            warning: WARNING,
            danger: DANGER,
        },
    )
}

pub fn is_dark(theme: &Theme) -> bool {
    let background = theme.palette().background;
    (background.r + background.g + background.b) / 3.0 < 0.5
}

/// 投影 0 22 54 rgba(0,0,0,.48)
pub fn shadow() -> Shadow {
    Shadow {
        color: Color::from_rgba(0.0, 0.0, 0.0, 0.48),
        offset: Vector::new(0.0, 22.0),
        blur_radius: 54.0,
    }
}

/* ---------- 容器样式 ---------- */

/// 玻璃面板：半透明底 + 1px 描边 + 投影近似系统模糊
pub fn glass(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(PANEL_BG.into()),
            border: Border {
                color: LINE,
                width: 1.0,
                radius: RADIUS_PANEL.into(),
            },
            shadow: shadow(),
            ..container::Style::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgba8(246, 247, 250, 0.94).into()),
            border: Border {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.10),
                width: 1.0,
                radius: RADIUS_PANEL.into(),
            },
            shadow: shadow(),
            ..container::Style::default()
        }
    }
}

/// 与 `glass` 同形，但底色不透明（Windows 无窗口 alpha 时的回落）
pub fn glass_solid(theme: &Theme) -> container::Style {
    let mut style = glass(theme);
    style.background = Some(
        if is_dark(theme) {
            PANEL_SOLID
        } else {
            Color::from_rgba8(246, 247, 250, 1.0)
        }
        .into(),
    );
    style
}

/// 面板里的次级卡片
pub fn card(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(
            if is_dark(theme) {
                SURFACE
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.04)
            }
            .into(),
        ),
        border: Border {
            color: LINE,
            width: 1.0,
            radius: RADIUS_ITEM.into(),
        },
        ..container::Style::default()
    }
}

/// 胶囊标签：选中时品牌实底白字
pub fn pill(theme: &Theme, active: bool) -> container::Style {
    if active {
        container::Style {
            background: Some(BRAND.into()),
            text_color: Some(Color::WHITE),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            },
            ..container::Style::default()
        }
    } else {
        container::Style {
            background: Some(
                if is_dark(theme) {
                    SURFACE
                } else {
                    Color::from_rgba(0.0, 0.0, 0.0, 0.04)
                }
                .into(),
            ),
            text_color: Some(TEXT_MUTED),
            border: Border {
                color: LINE,
                width: 1.0,
                radius: 999.0.into(),
            },
            ..container::Style::default()
        }
    }
}

/* ---------- 按钮样式 ---------- */

pub fn primary(_theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => BRAND_PRESSED,
        button::Status::Disabled => SURFACE,
        button::Status::Active => BRAND,
    };

    button::Style {
        background: Some(background.into()),
        text_color: if matches!(status, button::Status::Disabled) {
            TEXT_MUTED
        } else {
            Color::WHITE
        },
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: RADIUS_ITEM.into(),
        },
        ..button::Style::default()
    }
}

pub fn ghost(theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Color::from_rgba(1.0, 1.0, 1.0, 0.13)
        }
        button::Status::Disabled => Color::TRANSPARENT,
        button::Status::Active => {
            if is_dark(theme) {
                SURFACE
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.05)
            }
        }
    };

    button::Style {
        background: Some(background.into()),
        text_color: if matches!(status, button::Status::Disabled) {
            TEXT_MUTED
        } else if is_dark(theme) {
            TEXT
        } else {
            Color::from_rgb8(16, 20, 28)
        },
        border: Border {
            color: LINE,
            width: 1.0,
            radius: RADIUS_ITEM.into(),
        },
        ..button::Style::default()
    }
}

pub fn danger(_theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => DANGER,
        button::Status::Disabled => SURFACE,
        button::Status::Active => Color::from_rgba8(239, 68, 68, 0.18),
    };

    button::Style {
        background: Some(background.into()),
        text_color: if matches!(status, button::Status::Active) {
            DANGER
        } else if matches!(status, button::Status::Disabled) {
            TEXT_MUTED
        } else {
            Color::WHITE
        },
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: RADIUS_ITEM.into(),
        },
        ..button::Style::default()
    }
}

/* ---------- 输入框 ---------- */

pub fn field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let focused = matches!(
        status,
        text_input::Status::Focused { .. } | text_input::Status::Hovered
    );

    text_input::Style {
        background: if is_dark(theme) {
            SURFACE.into()
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, 0.04).into()
        },
        border: Border {
            color: if focused { BRAND } else { LINE },
            width: 1.0,
            radius: RADIUS_ITEM.into(),
        },
        icon: TEXT_MUTED,
        placeholder: TEXT_MUTED,
        value: if is_dark(theme) {
            TEXT
        } else {
            Color::from_rgb8(16, 20, 28)
        },
        selection: BRAND_PRESSED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_matches_design() {
        assert_eq!(hex(BRAND), "#3b82f6");
        assert_eq!(hex(BRAND_PRESSED), "#2563eb");
        assert_eq!(hex(DANGER), "#ef4444");
    }

    #[test]
    fn panel_is_translucent_but_readable() {
        assert!(PANEL_BG.a > 0.8 && PANEL_BG.a < 1.0);
        assert_eq!(hex(PANEL_BG), "#161920");
    }

    #[test]
    fn radius_tokens_match_design() {
        assert_eq!(RADIUS_PANEL, 22.0);
        assert_eq!(RADIUS_ITEM, 14.0);
    }

    #[test]
    fn solid_panel_is_fully_opaque() {
        assert_eq!(PANEL_SOLID.a, 1.0, "实心底色不能带透明度");
        assert_eq!(hex(PANEL_SOLID), "#14171e");
    }
}
