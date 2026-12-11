//! 鸿蒙（OpenHarmony / HarmonyOS NEXT 平板与 2in1）入口。
//!
//! nshm 打包链要求 lib crate：`#[native_module]` 暴露组件集，
//! `nsh.json` 的 `"root"` 指向根组件。桌面三端的入口在 main.rs。
//! 注意：nsh 的 describe 步骤会在宿主机上编译这个 lib 来提取元数据，
//! 所以内容不能按 ohos 门控，必须全平台可编译。
//!
//! 平板上没有托盘与桌宠，根组件直接把面板内容铺满屏幕；
//! 文件接收提示不再是右上角独立弹窗，改成面板上方的内嵌卡片。

// lib 只挂根组件，桌面专用的托盘/桌宠/预览代码在 lib 视角下必然「未使用」
#![allow(dead_code)]

mod app;
mod avatar;
mod icons;
mod logo;
mod model;
mod panel;
mod pet;
mod platform;
mod preview;
mod qr;
mod state;
mod theme;
mod widgets;

use std::rc::Rc;
use std::time::Duration;

use nsh_base::theme as base_theme;
use nsh_core::prelude::*;

use crate::state::State;

#[native_module("qingchuan/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// 平板根组件：面板内容居中，有待确认文件时上方内嵌接收提示。
#[component]
pub fn App() -> impl IntoElement {
    let s = state::init_state();
    start_pumps(&s);

    let offer_state = s.clone();
    let bg_state = s.clone();

    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(theme::GAP))
        .bg(move || base_theme().background)
        .text_color(move || base_theme().foreground)
        .p_safe_area()
        .child(when(
            move || !offer_state.pending.get().is_empty(),
            move || panel::offer_content(),
        ))
        .child(panel::content())
}

/// 平板端的后台泵：发现表/收件箱/待确认文件与设置落盘。
/// 托盘闪烁与 16ms 桌宠泵在平板上没有对应物，不启动。
fn start_pumps(s: &Rc<State>) {
    let save = s.clone();
    set_interval(Duration::from_millis(800), move || save.save_if_dirty());

    let peers = s.clone();
    set_interval(Duration::from_millis(500), move || {
        peers.refresh_peers();
        peers.refresh_inbox();
        peers.refresh_offers();
        peers.sync_send_results();
    });
}
