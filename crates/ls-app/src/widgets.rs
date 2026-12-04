//! 通用组件：头像、胶囊标签、开关、圆点、分组标题。
//!
//! 只做视觉，不持有状态；颜色一律取自 `theme` 的 token。

use nsh_core::color::Rgba;
use nsh_core::prelude::*;

use crate::icons::{self, Icon};
use crate::theme;

/// 圆头像：品牌色 22% 叠加 + 首字符；离线整体压暗
///
/// 在线时右下角压一个绿色圆点，中心落在头像的圆形边线上，
/// 用面板底色描边制造「缺口」。
pub fn avatar(name: &str, size: f32, online: bool, dark: bool) -> impl IntoElement {
    let initial = name.chars().next().map(String::from).unwrap_or_default();

    let dot = (size * 0.27).round();
    // 圆点中心落在 45° 的边线上：半径 size/2，投影 0.707
    let center = size / 2.0 + size * 0.354;
    let inset = center - dot / 2.0;

    let base = view()
        .relative()
        .w(px(size))
        .h(px(size))
        .child(
            view()
                .w(px(size))
                .h(px(size))
                .rounded(px(size / 2.0))
                .items_center()
                .justify_center()
                .bg(move || theme::brand().alpha(if online { 0.28 } else { 0.12 }))
                .opacity(if online { 1.0 } else { 0.55 })
                .child(
                    text(initial)
                        .text_size(px(size * 0.42))
                        .text_color(|| theme::white()),
                ),
        );

    if online {
        base.child(
            view()
                .absolute()
                .w(px(dot))
                .h(px(dot))
                .rounded(px(dot / 2.0))
                .bg(|| theme::success())
                .border(px(2.0))
                .border_color(move || theme::panel_bg(dark))
                .translate_x(px(inset))
                .translate_y(px(inset)),
        )
        .into_element()
    } else {
        base.into_element()
    }
}

/// 胶囊标签，`active` 时品牌实底；`icon` 画在文字前
pub fn pill(
    icon: Option<Icon>,
    label: &'static str,
    active: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let color = if active {
        theme::white()
    } else {
        theme::muted()
    };

    let mut row = view()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .px(px(11.0))
        .py(px(5.0))
        .rounded(px(999.0))
        .bg(move || {
            if active {
                theme::brand()
            } else {
                theme::surface(true)
            }
        })
        .border(px(1.0))
        .border_color(move || {
            if active {
                theme::clear()
            } else {
                theme::line(true)
            }
        });

    if let Some(icon) = icon {
        row = row.child(icons::icon(icon, 14.0, color));
    }

    row.child(
        text(label)
            .text_size(px(theme::FS_SMALL))
            .text_color(move || if active { theme::white() } else { theme::muted() }),
    )
    .on_press(move || on_press())
}

/// 开关：圆角轨道 + 白色滑块
pub fn switch(on: bool, dark: bool, on_toggle: impl Fn() + 'static) -> impl IntoElement {
    view()
        .w(px(38.0))
        .h(px(21.0))
        .rounded(px(11.0))
        .flex_row()
        .items_center()
        .bg(move || {
            if on {
                theme::brand()
            } else {
                theme::track(dark)
            }
        })
        .border(px(1.0))
        .border_color(move || theme::line(dark))
        .child(
            view()
                .w(px(17.0))
                .h(px(17.0))
                .rounded(px(9.0))
                .bg(|| theme::white())
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .ml(px(if on { 18.0 } else { 2.0 })),
        )
        .on_press(move || on_toggle())
}

/// 纯色小圆点（在线状态用）
pub fn dot(color: Rgba, size: f32) -> impl IntoElement {
    view()
        .w(px(size))
        .h(px(size))
        .rounded(px(size / 2.0))
        .bg(move || color)
}

/// 分组标题（12px、次文字色）
pub fn section(title: &'static str) -> impl IntoElement {
    text(title)
        .text_size(px(theme::FS_SMALL))
        .text_color(|| theme::muted())
}
