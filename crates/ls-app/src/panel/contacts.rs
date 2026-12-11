//! 「联系人」tab：控制栏 + 网格/列表切换。

use std::rc::Rc;

use ls_core::i18n::Tr;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::icons::{self, Icon};
use crate::model::Device;
use crate::panel::ellipsize;
use crate::state::{ContactLayout, State};
use crate::{theme, widgets};

pub fn content(s: &Rc<State>, t: &'static Tr, dark: bool) -> AnyElement {
    let control_state = s.clone();
    let list_state = s.clone();

    view()
        .flex_col()
        .flex_1()
        .rounded(px(theme::RADIUS_ITEM))
        .bg(move || theme::surface(dark))
        .border(px(1.0))
        .border_color(move || theme::line(dark))
        .child(dynamic(move || controls(&control_state, t, dark)))
        .child(
            scroll()
                .flex_1()
                .p(px(8.0))
                .child(dynamic(move || devices(&list_state, t, dark))),
        )
        .into_element()
}

fn controls(s: &Rc<State>, t: &'static Tr, dark: bool) -> AnyElement {
    let layout = s.contact_layout.get();
    let layout_state = s.clone();
    let fav_state = s.clone();
    let filter_change = s.clone();
    // 非受控输入：只用当前值做初值，逐字输入不触发本行重建（重建会让
    // 占位文字与已输入文本叠在一起）；重绘时用 untracked 读回填
    let filter_seed = s.contact_filter.get_untracked();

    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(5.0))
        .border_b(px(1.0))
        .border_b_color(move || theme::line(dark))
        .window_drag(false)
        // 图标显示「点下去会切到」的排列方式
        .child(
            view()
                .p(px(3.0))
                .rounded(px(6.0))
                .on_press(move || {
                    let next = if layout_state.contact_layout.get_untracked() == ContactLayout::Grid
                    {
                        ContactLayout::List
                    } else {
                        ContactLayout::Grid
                    };
                    layout_state.contact_layout.set(next);
                })
                .child(icons::icon(
                    if layout == ContactLayout::Grid {
                        Icon::List
                    } else {
                        Icon::Qr
                    },
                    16.0,
                    theme::muted(),
                )),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .on_press(move || {
                    let next = !fav_state.only_favorites.get_untracked();
                    fav_state.only_favorites.set(next);
                })
                .child(checkbox(s.only_favorites.get(), dark))
                .child(
                    text("仅收藏")
                        .text_size(px(theme::FS_SMALL - 1.0))
                        .text_color(|| theme::muted()),
                ),
        )
        .child(
            input()
                .flex_1()
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(move || theme::panel_bg(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .text_size(px(theme::FS_SMALL - 1.0))
                .text_color(move || theme::text_color(dark))
                .placeholder(t.filter_hint)
                .default_value(filter_seed)
                .on_change(move |value: &str| filter_change.contact_filter.set(value.to_owned()))
                .on_submit(move |_: &str| {}),
        )
        .into_element()
}

fn checkbox(checked: bool, dark: bool) -> impl IntoElement {
    view()
        .w(px(14.0))
        .h(px(14.0))
        .rounded(px(4.0))
        .items_center()
        .justify_center()
        .bg(move || {
            if checked {
                theme::brand()
            } else {
                theme::clear()
            }
        })
        .border(px(1.0))
        .border_color(move || {
            if checked {
                theme::brand()
            } else {
                theme::line(dark)
            }
        })
        .child(
            text(if checked { "✓" } else { "" })
                .text_size(px(10.0))
                .text_color(|| theme::white()),
        )
}

fn devices(s: &Rc<State>, t: &'static Tr, dark: bool) -> AnyElement {
    let visible = s.contact_devices();

    if visible.is_empty() {
        let label = if s.only_favorites.get() {
            t.empty_favorites
        } else {
            t.empty_lan
        };

        return view()
            .w_full()
            .py(px(theme::PAD))
            .child(
                text(label)
                    .text_size(px(theme::FS_SMALL))
                    .text_color(|| theme::muted()),
            )
            .into_element();
    }

    if s.contact_layout.get() == ContactLayout::List {
        let mut column = view().flex_col().gap(px(4.0)).w_full();

        for peer in &visible {
            let open_state = s.clone();
            let id = peer.id.clone();
            column = column.child(row(peer, dark, move || open_state.open_chat(&id)));
        }

        return column.into_element();
    }

    let mut grid = view().flex_row().flex_wrap().gap(px(theme::GAP)).w_full();

    for peer in &visible {
        let open_state = s.clone();
        let id = peer.id.clone();
        grid = grid.child(tile(peer, dark, move || open_state.open_chat(&id)));
    }

    grid.into_element()
}

fn tile(peer: &Device, dark: bool, on_open: impl Fn() + 'static) -> impl IntoElement {
    let name = peer.name.clone();
    let online = peer.online;
    let ip = peer.ip.clone();

    view()
        .w(px(84.0))
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .on_press(move || on_open())
        .child(widgets::avatar(
            name.clone(),
            peer.avatar,
            44.0,
            peer.online,
            dark,
            Some(peer.platform.kind()),
        ))
        .child(
            text(ellipsize(&name))
                .w(px(84.0))
                .truncate()
                .text_center()
                .text_size(px(theme::FS_SMALL - 1.0))
                .text_color(move || {
                    if online {
                        theme::text_color(dark)
                    } else {
                        theme::muted()
                    }
                }),
        )
        .child(
            text(ip)
                .w(px(84.0))
                .truncate()
                .text_center()
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
}

fn row(peer: &Device, dark: bool, on_open: impl Fn() + 'static) -> impl IntoElement {
    let name = peer.name.clone();
    let online = peer.online;
    let ip = peer.ip.clone();

    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .w_full()
        .px(px(6.0))
        .py(px(5.0))
        .rounded(px(theme::RADIUS_ITEM))
        .on_press(move || on_open())
        .child(widgets::avatar(
            name.clone(),
            peer.avatar,
            28.0,
            peer.online,
            dark,
            Some(peer.platform.kind()),
        ))
        .child(
            view()
                .flex_col()
                .flex_1()
                .gap(px(1.0))
                .child(
                    text(ellipsize(&name))
                        .flex_1()
                        .truncate()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(move || {
                            if online {
                                theme::text_color(dark)
                            } else {
                                theme::muted()
                            }
                        }),
                )
                // IP 小字：与名字同宽（flex_1），IPv6 过长单行省略
                .child(
                    text(ip)
                        .flex_1()
                        .truncate()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::muted()),
                ),
        )
}
