//! 通用组件：头像、胶囊标签、开关、圆点、分组标题。
//!
//! 只做视觉，不持有状态；颜色一律取自 `theme` 的 token。

use nsh_core::prelude::*;

use crate::icons::{self, Icon};
use crate::theme;

/// 圆头像：内置编号（1..=20）画对应脸谱，0 则按首字符画品牌色圆；
/// 离线整体压暗、不带任何徽标。
///
/// 在线时右下角压绿色在线点；`device` 为 `Some` 时再垫一枚设备图标（PC/手机/平板，
/// 无底色无边框），图标整体压出头像边线、绿点叠在图标右下角——聊天气泡里的头像
/// 传 `None`，只留绿点。
/// `name` 收 `String`：返回类型在 2024 edition 会捕获入参生命周期，
/// 借用入参会把调用处一起拖下水
pub fn avatar(
    name: String,
    avatar: u8,
    size: f32,
    online: bool,
    dark: bool,
    device: Option<crate::model::DeviceKind>,
) -> impl IntoElement {
    let initial = name.chars().next().map(String::from).unwrap_or_default();

    let base = if avatar > 0 {
        view().relative().w(px(size)).h(px(size)).opacity(if online {
            1.0
        } else {
            0.55
        })
        .child(crate::avatar::element(avatar, size))
    } else {
        view()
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
            )
    };

    if !online {
        return base.into_element();
    }

    let dot = (size * 0.20).round();

    let Some(device) = device else {
        // 无设备图标：绿点直接贴在头像 45° 边线上
        let bc = size / 2.0 + size * 0.283;
        let dx = bc - dot / 2.0;

        return base
            .child(
                view()
                    .absolute()
                    .w(px(dot))
                    .h(px(dot))
                    .rounded(px(dot / 2.0))
                    .bg(|| theme::success())
                    .border(px(1.5))
                    .border_color(move || theme::panel_bg(dark))
                    .translate_x(px(dx))
                    .translate_y(px(dx)),
            )
            .into_element();
    };

    // 徽标只画设备图标本体：无底色、无边框、无内衬；
    // 位置在右下压出边线的基础上再往左上回移 1/3 徽标尺寸，绿点随徽标一起走。
    let badge = (size * 0.44).round();
    let bc = size / 2.0 + size * 0.44 - badge / 3.0;
    let bx = bc - badge / 2.0;
    let by = bx;
    let icon_kind = match device {
        crate::model::DeviceKind::Pc => Icon::Pc,
        crate::model::DeviceKind::Mobile => Icon::Phone,
        crate::model::DeviceKind::Pad => Icon::Pad,
    };
    // 绿点贴着图标右下角（留 35% 点径的入量）
    let dx = bx + badge - dot * 0.35 - dot / 2.0;
    let dy = by + badge - dot * 0.35 - dot / 2.0;

    base.child(
        view()
            .absolute()
            .w(px(badge))
            .h(px(badge))
            .items_center()
            .justify_center()
            .child(icons::icon(icon_kind, badge * 0.95, theme::muted()))
            .translate_x(px(bx))
            .translate_y(px(by)),
    )
    .child(
        view()
            .absolute()
            .w(px(dot))
            .h(px(dot))
            .rounded(px(dot / 2.0))
            .bg(|| theme::success())
            .border(px(1.5))
            .border_color(move || theme::panel_bg(dark))
            .translate_x(px(dx))
            .translate_y(px(dy)),
    )
    .into_element()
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

/// 分组标题（12px、次文字色）
pub fn section(title: &'static str) -> impl IntoElement {
    text(title)
        .text_size(px(theme::FS_SMALL))
        .text_color(|| theme::muted())
}
