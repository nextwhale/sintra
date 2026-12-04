//! 托盘弹出的玻璃面板：最近、扫码、设置三页。

use std::rc::Rc;

use ls_core::i18n::{tr, Lang, Tr};
use ls_core::transfer::Kind;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::icons::{self, Icon};
use crate::model::{Device, Platform};
use crate::pet::Skin;
use crate::state::{self, Page, State, Tab};
use crate::theme;
use crate::widgets;

pub const WIDTH: f32 = 300.0;
pub const HEIGHT: f32 = 380.0;
/// 文件接收提示窗
pub const OFFER_WIDTH: f32 = 320.0;
pub const OFFER_HEIGHT: f32 = 240.0;

/// 右上角的文件接收提示：每条待确认的文件都能「接收 / 拒绝」
pub fn offer_content() -> impl IntoElement {
    let s = state::state();
    let list_state = s.clone();
    let dark = s.dark.get();

    view()
        .w(px(OFFER_WIDTH))
        .h(px(OFFER_HEIGHT))
        .flex_col()
        .gap(px(theme::GAP))
        .p(px(theme::PAD))
        .rounded(px(theme::RADIUS_PANEL))
        .border(px(1.0))
        .border_color(move || theme::line(dark))
        .bg(move || theme::panel_bg(dark))
        .window_drag(true)
        .child(
            text("文件接收")
                .text_size(px(theme::FS_SMALL + 1.0))
                .text_color(move || theme::text_color(dark)),
        )
        .child(
            scroll()
                .flex_1()
                .window_drag(false)
                .child(dynamic(move || offer_list(&list_state))),
        )
}

fn offer_list(s: &Rc<State>) -> AnyElement {
    let items = s.pending.get();
    let t = tr(s.lang.get());
    let dark = s.dark.get();

    if items.is_empty() {
        return view().into_element();
    }

    let mut column = view().flex_col().gap(px(6.0)).w_full();

    for offer in &items {
        let accept_state = s.clone();
        let reject_state = s.clone();
        let accept_id = offer.id.clone();
        let reject_id = offer.id.clone();

        column = column.child(
            view()
                .flex_col()
                .gap(px(6.0))
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(theme::RADIUS_ITEM))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .child(
                    text(t.file_offer.replace("{}", &offer.from))
                        .w_full()
                        .truncate()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::muted()),
                )
                .child(
                    text(ellipsize_by(&offer.name, 236.0))
                        .w_full()
                        .truncate()
                        .text_size(px(theme::FS_SMALL + 1.0))
                        .text_color(move || theme::text_color(dark)),
                )
                .child(
                    text(size_label(offer.size))
                        .text_size(px(theme::FS_SMALL - 1.0))
                        .text_color(|| theme::muted()),
                )
                .child(
                    view()
                        .flex_row()
                        .gap(px(6.0))
                        .w_full()
                        .window_drag(false)
                        .child(offer_button(t.action_accept, true, dark, move || {
                            accept_state.accept_offer(&accept_id)
                        }))
                        .child(offer_button(t.action_reject, false, dark, move || {
                            reject_state.reject_offer(&reject_id)
                        })),
                ),
        );
    }

    column.into_element()
}

fn offer_button(
    label: &'static str,
    primary: bool,
    dark: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .py(px(5.0))
        .rounded(px(999.0))
        .bg(move || {
            if primary {
                theme::brand()
            } else {
                theme::surface(dark)
            }
        })
        .border(px(1.0))
        .border_color(move || {
            if primary {
                theme::clear()
            } else {
                theme::line(dark)
            }
        })
        .child(
            text(label)
                .text_size(px(theme::FS_SMALL))
                .text_color(move || if primary { theme::white() } else { theme::muted() }),
        )
        .on_press(move || on_press())
}

/// 「1.2 MB」这样的文件大小；未知（0）返回空串
fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;

    if bytes == 0 {
        return String::new();
    }

    let size = bytes as f64;

    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else if size < KB * KB * KB {
        format!("{:.1} MB", size / (KB * KB))
    } else {
        format!("{:.1} GB", size / (KB * KB * KB))
    }
}

/// 面板内容。
///
/// NSH 的组件只渲染一次（reactive-components.md），所以动态部分必须用
/// [`dynamic`] / [`when`] 绑定到信号；否则点了页签界面不会变。
pub fn content() -> impl IntoElement {
    let s = state::state();
    let line_state = s.clone();
    let bg_state = s.clone();
    let head_state = s.clone();
    let pages_state = s.clone();

    view()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .flex_col()
        .gap(px(theme::GAP))
        .p(px(theme::PAD))
        .rounded(px(theme::RADIUS_PANEL))
        .border(px(1.0))
        .border_color(move || theme::line(line_state.dark.get()))
        .bg(move || theme::panel_bg(bg_state.dark.get()))
        .child(dynamic(move || header(head_state.clone())))
        .child(dynamic(move || pages(pages_state.clone())))
        .child(dynamic(move || body(s.clone())))
}

fn body(s: Rc<State>) -> impl IntoElement {
    let page = s.page.get();
    let t = tr(s.lang.get());
    let dark = s.dark.get();

    match page {
        Page::People => people(s, t, dark).into_element(),
        Page::Qr => qr(dark).into_element(),
        Page::Setup => setup(s, t, dark).into_element(),
        Page::Chat => chat(s, t, dark).into_element(),
        Page::Lang => lang_page(s, dark).into_element(),
    }
}

fn header(s: Rc<State>) -> impl IntoElement {
    let t = tr(s.lang.get());
    let dark = s.dark.get();

    let scan = s.clone();

    view()
        .flex_row()
        .items_center()
        .justify_between()
        .window_drag(true)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(t.app_name)
                        .text_size(px(17.0))
                        .text_color(move || theme::text_color(dark)),
                )
                // 二维码：名字后面的小按钮，点开二维码页（PC 没有摄像头，只能被扫）
                .child(
                    view()
                        .p(px(2.0))
                        .rounded(px(7.0))
                        .window_drag(false)
                        .on_press(move || scan.page.set(Page::Qr))
                        .child(icons::icon(Icon::Qr, 18.0, theme::muted())),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(widgets::dot(theme::success(), 7.0))
                .child(
                    text(t.status_online)
                        .text_size(px(11.0))
                        .text_color(|| theme::brand()),
                ),
        )
}

fn pages(s: Rc<State>) -> impl IntoElement {
    let t = tr(s.lang.get());
    let page = s.page.get();
    let recent = s.clone();

    view()
        .flex_row()
        .gap(px(6.0))
        .window_drag(false)
        .child(widgets::pill(
            Some(Icon::Clock),
            t.page_recent,
            page == Page::People,
            move || recent.page.set(Page::People),
        ))
        .child(widgets::pill(
            Some(Icon::Settings),
            t.page_setup,
            page == Page::Setup,
            move || s.page.set(Page::Setup),
        ))
}

/* ---------- 最近 ---------- */

fn people(s: Rc<State>, t: &'static Tr, dark: bool) -> impl IntoElement {
    let tab = s.tab.get();

    let favorites_tab = s.clone();
    let others_tab = s.clone();
    let grid_state = s.clone();
    let inbox_state = s;

    view()
        .flex_col()
        .gap(px(theme::GAP))
        .flex_1()
        // 手机/别的设备发来的东西：只在收件箱这一层重建
        .child(dynamic(move || received(&inbox_state, dark)))
        // 联系人框：tabs 在框内顶部，切换只换框里的网格
        .child(
            view()
                .flex_col()
                .flex_1()
                .rounded(px(theme::RADIUS_ITEM))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(16.0))
                        .px(px(10.0))
                        .pt(px(4.0))
                        .border_b(px(1.0))
                        .border_b_color(move || theme::line(dark))
                        .window_drag(false)
                        .child(tab_button(
                            t.tab_favorites,
                            tab == Tab::Favorites,
                            move || favorites_tab.tab.set(Tab::Favorites),
                        ))
                        .child(tab_button(t.tab_others, tab == Tab::Others, move || {
                            others_tab.tab.set(Tab::Others)
                        })),
                )
                .child(
                    scroll()
                        .flex_1()
                        .p(px(8.0))
                        // 在线表每 2 秒动一次，只在网格这一层重建，别牵动整页（昵称输入框）
                        .child(dynamic(move || {
                            let tab = grid_state.tab.get();
                            let peers = grid_state.peers.get();

                            // 「已收藏」直接来自收藏表：设备离线/不在网内也还在，只是灰掉
                            let visible: Vec<Device> = if tab == Tab::Others {
                                peers.into_iter().take(50).collect()
                            } else {
                                grid_state
                                    .favorites
                                    .get()
                                    .into_iter()
                                    .map(|contact| {
                                        let live =
                                            peers.iter().find(|peer| peer.id == contact.peer_id);

                                        Device {
                                            id: contact.peer_id,
                                            name: if contact.name.is_empty() {
                                                live.map(|peer| peer.name.clone())
                                                    .unwrap_or_default()
                                            } else {
                                                contact.name
                                            },
                                            platform: Platform::Windows,
                                            ip: live.map(|peer| peer.ip.clone()).unwrap_or_default(),
                                            port: live.map(|peer| peer.port).unwrap_or(0),
                                            trusted: true,
                                            online: live.map(|peer| peer.online).unwrap_or(false),
                                            seen_secs: 0,
                                        }
                                    })
                                    .take(50)
                                    .collect()
                            };

                            grid(&grid_state, visible, tab, t, dark)
                        })),
                ),
        )
}

/// 框内的 tab：选中时品牌色 + 下划线，未选中灰字
fn tab_button(label: &'static str, active: bool, on_press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .pt(px(6.0))
        .pb(px(5.0))
        .border_b(px(2.0))
        .border_b_color(move || {
            if active {
                theme::brand()
            } else {
                theme::clear()
            }
        })
        .child(
            text(label)
                .text_size(px(theme::FS_SMALL))
                .text_color(move || {
                    if active {
                        theme::brand()
                    } else {
                        theme::muted()
                    }
                }),
        )
        .on_press(move || on_press())
}

/// 最近收到：手机扫码发来的文字/文件，最多露三条
fn received(s: &Rc<State>, dark: bool) -> AnyElement {
    let items = s.received.get();

    if items.is_empty() {
        return view().into_element();
    }

    let mut column = view()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .child(
            text("最近收到")
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        );

    for item in items.iter().take(3) {
        let tag = match item.kind {
            Kind::Text => "文字",
            Kind::File => "文件",
        };

        column = column.child(
            view()
                .flex_col()
                .gap(px(2.0))
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(theme::RADIUS_ITEM))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            text(format!("{} · {tag}", item.from))
                                .flex_1()
                                .truncate()
                                .text_size(px(theme::FS_SMALL - 1.0))
                                .text_color(|| theme::muted()),
                        )
                        .child(
                            text(ago(item.at))
                                .text_size(px(theme::FS_SMALL - 1.0))
                                .text_color(|| theme::muted()),
                        ),
                )
                .child(
                    text(ellipsize_by(&item.text, 236.0))
                        .w_full()
                        .truncate()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(move || theme::text_color(dark)),
                ),
        );
    }

    column.into_element()
}

/// 「刚刚 / N 分钟前 / N 小时前」
fn ago(at: std::time::Instant) -> String {
    match at.elapsed().as_secs() {
        0..=59 => "刚刚".to_owned(),
        60..=3599 => format!("{} 分钟前", at.elapsed().as_secs() / 60),
        secs => format!("{} 小时前", secs / 3600),
    }
}

/// 和某个联系人的会话页：发文字、发文件、收藏
fn chat(s: Rc<State>, t: &'static Tr, dark: bool) -> impl IntoElement {
    let peer = s.active_peer();
    let name = peer.as_ref().map(|peer| peer.name.clone()).unwrap_or_default();
    let online = peer.as_ref().map(|peer| peer.online).unwrap_or(false);
    let peer_id = peer.as_ref().map(|peer| peer.id.clone()).unwrap_or_default();
    let favorite = s.is_favorite(&peer_id);

    let back_state = s.clone();
    let fav_state = s.clone();
    let fav_id = peer_id;
    let fav_name = name.clone();
    let file_state = s.clone();
    let send_state = s.clone();
    let input_state = s.clone();
    let list_state = s;

    view()
        .flex_col()
        .gap(px(8.0))
        .flex_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .window_drag(false)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(3.0))
                        .child(icons::icon(Icon::Back, 14.0, theme::muted()))
                        .child(
                            text("返回")
                                .text_size(px(theme::FS_SMALL))
                                .text_color(|| theme::muted()),
                        )
                        .on_press(move || back_state.close_chat()),
                )
                .child(widgets::avatar(&name, 26.0, online, dark))
                .child(
                    text(ellipsize(&name))
                        .flex_1()
                        .truncate()
                        .text_size(px(theme::FS_SMALL + 1.0))
                        .text_color(move || theme::text_color(dark)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(3.0))
                        .child(icons::icon(
                            if favorite { Icon::StarOn } else { Icon::Star },
                            14.0,
                            if favorite {
                                theme::brand()
                            } else {
                                theme::muted()
                            },
                        ))
                        .child(
                            text(if favorite {
                                t.action_unfavorite
                            } else {
                                t.action_favorite
                            })
                            .text_size(px(theme::FS_SMALL))
                            .text_color(move || {
                                if favorite {
                                    theme::brand()
                                } else {
                                    theme::muted()
                                }
                            }),
                        )
                        .on_press(move || fav_state.toggle_favorite(&fav_id, &fav_name)),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .rounded(px(theme::RADIUS_ITEM))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .p(px(8.0))
                .child(dynamic(move || messages(&list_state, dark))),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .window_drag(false)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(3.0))
                        .flex_shrink_0()
                        .py(px(6.0))
                        .child(icons::icon(Icon::File, 14.0, theme::muted()))
                        .child(
                            text("发送文件")
                                .text_size(px(theme::FS_SMALL))
                                .text_color(|| theme::muted()),
                        )
                        .on_press(move || file_state.send_file()),
                )
                .child({
                    let state = input_state.clone();
                    let submit = input_state.clone();
                    let value_state = input_state;

                    input()
                        .flex_1()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(10.0))
                        .bg(move || theme::panel_bg(dark))
                        .border(px(1.0))
                        .border_color(move || theme::line(dark))
                        .text_size(px(theme::FS_SMALL + 1.0))
                        .text_color(move || theme::text_color(dark))
                        // 响应式 value：发送后 clear_tick 变一下，输入框跟着清空
                        .value(move || {
                            let _ = value_state.clear_tick.get();

                            value_state.draft_text()
                        })
                        .on_change(move |value: &str| state.set_draft(value.to_owned()))
                        .on_submit(move |_: &str| submit.send_draft())
                })
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .flex_shrink_0()
                        .px(px(11.0))
                        .py(px(6.0))
                        .rounded(px(999.0))
                        .bg(|| theme::brand())
                        .on_press(move || send_state.send_draft())
                        .child(icons::icon(Icon::Send, 14.0, theme::white()))
                        .child(
                            text("发送")
                                .text_size(px(theme::FS_SMALL))
                                .text_color(|| theme::white()),
                        ),
                ),
        )
}

/// 会话记录
fn messages(s: &Rc<State>, dark: bool) -> AnyElement {
    let lines = s.lines.get();

    if lines.is_empty() {
        return view()
            .w_full()
            .py(px(theme::PAD))
            .child(
                text("还没有消息，发一条试试")
                    .text_size(px(theme::FS_SMALL))
                    .text_color(|| theme::muted()),
            )
            .into_element();
    }

    let mut column = view().flex_col().gap(px(6.0)).w_full();

    for line in &lines {
        let body = line.text.clone();
        let outgoing = line.outgoing;

        // 简单对齐：自己发的右边留空，收到的左边留空
        let mut bubble = view()
            .w_full()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(theme::RADIUS_ITEM))
            .bg(move || {
                if outgoing {
                    theme::brand().alpha(0.22)
                } else {
                    theme::panel_bg(dark)
                }
            })
            .border(px(1.0))
            .border_color(move || {
                if outgoing {
                    theme::brand().alpha(0.45)
                } else {
                    theme::line(dark)
                }
            })
            .child(
                text(body)
                    .text_size(px(theme::FS_SMALL + 1.0))
                    .text_color(move || theme::text_color(dark)),
            );

        bubble = if outgoing {
            bubble.ml(px(34.0))
        } else {
            bubble.mr(px(34.0))
        };

        column = column.child(bubble);
    }

    column.into_element()
}

/// 联系人网格；空态文案跟页签走
fn grid(s: &Rc<State>, visible: Vec<Device>, tab: Tab, t: &'static Tr, dark: bool) -> AnyElement {
    if visible.is_empty() {
        let label = match tab {
            Tab::Favorites => t.empty_favorites,
            Tab::Others => t.empty_lan,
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

    let mut grid = view().flex_row().flex_wrap().gap(px(theme::GAP)).w_full();

    for peer in &visible {
        let open_state = s.clone();
        let device_id = peer.id.clone();

        grid = grid.child(tile(peer, dark, move || open_state.open_chat(&device_id)));
    }

    grid.into_element()
}

fn tile(peer: &Device, dark: bool, on_open: impl Fn() + 'static) -> impl IntoElement {
    let online = peer.online;
    let name = peer.name.clone();

    view()
        .w(px(84.0))
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .on_press(move || on_open())
        .child(widgets::avatar(&name, 44.0, online, dark))
        .child(
            text(ellipsize(&name))
                .w(px(84.0))
                .truncate()
                .text_center()
                // 比正文再小 1px：24 字的昵称也能多露出几个字
                .text_size(px(theme::FS_SMALL - 1.0))
                .text_color(move || {
                    if online {
                        theme::text_color(dark)
                    } else {
                        theme::muted()
                    }
                }),
        )
}

/// 单行省略：NSH 的 `truncate()` 按词断开（「晓伟的 MacBook」只剩「晓伟的…」），
/// 这里按字宽自己裁一刀，尽量多露几个字；`truncate()` 留作兜底。
fn ellipsize(name: &str) -> String {
    ellipsize_by(name, 66.0)
}

/// 同上，`budget` 是这一行能用的宽度（px，已扣掉省略号）
fn ellipsize_by(name: &str, budget: f32) -> String {
    let mut used = 0.0;
    let mut out = String::new();

    for ch in name.chars() {
        let width = if ch.is_ascii() { 6.2 } else { 11.0 };

        if used + width > budget {
            out.push('…');

            return out;
        }

        used += width;
        out.push(ch);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_untouched() {
        assert_eq!(ellipsize("书房台式"), "书房台式");
        assert_eq!(ellipsize(""), "");
    }

    #[test]
    fn long_cjk_names_get_an_ellipsis() {
        let cut = ellipsize("晓伟的 MacBook Pro");

        assert!(cut.ends_with('…'));
        // 至少比 NSH 按词断开（只有「晓伟的…」）露出更多
        assert!(cut.chars().count() > 4, "{cut}");
    }

    #[test]
    fn ascii_names_fit_more_characters() {
        let cut = ellipsize("office-desktop-01");

        assert!(cut.chars().count() > 8, "{cut}");
    }
}

/* ---------- 扫码 ---------- */

fn qr(dark: bool) -> impl IntoElement {
    let url = crate::qr::pair_url();

    let card: AnyElement = match crate::qr::image_source(&url, crate::qr::SIZE) {
        Some(source) => view()
            .rounded(px(theme::RADIUS_ITEM))
            .bg(|| theme::white())
            .p(px(10.0))
            .child(
                image(source)
                    .w(px(crate::qr::SIZE))
                    .h(px(crate::qr::SIZE)),
            )
            .into_element(),
        None => view()
            .w(px(crate::qr::SIZE + 20.0))
            .h(px(crate::qr::SIZE + 20.0))
            .rounded(px(theme::RADIUS_ITEM))
            .items_center()
            .justify_center()
            .bg(move || theme::surface(dark))
            .border(px(1.0))
            .border_color(move || theme::line(dark))
            .child(
                text("二维码生成失败")
                    .text_size(px(theme::FS_SMALL))
                    .text_color(|| theme::muted()),
            )
            .into_element(),
    };

    view()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme::GAP))
        .child(card)
        .child(
            text(url)
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
}

/* ---------- 设置 ---------- */

fn setup(s: Rc<State>, t: &'static Tr, dark: bool) -> impl IntoElement {
    // 不直接读 `name` 信号：输入框由自己持有文本，逐字输入不重建
    let name = s.name_text();
    let auto = s.auto_name();
    let pet = s.pet.get();

    let name_change = s.clone();
    let name_submit = s.clone();
    let dark_toggle = s.clone();
    let pet_toggle = s.clone();

    let mut column = view()
        .flex_col()
        .gap(px(theme::GAP))
        .child(widgets::section(t.setup_name))
        .child(
            input()
                .default_value(name)
                .placeholder(auto)
                .max_length(crate::state::NAME_LIMIT as u32)
                .text_size(px(13.0))
                .text_color(move || theme::text_color(dark))
                .on_change(move |value: &str| name_change.stage_name(value))
                .on_submit(move |value: &str| {
                    name_submit.stage_name(value);
                    name_submit.commit_name();
                })
                .w_full()
                .p(px(9.0))
                .rounded(px(8.0))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .window_drag(false),
        )
        .child(
            text(t.rename_too_long)
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
        .child(widgets::section(t.setup_dark))
        .child(widgets::switch(dark, dark, move || {
            let next = !dark_toggle.dark.get();
            dark_toggle.set_dark(next)
        }))
        .child(widgets::section(t.setup_pet))
        .child(widgets::switch(pet, dark, move || {
            let next = !pet_toggle.pet.get();
            pet_toggle.set_pet(next)
        }))
        .child(widgets::section(t.setup_skin))
        .child(
            view()
                .flex_row()
                .gap(px(6.0))
                .child(skin_choice(t.skin_kangaroo, Skin::Kangaroo, s.clone()))
                .child(skin_choice(t.skin_whale, Skin::Whale, s.clone()))
                .child(skin_choice(t.skin_boat, Skin::Boat, s.clone())),
        );

    column = column
        .child(widgets::section(t.setup_language_debug))
        .child(lang_trigger(s.clone()));

    scroll().flex_1().child(column)
}

/// 语言行：点开进入独立的语言列表页
fn lang_trigger(s: Rc<State>) -> impl IntoElement {
    let current = s.lang.get();
    let dark = s.dark.get();

    view()
        .flex_row()
        .items_center()
        .w_full()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(theme::RADIUS_ITEM))
        .bg(move || theme::surface(dark))
        .border(px(1.0))
        .border_color(move || theme::line(dark))
        .window_drag(false)
        .on_press(move || s.page.set(Page::Lang))
        .child(
            text(current.native())
                .flex_1()
                .text_size(px(theme::FS_SMALL))
                .text_color(move || theme::text_color(dark)),
        )
        .child(
            text("▾")
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
}

/// 语言列表：独立一页，永远在可视区域内，比浮层可靠（面板只有 380 高）
fn lang_page(s: Rc<State>, dark: bool) -> impl IntoElement {
    let current = s.lang.get();
    let back = s.clone();

    let mut list = view().flex_col().gap(px(2.0)).w_full();

    for lang in Lang::ALL {
        let pick = s.clone();
        let active = lang == current;

        list = list.child(
            view()
                .flex_row()
                .items_center()
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .window_drag(false)
                .bg(move || {
                    if active {
                        theme::brand().alpha(0.16)
                    } else {
                        theme::clear()
                    }
                })
                .on_press(move || {
                    pick.set_lang(lang);
                    pick.page.set(Page::Setup);
                })
                .child(
                    text(lang.native())
                        .flex_1()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(move || {
                            if active {
                                theme::brand()
                            } else {
                                theme::text_color(dark)
                            }
                        }),
                )
                .child(
                    text(if active { "✓" } else { "" })
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::brand()),
                ),
        );
    }

    view()
        .flex_col()
        .gap(px(8.0))
        .flex_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .window_drag(false)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(3.0))
                        .child(icons::icon(Icon::Back, 14.0, theme::muted()))
                        .child(
                            text("返回")
                                .text_size(px(theme::FS_SMALL))
                                .text_color(|| theme::muted()),
                        )
                        .on_press(move || back.page.set(Page::Setup)),
                )
                .child(
                    text("语言")
                        .flex_1()
                        .text_size(px(theme::FS_SMALL + 1.0))
                        .text_color(move || theme::text_color(dark)),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .rounded(px(theme::RADIUS_ITEM))
                .bg(move || theme::surface(dark))
                .p(px(6.0))
                .child(list),
        )
}


fn skin_choice(label: &'static str, skin: Skin, s: Rc<State>) -> impl IntoElement {
    let active = s.skin.get() == skin;

    view()
        .w(px(72.0))
        .py(px(7.0))
        .items_center()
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
        })
        .child(
            text(label)
                .text_size(px(theme::FS_SMALL))
                .text_color(move || if active { theme::white() } else { theme::muted() }),
        )
        .on_press(move || s.set_skin(skin))
}
