//! 图鉴：玻璃面板里用到的颜色、圆角、阴影与组件状态。
//!
//! 用 `--preview` 启动时单独弹一个窗口，方便改 token 时逐项目检。

use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::theme;
use crate::widgets;

pub const WIDTH: f32 = 420.0;
pub const HEIGHT: f32 = 680.0;

pub fn content() -> impl IntoElement {
    view()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .flex_col()
        .gap(px(14.0))
        .p(px(18.0))
        .rounded(px(theme::RADIUS_PANEL))
        .bg(|| theme::panel_bg(true))
        .border(px(1.0))
        .border_color(|| theme::line(true))
        .window_drag(true)
        .child(
            text("轻传 · 图鉴")
                .text_size(px(18.0))
                .text_color(|| theme::text_color(true)),
        )
        .child(
            text("玻璃面板 / 颜色 / 组件")
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
        .child(card(
            "颜色",
            view().flex_row().gap(px(8.0))
                .child(swatch("品牌", theme::brand()))
                .child(swatch("成功", theme::success()))
                .child(swatch("警告", theme::warning()))
                .child(swatch("次文字", theme::muted()))
                .into_element(),
        ))
        .child(card(
            "胶囊",
            view().flex_row().gap(px(6.0))
                .child(widgets::pill(Some(Icon::Chat), "消息", true, || {}))
                .child(widgets::pill(Some(Icon::Contacts), "联系人", false, || {}))
                .child(widgets::pill(Some(Icon::Settings), "设置", false, || {}))
                .into_element(),
        ))
        .child(card(
            "开关",
            view().flex_row().gap(px(10.0))
                .child(widgets::switch(true, true, || {}))
                .child(widgets::switch(false, true, || {}))
                .into_element(),
        ))
        .child(card(
            "头像",
            view().flex_row().gap(px(10.0))
                .child(avatar_sample("晓伟的 MacBook", true))
                .child(avatar_sample("Pixel 8", false))
                .into_element(),
        ))
        .child(card(
            "形象",
            view().flex_row().gap(px(8.0))
                .child(
                    text("Kangaroo")
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::text_color(true)),
                )
                .child(
                    text("Whale")
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::text_color(true)),
                )
                .child(
                    text("Boat")
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::text_color(true)),
                )
                .into_element(),
        ))
}

fn card(title: &'static str, body: AnyElement) -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(8.0))
        .p(px(12.0))
        .rounded(px(theme::RADIUS_ITEM))
        .bg(|| theme::surface(true))
        .border(px(1.0))
        .border_color(|| theme::line(true))
        .child(
            text(title)
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
        .child(body)
}

fn swatch(label: &'static str, color: nsh_core::color::Rgba) -> impl IntoElement {
    view()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .child(
            view()
                .w(px(48.0))
                .h(px(28.0))
                .rounded(px(8.0))
                .bg(move || color),
        )
        .child(
            text(label)
                .text_size(px(10.0))
                .text_color(|| theme::muted()),
        )
}

fn avatar_sample(name: &str, online: bool) -> impl IntoElement {
    widgets::avatar(name.to_owned(), 0, 44.0, online, true, Some(crate::model::DeviceKind::Pc))
}
