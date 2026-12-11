//! 托盘弹出的玻璃面板：消息、联系人、扫码、设置。

mod contacts;
mod messages;

use std::rc::Rc;

use ls_core::i18n::{Lang, Tr, tr};
use nsh_core::element::desktop::{popup_menu_at, MenuItem};
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::icons::{self, Icon};
use crate::pet::Skin;
use crate::state::{self, LineStatus, Page, State, Tab};
use crate::theme;
use crate::widgets;
pub const WIDTH: f32 = 300.0;
/// 原「标题行 + 页签行」合并成一行后，省出的高度全部让给消息/联系人列表
pub const HEIGHT: f32 = 412.0;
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
                .text_color(move || {
                    if primary {
                        theme::white()
                    } else {
                        theme::muted()
                    }
                }),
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
        Page::Profile => profile(s, dark).into_element(),
        Page::Chat => chat(s, t, dark).into_element(),
        Page::Lang => lang_page(s, dark).into_element(),
        Page::Ttl => ttl_page(s, dark).into_element(),
        Page::Subnets => {
            // 每次进页都探测一遍候选；进行中不重复起线程
            s.probe_subnets();
            subnets_page(s, dark).into_element()
        }
    }
}

/// 顶部单行：应用名 + 组合页签（消息|联系人）+ 二维码/设置。
///
/// 应用名只做纯文本不加样式；页签是一个连体分段控件；
/// 二维码、设置顺延在同一行右端。
fn header(s: Rc<State>) -> impl IntoElement {
    let t = tr(s.lang.get());
    let dark = s.dark.get();
    let tab = s.tab.get();
    let scan = s.clone();
    let setup = s.clone();
    let profile = s.clone();
    let avatar_state = s.clone();
    let messages_state = s.clone();
    let contacts_state = s.clone();

    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        // 面板钉在托盘处，不允许拖动
        .window_drag(false)
        // 我的头像：点开我的名片页（应用名不在主界面常驻）
        .child(
            view()
                .on_press(move || profile.page.set(Page::Profile))
                .child(dynamic(move || {
                    let name = avatar_state.name.get_untracked();

                    widgets::avatar(
                        name,
                        avatar_state.avatar.get_untracked(),
                        26.0,
                        true,
                        dark,
                        None,
                    )
                })),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .p(px(2.0))
                .rounded(px(999.0))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .child(tab_seg(
                    messages_state,
                    t.tab_messages,
                    tab == Tab::Messages,
                    Tab::Messages,
                ))
                .child(tab_seg(
                    contacts_state,
                    t.tab_contacts,
                    tab == Tab::Contacts,
                    Tab::Contacts,
                )),
        )
        // 中段弹性撑开：二维码、设置贴右缘
        .child(view().flex_1())
        .child(
            view()
                .p(px(2.0))
                .rounded(px(7.0))
                .window_drag(false)
                .on_press(move || scan.page.set(Page::Qr))
                .child(icons::icon(Icon::Qr, 18.0, theme::muted())),
        )
        .child(
            view()
                .p(px(2.0))
                .rounded(px(7.0))
                .window_drag(false)
                .on_press(move || setup.page.set(Page::Setup))
                .child(icons::icon(Icon::Settings, 18.0, theme::muted())),
        )
}

/// 组合页签里的单个分段：选中时品牌实底，未选中透明
fn tab_seg(s: Rc<State>, label: &'static str, active: bool, tab: Tab) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(999.0))
        .bg(move || {
            if active {
                theme::brand()
            } else {
                theme::clear()
            }
        })
        .window_drag(false)
        .on_press(move || {
            s.page.set(Page::People);
            s.tab.set(tab);
        })
        .child(
            text(label).text_size(px(theme::FS_SMALL)).text_color(move || {
                if active {
                    theme::white()
                } else {
                    theme::muted()
                }
            }),
        )
}

/// 消息 / 联系人共用一个面板体，切换只换这里。
fn people(s: Rc<State>, t: &'static Tr, dark: bool) -> AnyElement {
    match s.tab.get() {
        Tab::Messages => messages::content(&s, dark),
        Tab::Contacts => contacts::content(&s, t, dark),
    }
}

/// 「刚刚 / N 分钟前 / N 小时前」
pub(crate) fn ago(at: std::time::Instant) -> String {
    match at.elapsed().as_secs() {
        0..=59 => "刚刚".to_owned(),
        60..=3599 => format!("{} 分钟前", at.elapsed().as_secs() / 60),
        secs => format!("{} 小时前", secs / 3600),
    }
}

/// 和某个联系人的会话页：发文字、发文件、收藏
fn chat(s: Rc<State>, _t: &'static Tr, dark: bool) -> impl IntoElement {
    let peer = s.active_peer();
    let name = peer
        .as_ref()
        .map(|peer| peer.name.clone())
        .unwrap_or_default();
    let online = peer.as_ref().map(|peer| peer.online).unwrap_or(false);
    let peer_id = peer
        .as_ref()
        .map(|peer| peer.id.clone())
        .unwrap_or_default();
    let favorite = s.is_favorite(&peer_id);
    let ttl_on = s.ttl_minutes(&peer_id) > 0;

    let back_state = s.clone();
    let fav_state = s.clone();
    let ttl_state = s.clone();
    let fav_id = peer_id;
    let fav_name = name.clone();
    let file_state = s.clone();
    let send_state = s.clone();
    let input_state = s.clone();
    let reply_state = s.clone();
    let list_state = s.clone();
    let scroll_ref = nsh_core::element::element_ref();
    s.register_chat_scroll(scroll_ref.clone());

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
                .child(widgets::avatar(
                    name.clone(),
                    peer
                        .as_ref()
                        .map(|peer| peer.avatar)
                        .unwrap_or_default(),
                    26.0,
                    online,
                    dark,
                    Some(
                        peer.as_ref()
                            .map(|peer| peer.platform.kind())
                            .unwrap_or(crate::model::DeviceKind::Pc),
                    ),
                ))
                .child(
                    text(ellipsize(&name))
                        .flex_1()
                        .truncate()
                        .text_size(px(theme::FS_SMALL + 1.0))
                        .text_color(move || theme::text_color(dark)),
                )
                // 收藏：只留一枚星形
                .child(
                    view()
                        .p(px(4.0))
                        .child(icons::icon(
                            if favorite { Icon::StarOn } else { Icon::Star },
                            18.0,
                            if favorite {
                                theme::brand()
                            } else {
                                theme::muted()
                            },
                        ))
                        .on_press(move || fav_state.toggle_favorite(&fav_id, &fav_name)),
                )
                // 阅后即焚时效：开启时时钟点亮品牌色，点开独立时效页
                .child(
                    view()
                        .p(px(4.0))
                        .child(icons::icon(
                            Icon::Clock,
                            18.0,
                            if ttl_on {
                                theme::brand()
                            } else {
                                theme::muted()
                            },
                        ))
                        .on_press(move || ttl_state.page.set(Page::Ttl)),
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
                .element_ref(&scroll_ref)
                .child(dynamic(move || chat_messages(&list_state, dark))),
        )
        .child(
            view()
                .flex_col()
                .window_drag(false)
                .child(reply_bar(&reply_state, dark))
                .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .w(px(36.0))
                        .h(px(36.0))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.0))
                        .border(px(1.0))
                        .border_color(move || theme::line(dark))
                        .child(icons::icon(Icon::SendFile, 18.0, theme::muted()))
                        .on_press(move || file_state.send_file()),
                )
                .child({
                    let rebuild = input_state;

                    // NSH 的 default_value 只在节点首次挂载时生效：发送后把
                    // 输入框换一种嵌套结构，强制重挂载才会真正清空；
                    // 逐字输入不动 clear_tick，不重建、不打断输入法
                    dynamic(move || {
                        // 读 clear_tick 建立订阅：发送后触发本 dynamic 重建
                        let _tick = rebuild.clear_tick.get();
                        let state = rebuild.clone();
                        let submit = rebuild.clone();

                        // 高度按「行数 × 行高」精确控制：实测 13px 字体行高约 17px，
                        // 3 行 = 51，加 py(3×2) 与边框(1×2) ≈ 59。
                        // 之前 76/70 都按 21px 行高估大了，外框看着像 3.7 行。
                        let field = input()
                            .flex_1()
                            .min_h(px(30.0))
                            .max_h(px(59.0))
                            .multiline(true)
                            .submit_behavior(SubmitBehavior::Submit)
                            .placeholder("输入消息，Enter 发送")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(10.0))
                            .bg(move || theme::panel_bg(dark))
                            .border(px(1.0))
                            .border_color(move || theme::line(dark))
                            .text_size(px(theme::FS_SMALL + 1.0))
                            .text_color(move || theme::text_color(dark))
                            .default_value(rebuild.draft_text())
                            .on_change(move |value: &str| state.set_draft(value.to_owned()))
                            .on_submit(move |_: &str| submit.send_draft());

                        if rebuild.rebuild_key.get() % 2 == 0 {
                            view().flex_1().child(field).into_element()
                        } else {
                            view().flex_1().child(view().child(field)).into_element()
                        }
                    })
                })
                .child(
                    view()
                        .h(px(36.0))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(13.0))
                        .rounded(px(10.0))
                        .bg(|| theme::brand())
                        .on_press(move || send_state.send_draft())
                        .child(icons::icon(Icon::Send, 14.0, theme::white()))
                        .child(
                            text("发送")
                                .text_size(px(theme::FS_SMALL))
                                .text_color(|| theme::white()),
                        ),
                ),
            ),
        )
}

/// 输入框顶部的回复条：缩略引用 + 关闭
fn reply_bar(s: &Rc<State>, dark: bool) -> AnyElement {
    let state = s.clone();

    dynamic(move || {
        let Some(reply) = state.reply.get() else {
            return view().h(px(0.0)).into_element();
        };

        let close = state.clone();

        view()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .w_full()
            .px(px(8.0))
            .py(px(4.0))
            .mb(px(6.0))
            .rounded(px(8.0))
            .bg(move || theme::surface(dark))
            .border(px(1.0))
            .border_color(move || theme::line(dark))
            .child(
                text(format!("回复：{}", one_line(&reply.text)))
                    .flex_1()
                    .truncate()
                    .text_size(px(theme::FS_SMALL - 1.0))
                    .text_color(|| theme::muted()),
            )
            .child(
                view()
                    .flex_shrink_0()
                    .p(px(2.0))
                    .rounded(px(5.0))
                    .on_press(move || close.clear_reply())
                    .child(icons::icon(Icon::Close, 11.0, theme::muted())),
            )
            .into_element()
    })
}

/// 气泡最大宽度：面板内容约 254，气泡占 186（约 73%），加上头像也 < 90%
const BUBBLE_MAX: f32 = 186.0;
/// 会话文字的最大宽度（气泡左右各 10 的内边距）
const TEXT_MAX: f32 = BUBBLE_MAX - 20.0;

/// 会话记录
fn chat_messages(s: &Rc<State>, dark: bool) -> AnyElement {
    let lines = s.lines.get();
    s.clear_line_refs();
    s.sync_chat_scroll(lines.len());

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

    // 微信式排版：收左发右、两侧头像、间隔超 5 分钟居中显示时间
    let peer = s.active_peer();
    let peer_name = peer
        .as_ref()
        .map(|peer| peer.name.clone())
        .unwrap_or_default();
    let peer_online = peer.as_ref().map(|peer| peer.online).unwrap_or(false);
    let self_name = s.name.get_untracked();
    let self_avatar = s.avatar.get_untracked();
    let peer_avatar = peer.as_ref().map(|peer| peer.avatar).unwrap_or(0);

    let mut column = view().flex_col().gap(px(10.0)).w_full();
    let mut prev: Option<std::time::Instant> = None;

    for line in &lines {
        let show_time = prev.map_or(true, |at| {
            line.at.saturating_duration_since(at).as_secs() > 300
        });
        prev = Some(line.at);

        if show_time {
            column = column.child(
                view().w_full().items_center().child(
                    text(ago(line.at))
                        .text_size(px(theme::FS_SMALL - 2.0))
                        .text_color(|| theme::muted()),
                ),
            );
        }

        let body = line.text.clone();
        let outgoing = line.outgoing;
        let status = line.status;
        let file_name = line.file.as_ref().map(|(name, _)| name.clone());
        let line_id = line.id;

        // 文件消息：附件图标 + 文件名（单行省略）；
        // 文字消息：给定确定宽度，长消息才会折行而不是横向溢出
        let (inner, content_width): (AnyElement, f32) = if let Some(name) = file_name {
            (
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(view().flex_shrink_0().child(icons::icon(
                        Icon::File,
                        15.0,
                        theme::muted(),
                    )))
                    .child(
                        text(name)
                            .max_w(px(120.0))
                            .text_size(px(theme::FS_SMALL + 1.0))
                            .text_color(move || theme::text_color(dark)),
                    )
                    .into_element(),
                141.0,
            )
        } else {
            let natural = estimate_width(&body);
            // 短消息按估宽收窄，长消息恰好卡在 TEXT_MAX，避免气泡被 max_w 裁掉
            let width = if natural > TEXT_MAX {
                TEXT_MAX
            } else {
                (natural + 2.0).max(24.0)
            };

            (
                message_text(&body, dark).w(px(width)).into_element(),
                width,
            )
        };

        // 引用回复：气泡顶部一条可点的缩略引用，点了滚回原消息
        let mut content = view().flex_col().gap(px(4.0));

        if let Some(reply) = &line.reply {
            let jump_state = s.clone();
            let target = reply.id;
            let quote_width = (content_width - 10.0).max(60.0);

            content = content.child(
                view()
                    .w(px(quote_width))
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(move || {
                        if outgoing {
                            theme::panel_bg(dark)
                        } else {
                            theme::surface(dark)
                        }
                    })
                    .border(px(1.0))
                    .border_color(|| theme::brand())
                    .on_press(move || jump_state.reveal_line(target))
                    .child(
                        text(one_line(&reply.text))
                            .w(px((quote_width - 12.0).max(40.0)))
                            .truncate()
                            .text_size(px(theme::FS_SMALL - 1.0))
                            .text_color(|| theme::muted()),
                    ),
            );
        }

        let inner = content.child(inner);

        // 右键：复制（选中优先，否则整条）+ 回复；同时登记行锚点供引用跳转
        let menu_state = s.clone();
        let menu_line = line.clone();
        let row_ref = nsh_core::element::element_ref();
        s.register_line_ref(line_id, row_ref.clone());

        let bubble = view()
            .max_w(px(BUBBLE_MAX))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(10.0))
            .bg(move || {
                if outgoing {
                    theme::chat_out(dark)
                } else {
                    theme::panel_bg(dark)
                }
            })
            .border(px(1.0))
            .border_color(move || {
                if outgoing {
                    theme::clear()
                } else {
                    theme::line(dark)
                }
            })
            .child(inner)
            .on_context_menu(move |event: &nsh_core::ContextMenuEvent| {
                let copy_state = menu_state.clone();
                let copy_text = menu_line.text.clone();
                let reply_state = menu_state.clone();
                let reply_line = menu_line.clone();

                let _ = popup_menu_at(
                    vec![
                        MenuItem::new("复制").on_select(move || copy_state.copy_text(&copy_text)),
                        MenuItem::new("回复")
                            .on_select(move || reply_state.set_reply(&reply_line)),
                    ],
                    event.page_position,
                );
            });

        // 发送状态放到气泡外侧，避免挤占气泡宽度
        let status_el = if outgoing {
            let retry_state = s.clone();

            Some(match status {
                LineStatus::Sending => view()
                    .child(icons::icon(Icon::Clock, 12.0, theme::muted()))
                    .into_element(),
                LineStatus::Sent => view()
                    .child(icons::icon(Icon::Sent, 13.0, theme::success()))
                    .into_element(),
                LineStatus::Failed => view()
                    .on_press(move || retry_state.retry_line(line_id))
                    .child(icons::icon(Icon::Retry, 14.0, theme::danger()))
                    .into_element(),
            })
        } else {
            None
        };

        let avatar = if outgoing {
            widgets::avatar(self_name.clone(), self_avatar, 30.0, true, dark, None)
        } else {
            widgets::avatar(peer_name.clone(), peer_avatar, 30.0, peer_online, dark, None)
        };

        let row = if outgoing {
            let mut row = view()
                .flex_row()
                .items_start()
                .justify_end()
                .gap(px(8.0))
                .w_full();

            if let Some(status_el) = status_el {
                row = row.child(status_el);
            }

            row.child(bubble).child(avatar)
        } else {
            view()
                .flex_row()
                .items_start()
                .gap(px(8.0))
                .w_full()
                .child(avatar)
                .child(bubble)
        };

        column = column.child(row.element_ref(&row_ref));
    }

    // 整列一起可选：跨消息拖选；右键菜单由气泡自己接管，不再弹系统菜单
    let select_state = s.clone();

    column = column
        .selectable(true)
        .on_text_selection_change(move |event: &TextSelectionEvent| {
            select_state.set_selection(event.text.clone());
        });

    column.into_element()
}

/// 引用缩略文字压成一行
fn one_line(text: &str) -> String {
    text.lines().collect::<Vec<_>>().join(" ")
}

/// 粗略估宽：英文按 7px、其它按 12.5px（字号 13）
fn estimate_width(text: &str) -> f32 {
    text.lines()
        .map(|line| {
            line.chars()
                .map(|ch| if ch.is_ascii() { 7.0 } else { 12.5 })
                .sum::<f32>()
        })
        .fold(0.0, f32::max)
}

/// 消息文字里的一段：普通文本或链接
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment<'a> {
    Text(&'a str),
    Link(&'a str),
}

/// 找出下一段 http(s) 链接的字节范围
fn find_url(text: &str) -> Option<(usize, usize)> {
    let start = match (text.find("https://"), text.find("http://")) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };

    let mut end = start;

    for (offset, ch) in text[start..].char_indices() {
        if ch.is_whitespace() || "，。；：！？、）】》\"'<>".contains(ch) {
            break;
        }

        end = start + offset + ch.len_utf8();
    }

    // 去掉句尾的英文标点
    while end > start {
        let ch = text[start..end].chars().next_back()?;

        if ".,;:!?)]}'".contains(ch) {
            end -= ch.len_utf8();
        } else {
            break;
        }
    }

    (end > start + 7).then_some((start, end))
}

fn segments(text: &str) -> Vec<Segment<'_>> {
    let mut parts = Vec::new();
    let mut rest = text;

    while let Some((start, end)) = find_url(rest) {
        if start > 0 {
            parts.push(Segment::Text(&rest[..start]));
        }

        parts.push(Segment::Link(&rest[start..end]));
        rest = &rest[end..];
    }

    if !rest.is_empty() {
        parts.push(Segment::Text(rest));
    }

    parts
}

/// 把消息文字做成一个可折行的富文本块，链接是独立可点的文字段
fn message_text(body: &str, dark: bool) -> Text {
    let color = theme::text_color(dark);
    let size = px(theme::FS_SMALL + 1.0);
    let parts = segments(body);

    if parts.iter().all(|part| matches!(part, Segment::Text(_))) {
        return text(body.to_owned())
            .text_size(size)
            .text_color(move || color);
    }

    let mut block = text("").text_size(size).text_color(move || color);

    for part in parts {
        block = match part {
            Segment::Text(part) => block.child(
                text(part.to_owned())
                    .text_size(size)
                    .text_color(move || color),
            ),
            Segment::Link(url) => {
                let url = url.to_owned();

                block.child(
                    text(url.clone())
                        .text_size(size)
                        .text_color(|| theme::brand())
                        .on_press(move |event: &PressEvent| {
                            if link_modifier(event) {
                                let _ = open_url(url.clone());
                            }
                        }),
                )
            }
        };
    }

    block
}

/// Windows 用 Ctrl、macOS 用 Cmd
fn link_modifier(event: &PressEvent) -> bool {
    if cfg!(target_os = "macos") {
        event.modifiers.cmd
    } else {
        event.modifiers.ctrl
    }
}

pub(crate) fn ellipsize(name: &str) -> String {
    ellipsize_by(name, 66.0)
}

/// 同上，`budget` 是这一行能用的宽度（px，已扣掉省略号）
pub(crate) fn ellipsize_by(name: &str, budget: f32) -> String {
    let mut used = 0.0;
    let mut out = String::new();

    for ch in name.chars() {
        let width = char_width(ch);

        if used + width > budget {
            out.push('…');

            return out;
        }

        used += width;
        out.push(ch);
    }

    out
}

/// 与 `ellipsize_by` 一致的字宽估算，供气泡宽度测试复用
#[cfg(test)]
pub(crate) fn text_width(text: &str) -> f32 {
    text.chars().map(char_width).sum()
}

fn char_width(ch: char) -> f32 {
    if ch.is_ascii() { 6.2 } else { 11.0 }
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

    #[test]
    fn urls_are_split_into_clickable_segments() {
        assert_eq!(
            segments("看 https://example.com/a?b=1，再聊"),
            vec![
                Segment::Text("看 "),
                Segment::Link("https://example.com/a?b=1"),
                Segment::Text("，再聊"),
            ]
        );
    }

    #[test]
    fn trailing_punctuation_stays_out_of_the_link() {
        assert_eq!(
            segments("见 https://example.com/x."),
            vec![
                Segment::Text("见 "),
                Segment::Link("https://example.com/x"),
                Segment::Text("."),
            ]
        );
    }

    #[test]
    fn plain_text_has_no_link_segments() {
        assert_eq!(segments("没有链接"), vec![Segment::Text("没有链接")]);
    }

    #[test]
    fn width_estimate_uses_the_longest_line() {
        assert_eq!(estimate_width("abc\n中"), 21.0);
        assert!(estimate_width(&"字".repeat(40)) > TEXT_MAX);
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
            .child(image(source).w(px(crate::qr::SIZE)).h(px(crate::qr::SIZE)))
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

/* ---------- 我的名片 ---------- */

/// 我的名片：大头像 + 头像选择、在线状态（只读）、昵称（从设置页移入）、IPv4/IPv6。
fn profile(s: Rc<State>, dark: bool) -> impl IntoElement {
    let t = tr(s.lang.get());
    let back = s.clone();
    let name = s.name_text();
    let auto = s.auto_name();
    let ipv4 = s.my_ipv4();
    let ipv6 = s.my_ipv6();
    let name_change = s.clone();
    let name_submit = s.clone();

    // 头像选择：0 号（首字符）排最前，后面是 20 枚内置脸谱
    let mut picker = view().flex_row().flex_wrap().gap(px(8.0)).w_full();

    for id in 0..=crate::avatar::COUNT {
        picker = picker.child(avatar_choice(&s, id, dark));
    }

    view()
        .flex_col()
        .gap(px(8.0))
        .flex_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(3.0))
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
                        .on_press(move || back.page.set(Page::People)),
                )
                .child(
                    text("我的名片")
                        .flex_1()
                        .text_size(px(theme::FS_SMALL + 1.0))
                        .text_color(move || theme::text_color(dark)),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .child(
                    view()
                        .flex_col()
                        .gap(px(theme::GAP))
                        .child(
                            dynamic(move || {
                                let name = s.name.get_untracked();

                                widgets::avatar(
                                    name,
                                    s.avatar.get_untracked(),
                                    64.0,
                                    true,
                                    dark,
                                    None,
                                )
                            }),
                        ),
                )
                .child(widgets::section("在线状态"))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(theme::RADIUS_ITEM))
                        .bg(move || theme::surface(dark))
                        .border(px(1.0))
                        .border_color(move || theme::line(dark))
                        .child(
                            view()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded(px(4.0))
                                .bg(|| theme::success()),
                        )
                        .child(
                            text(t.status_online)
                                .flex_1()
                                .text_size(px(theme::FS_SMALL))
                                .text_color(move || theme::text_color(dark)),
                        ),
                )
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
                .child(widgets::section("头像"))
                .child(picker)
                .child(widgets::section("本机地址"))
                .child(info_row("IPv4", ipv4, dark))
                .child(info_row("IPv6", ipv6, dark)),
        )
}

/// 头像选择里的一格：当前选中的描品牌色边
fn avatar_choice(s: &Rc<State>, id: u8, dark: bool) -> impl IntoElement {
    let active = s.avatar.get_untracked() == id;
    let name = s.name.get_untracked();
    let pick = s.clone();

    view()
        .w(px(44.0))
        .h(px(44.0))
        .items_center()
        .justify_center()
        .rounded(px(22.0))
        .border(px(if active { 2.0 } else { 1.0 }))
        .border_color(if active {
            theme::brand()
        } else {
            theme::line(dark)
        })
        .on_press(move || pick.set_avatar(id))
        .child(widgets::avatar(name, id, 34.0, true, dark, None))
}

/// 名片页的一行信息：左标签右值；值为空显示「—」
fn info_row(label: &'static str, value: String, dark: bool) -> impl IntoElement {
    let shown = if value.is_empty() {
        "—".to_owned()
    } else {
        value
    };

    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .w_full()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(theme::RADIUS_ITEM))
        .bg(move || theme::surface(dark))
        .border(px(1.0))
        .border_color(move || theme::line(dark))
        .child(
            text(label)
                .text_size(px(theme::FS_SMALL))
                .text_color(|| theme::muted()),
        )
        .child(
            text(shown)
                .flex_1()
                .truncate()
                .text_size(px(theme::FS_SMALL))
                .text_color(move || theme::text_color(dark)),
        )
}

/* ---------- 设置 ---------- */

fn setup(s: Rc<State>, t: &'static Tr, dark: bool) -> impl IntoElement {
    // 昵称编辑移到了「我的名片」页；这里只剩外观与接收开关
    let pet = s.pet.get();

    let dark_toggle = s.clone();
    let pet_toggle = s.clone();

    let mut column = view()
        .flex_col()
        .gap(px(theme::GAP))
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
        .child(lang_trigger(s.clone()))
        .child(widgets::section("连接网段"))
        .child(subnets_trigger(s.clone()));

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

/// 连接网段行：显示已勾选数量，点开进入网段多选页
fn subnets_trigger(s: Rc<State>) -> impl IntoElement {
    let dark = s.dark.get();
    let extra = s.selected_subnets().len();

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
        .on_press(move || s.page.set(Page::Subnets))
        .child(
            text(if extra > 0 {
                format!("本机 + {extra} 个网段")
            } else {
                "仅本机网段".to_owned()
            })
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

/// 时效选择：独立一页，列表项不会挤出可视区（行内下拉在面板末尾会溢出）
fn ttl_page(s: Rc<State>, dark: bool) -> impl IntoElement {
    let peer_id = s.active.get_untracked().unwrap_or_default();
    let current = s.ttl_minutes(&peer_id);
    let back = s.clone();

    /// 关闭 + 各档时效（分钟）
    const OPTIONS: [(u64, &str); 7] = [
        (0, "关闭"),
        (30, "30 分钟"),
        (60, "1 小时"),
        (180, "3 小时"),
        (360, "6 小时"),
        (720, "12 小时"),
        (1440, "24 小时"),
    ];

    let mut list = view().flex_col().gap(px(2.0)).w_full();

    for (minutes, label) in OPTIONS {
        let pick = s.clone();
        let peer = peer_id.clone();
        let active = minutes == current;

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
                    pick.set_ttl(&peer, minutes);
                    pick.page.set(Page::Chat);
                })
                .child(
                    text(label)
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
                        .on_press(move || back.page.set(Page::Chat)),
                )
                .child(
                    text("消息时效")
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
        .child(
            text(if current > 0 {
                "开启后，看过这条会话里的消息，到点即自动删除"
            } else {
                "关闭状态：消息一直保存在本机"
            })
            .text_size(px(theme::FS_SMALL - 1.0))
            .text_color(|| theme::muted()),
        )
}

/// 连接网段多选页：本机网段只读必选，其余候选勾选后周期性单播扫描。
/// 独立一页（同 lang_page 的理由：行内控件会挤出面板可视区）。
fn subnets_page(s: Rc<State>, dark: bool) -> impl IntoElement {
    let back = s.clone();
    let probing = s.subnets_probing.get_untracked();
    let own = s.own_subnets();
    let candidates = s.subnet_candidates.get_untracked();
    let selected: std::collections::HashSet<String> = s.selected_subnets().into_iter().collect();

    let mut list = view().flex_col().gap(px(2.0)).w_full();

    // 本机网段：置顶、必选、不可点
    for net in &own {
        list = list.child(
            view()
                .flex_row()
                .items_center()
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(move || theme::brand().alpha(0.16))
                .child(
                    text(net.clone())
                        .flex_1()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(move || theme::brand()),
                )
                .child(
                    text("✓")
                        .text_size(px(theme::FS_SMALL))
                        .text_color(|| theme::brand()),
                ),
        );
    }

    // 候选网段：点按勾选/取消
    for net in &candidates {
        let pick = s.clone();
        let net_owned = net.clone();
        let active = selected.contains(net);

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
                .on_press(move || pick.toggle_subnet(&net_owned))
                .child(
                    text(net.clone())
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
                    text("连接网段")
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
        .child(
            text(if probing {
                "正在探测路由表与常见网段…"
            } else if candidates.is_empty() {
                "没发现其他网段；路由表里有 docker/VPN/跨网段路由会出现在这里"
            } else {
                "勾选后周期性向该网段单播探测，对方无需与本机同网段广播可达"
            })
            .text_size(px(theme::FS_SMALL - 1.0))
            .text_color(|| theme::muted()),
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
                .text_color(move || {
                    if active {
                        theme::white()
                    } else {
                        theme::muted()
                    }
                }),
        )
        .on_press(move || s.set_skin(skin))
}
