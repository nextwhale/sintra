//! 根组件：托盘、面板窗口与桌宠泵。
//!
//! NSH 的窗口模型 v2 里主机（host）永不显示：界面来自应用自己声明的窗口。
//! 面板用命令式的 `open_window` 打开并持有句柄，之后托盘点击只做
//! 「定位 + 显示/隐藏」，避免反复重建窗口。

use std::rc::Rc;
use std::time::Duration;

use nsh_core::desktop::{
    Display, WindowAttributes, WindowFrame, WindowKind, WindowLevel, WindowPosition,
};
use nsh_core::element::ImageSrc;
use nsh_core::element::desktop::{
    MenuItem, TrayClickEvent, displays, open_window, set_tray, tray, window,
};
use nsh_core::geometry::{Bounds, Points, point};
use nsh_core::prelude::*;

use crate::model::Device;
use crate::pet::Mood;
use crate::platform::overlay::{self, Bubble, Event, Peer, Ring, Scene};
use crate::state::{self, State};

#[component]
pub fn Root() -> impl IntoElement {
    let s = state::init_state();

    // 托盘：语言、暂停、宠物开关变化时重建（勾选状态才不会过期）
    let tray_state = s.clone();
    effect(move || {
        // 托盘常驻：窗口全隐藏也不许自己退出
        nsh_core::element::desktop::set_quit_mode(nsh_core::desktop::QuitMode::Explicit);

        let lang = tray_state.lang.get();
        let t = ls_core::i18n::tr(lang);
        let pet_on = tray_state.pet.get();
        let accepting = tray_state.accepting.get();
        // 有未读或待确认文件时，托盘图标明暗交替
        let unread = tray_state.unread.get();
        let alert = unread > 0 || !tray_state.pending.get().is_empty();
        let dim = alert && tray_state.flash.get();
        let icon_color = if dim {
            [0.34, 0.39, 0.48]
        } else {
            [0.95, 0.96, 0.98]
        };

        let click_state = tray_state.clone();
        let scan_state = tray_state.clone();
        let pause_state = tray_state.clone();
        let pet_state = tray_state.clone();

        set_tray(
            tray()
                .icon(ImageSrc::rgba(
                    32,
                    32,
                    crate::logo::raster(32, icon_color, unread > 0),
                ))
                .tooltip("轻传 · 内网互传")
                .menu([
                    MenuItem::new(t.tray_qr).on_select(move || {
                        scan_state.page.set(crate::state::Page::Qr);
                        toggle_panel(&scan_state, None);
                    }),
                    MenuItem::new(t.tray_pause)
                        .checked(!accepting)
                        .on_select(move || {
                            let next = !pause_state.accepting.get_untracked();
                            pause_state.set_accepting(next);
                        }),
                    MenuItem::new(t.tray_pet)
                        .checked(pet_on)
                        .on_select(move || {
                            let next = !pet_state.pet.get_untracked();
                            pet_state.set_pet(next);
                        }),
                    MenuItem::separator(),
                    MenuItem::new(t.tray_quit).on_select(|| {
                        crate::state::state().save_if_dirty();
                        nsh_core::element::desktop::quit();
                    }),
                ])
                .on_click(move |event: &TrayClickEvent| {
                    // 记住托盘图标位置：其它入口（桌宠、气泡）靠它把面板贴回托盘
                    if let Some(b) = event.bounds {
                        click_state.tray_anchor.set(Some((
                            b.origin.x.0,
                            b.origin.y.0,
                            b.size.width.0,
                            b.size.height.0,
                        )));
                    }

                    toggle_panel(&click_state, event.bounds)
                }),
        );
    });

    // 桌宠泵（16ms）与设置落盘（800ms）
    let pump_state = s.clone();
    effect(move || {
        overlay::start(scene_of(&pump_state), pet_position(&pump_state));

        let tick = pump_state.clone();
        set_interval(Duration::from_millis(16), move || pump(&tick));

        let save = pump_state.clone();
        set_interval(Duration::from_millis(800), move || save.save_if_dirty());

        // 发现表：500ms 同步一次到界面
        let peers = pump_state.clone();
        set_interval(Duration::from_millis(500), move || {
            peers.refresh_peers();
            peers.refresh_inbox();
            peers.refresh_offers();
            peers.sync_send_results();
            peers.burn_tick();
            peers.poll_subnets();
            sync_offer_window(&peers);
        });

        // 有未读/待确认文件时，托盘图标每 600ms 明暗翻一次
        let blink = pump_state.clone();
        set_interval(Duration::from_millis(600), move || {
            let active =
                blink.unread.get_untracked() > 0 || !blink.pending.get_untracked().is_empty();

            if active {
                let next = !blink.flash.get_untracked();
                blink.flash.set(next);
            } else if blink.flash.get_untracked() {
                blink.flash.set(false);
            }
        });

        if std::env::args().any(|arg| arg == "--preview") {
            open_preview();
        }

        // 实测用：不点托盘也能把面板叫出来
        if std::env::args().any(|arg| arg == "--open-panel") {
            let open = pump_state.clone();
            set_timeout(Duration::from_millis(600), move || {
                toggle_panel(&open, None);
            });
        }
    });

    // 主机永不显示
    view().w(px(0.0)).h(px(0.0))
}

/* ---------- 面板 ---------- */

fn toggle_panel(s: &Rc<State>, anchor: Option<Bounds<Points>>) {
    // 已经开着：再点托盘就关掉
    if let Some(panel) = s.panel.borrow().clone() {
        let visible = panel.state().map(|state| state.visible);

        log::info!("托盘：面板已存在，visible={visible:?}");

        if visible == Some(true) {
            panel.hide();
            return;
        }

        if visible == Some(false) {
            let (x, y) = place(s, anchor);
            s.panel_at.set(Some((x, y)));
            s.shown_at.set(Some(std::time::Instant::now()));
            panel.set_bounds(frame(x, y));
            panel.show();
            panel.focus();
            s.mark_inbox_seen();
            return;
        }

        s.panel.replace(None);
    }

    let (x, y) = place(s, anchor);

    match open_window(panel_window(x, y)) {
        Some(panel) => {
            s.panel_at.set(Some((x, y)));

            // 点桌面/别的窗口就收起
            let blur_state = s.clone();
            panel.on_focus_change(move |focused| {
                if focused {
                    return;
                }

                // 刚弹出来时系统会把焦点丢回原来的窗口，这种失焦不算数
                if blur_state
                    .shown_at
                    .get()
                    .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(400))
                {
                    return;
                }

                log::info!("面板失焦，收起");
                // 收起前把输入框里没回车的昵称落下来
                blur_state.commit_name();

                if let Some(window) = blur_state.panel.borrow().as_ref() {
                    window.hide();
                }
            });

            s.panel.replace(Some(panel.clone()));
            s.shown_at.set(Some(std::time::Instant::now()));
            panel.focus();
            s.mark_inbox_seen();
            log::info!("面板已打开");
        }
        None => log::warn!("open_window 没有创建面板窗口"),
    }
}

fn panel_window(x: f32, y: f32) -> nsh_core::element::desktop::Window {
    let mut attrs = WindowAttributes::default();
    attrs.transparent = Some(true);
    attrs.shadow = Some(false);
    // 失焦关闭交给上面的 on_focus_change，这里只隐藏不销毁
    attrs.close_on_blur = Some(false);
    attrs.level = Some(WindowLevel::Floating);
    attrs.resizable = Some(false);
    attrs.taskbar = Some(false);

    window()
        .id("panel")
        .kind(WindowKind::Popup)
        .default_size(size(px(crate::panel::WIDTH), px(crate::panel::HEIGHT)))
        .default_position(WindowPosition::At(point(Points(x), Points(y))))
        .attributes(attrs)
        .content(crate::panel::content)
}

fn frame(x: f32, y: f32) -> WindowFrame {
    WindowFrame {
        x: Some(Points(x)),
        y: Some(Points(y)),
        width: Some(Points(crate::panel::WIDTH)),
        height: Some(Points(crate::panel::HEIGHT)),
        animated: None,
    }
}

/// 面板定位：像托盘 flyout 一样钉在托盘图标处——横向贴屏幕右缘，
/// 纵向上方托盘（Windows 任务栏在底）放上面、下方托盘（macOS 菜单栏在顶）放下面。
fn place(s: &Rc<State>, anchor: Option<Bounds<Points>>) -> (f32, f32) {
    const GAP: f32 = 8.0;

    let width = crate::panel::WIDTH;
    let height = crate::panel::HEIGHT;
    let screens = displays();

    // 本次点击的锚点优先；没有就用上次缓存的托盘位置；
    // 从没点过托盘则按任务栏/菜单栏边缘合成
    let anchor = anchor
        .or_else(|| {
            s.tray_anchor.get().map(|(x, y, w, h)| Bounds {
                origin: point(Points(x), Points(y)),
                size: size(Points(w), Points(h)),
            })
        })
        .or_else(|| synthetic_tray_anchor(&screens));

    // 托盘图标在任务栏/菜单栏里，可能落在工作区外，用整屏范围找显示器
    let display = anchor
        .as_ref()
        .and_then(|bounds| {
            let cx = bounds.origin.x.0 + bounds.size.width.0 / 2.0;
            let cy = bounds.origin.y.0 + bounds.size.height.0 / 2.0;

            screens.iter().find(|display| {
                let area = display.bounds;
                cx >= area.origin.x.0
                    && cx <= area.origin.x.0 + area.size.width.0
                    && cy >= area.origin.y.0
                    && cy <= area.origin.y.0 + area.size.height.0
            })
        })
        .or_else(|| screens.first());

    let work = display.map(|display| display.visible_bounds);

    let (work_x, work_y, work_w, work_h) = match work {
        Some(area) => (
            area.origin.x.0,
            area.origin.y.0,
            area.size.width.0,
            area.size.height.0,
        ),
        None => (0.0, 0.0, 1920.0, 1080.0),
    };

    let x = (work_x + work_w - width - GAP).max(work_x + GAP);

    let (anchor_top, anchor_bottom) = anchor
        .map(|bounds| (bounds.origin.y.0, bounds.origin.y.0 + bounds.size.height.0))
        .unwrap_or((work_y + work_h, work_y + work_h));

    let mut y = anchor_top - height - GAP;
    // 托盘在屏幕顶缘（macOS 菜单栏）时上方放不下，翻到托盘下方
    if y < work_y + GAP {
        y = anchor_bottom + GAP;
    }

    let min_y = work_y + GAP;
    let max_y = (work_y + work_h - height - GAP).max(min_y);

    (x, y.clamp(min_y, max_y))
}

/// 没拿到托盘图标坐标时合成锚点：Windows 任务栏在工作区之下、
/// macOS 菜单栏在工作区之上，都取屏幕右缘一条窄带。
fn synthetic_tray_anchor(screens: &[Display]) -> Option<Bounds<Points>> {
    let display = screens.first()?;
    let full = display.bounds;
    let work = display.visible_bounds;
    let right = full.origin.x.0 + full.size.width.0;

    let strip = if cfg!(target_os = "macos") {
        let menu_h = (work.origin.y.0 - full.origin.y.0).max(24.0);
        Bounds {
            origin: point(Points(right - 48.0), Points(full.origin.y.0)),
            size: size(Points(48.0), Points(menu_h)),
        }
    } else {
        let work_bottom = work.origin.y.0 + work.size.height.0;
        let bar_h = (full.origin.y.0 + full.size.height.0 - work_bottom).max(40.0);
        Bounds {
            origin: point(Points(right - 48.0), Points(work_bottom)),
            size: size(Points(48.0), Points(bar_h)),
        }
    };

    Some(strip)
}

/* ---------- 文件接收提示 ---------- */

/// 收到文件提议时右上角弹出的确认窗；没东西待确认就隐藏
fn sync_offer_window(s: &Rc<State>) {
    let has_pending = !s.pending.get_untracked().is_empty();

    if !has_pending {
        if let Some(window) = s.offer_window.borrow().as_ref() {
            if window.state().map(|state| state.visible) == Some(true) {
                window.hide();
            }
        }

        return;
    }

    if let Some(window) = s.offer_window.borrow().clone() {
        if window.state().is_some() {
            if window.state().map(|state| state.visible) != Some(true) {
                window.show();
            }

            return;
        }

        s.offer_window.replace(None);
    }

    let (x, y) = offer_place();

    if let Some(window) = open_window(offer_window(x, y)) {
        s.offer_window.replace(Some(window));
        log::info!("文件接收提示已弹出");
    }
}

/// 右上角：贴工作区右边，纵向上边留一点边距
fn offer_place() -> (f32, f32) {
    const GAP: f32 = 8.0;

    let area = displays().first().map(|display| display.visible_bounds);

    let (work_x, work_y, work_w) = match area {
        Some(area) => (area.origin.x.0, area.origin.y.0, area.size.width.0),
        None => (0.0, 0.0, 1920.0),
    };

    (
        (work_x + work_w - crate::panel::OFFER_WIDTH - GAP).max(work_x + GAP),
        work_y + GAP,
    )
}

fn offer_window(x: f32, y: f32) -> nsh_core::element::desktop::Window {
    let mut attrs = WindowAttributes::default();
    attrs.transparent = Some(true);
    attrs.shadow = Some(false);
    attrs.close_on_blur = Some(false);
    attrs.level = Some(WindowLevel::Floating);
    attrs.resizable = Some(false);
    attrs.taskbar = Some(false);

    window()
        .id("offer")
        .kind(WindowKind::Popup)
        .default_size(size(
            px(crate::panel::OFFER_WIDTH),
            px(crate::panel::OFFER_HEIGHT),
        ))
        .default_position(WindowPosition::At(point(Points(x), Points(y))))
        .attributes(attrs)
        .content(crate::panel::offer_content)
}

/* ---------- 桌宠 ---------- */

fn pump(s: &Rc<State>) {
    let enabled = s.pet.get_untracked();

    overlay::set_visible(enabled);

    // 面板开着、前台已经换成别的程序就收起。
    // 不依赖焦点事件：NOACTIVATE 的窗口有时压根拿不到焦点，就永远收不起来。
    if enabled && crate::platform::foreground_is_other_process() {
        let pending = s.shown_at.get().is_some_and(|at| {
            at.elapsed() > std::time::Duration::from_millis(400) && s.panel.borrow().is_some()
        });

        if pending {
            log::info!("前台换了别的程序，收起面板");
            s.commit_name();
            s.shown_at.set(None);

            if let Some(panel) = s.panel.borrow().as_ref() {
                panel.hide();
            }
        }
    }

    if !enabled {
        // 关掉宠物期间攒下的事件（比如右键）不该在重新打开时补放
        let _ = overlay::poll();
        return;
    }

    overlay::update(scene_of(s));

    for event in overlay::poll() {
        match event {
            Event::Click => {
                // 单击宠物：展开 / 收起「最近在线联系人」环形。
                // 环形内容见 peers_for_ring（在线设备 + 最近聊过的联系人，最多 8 个）。
                // 即使此刻一个设备都没发现，也照常展开——拖文件进来时可直接选最近联系人；
                // 若既没设备也没最近联系人，环形为空，再退回打开面板的联系人页。
                let next = !s.ring.get_untracked();
                if next && s.ring_devices().is_empty() {
                    log::info!("点宠物：没有在线设备也没有最近联系人，打开面板");
                    s.tab.set(crate::state::Tab::Contacts);
                    s.page.set(crate::state::Page::People);
                    toggle_panel(s, None);
                } else {
                    s.ring.set(next);
                }
            }
            Event::BubbleClick => {
                // 点气泡 = 看消息：面板已经开着就只清未读，否则打开面板
                let visible = s
                    .panel
                    .borrow()
                    .as_ref()
                    .and_then(|panel| panel.state().map(|state| state.visible))
                    .unwrap_or(false);

                if !visible {
                    toggle_panel(s, None);
                }

                s.mark_inbox_seen();
            }
            Event::RightClick { .. } => {
                // 面板钉在托盘处：右键也只把面板开到托盘位置
                toggle_panel(s, None);
            }
            Event::Moved { x, y } => {
                s.settings.borrow_mut().pet_position = Some((x, y));
                s.dirty.set(true);
            }
            Event::PeerClicked(index) => {
                // 环形里点头像：拖放暂存时取拖放列表，否则取「在线+最近联系」列表；
                // 打开该联系人的聊天并展开面板。
                let devices = if s.is_dragging() {
                    s.drag_ring()
                } else {
                    s.ring_devices()
                };
                if let Some(device) = devices.get(index) {
                    log::info!("环形点头像：打开 {} 的聊天", device.name);
                    s.ring.set(false);
                    s.open_chat(&device.id);
                    toggle_panel(s, None);
                }
            }
            Event::Dismiss => {
                if !s.is_dragging() {
                    s.ring.set(false);
                }
            }
            Event::DragFiles(paths) => s.begin_file_drag(paths),
            Event::DragLeave => s.end_file_drag(),
            Event::FileDropped(index) => {
                // macOS 的 AppKit 回调里已把路径暂存；Windows 走 DragFiles 暂存
                #[cfg(target_os = "macos")]
                let paths = crate::platform::overlay::take_drag_paths();
                #[cfg(not(target_os = "macos"))]
                let paths = None;
                s.file_dropped_with(index, paths);
            }
        }
    }
}

fn scene_of(s: &Rc<State>) -> Scene {
    let unread = s.unread.get_untracked();

    Scene {
        skin: s.skin.get_untracked(),
        mood: if unread > 0 { Mood::Unread } else { Mood::Idle },
        phase: 0.0,
        badge: unread > 0,
        ring: if s.is_dragging() {
            Some(Ring {
                peers: discs(&s.drag_ring()),
                hover: None,
            })
        } else if s.ring.get_untracked() {
            Some(Ring {
                peers: peers_for_ring(s),
                hover: None,
            })
        } else {
            None
        },
        bubble: if unread > 0 { bubble_for(s) } else { None },
    }
}

/// 最新一条未读消息的摘要：发送人 + 一行内容
fn bubble_for(s: &Rc<State>) -> Option<Bubble> {
    let items = s.received.get_untracked();
    let item = items.first()?;

    let body = match item.kind {
        ls_core::transfer::Kind::Text => item.text.clone(),
        ls_core::transfer::Kind::File => format!("[文件] {}", item.text),
    };

    Some(Bubble {
        title: item.from.clone(),
        body,
    })
}

fn peers_for_ring(s: &Rc<State>) -> Vec<Peer> {
    // 单击展开的环形 = 在线设备 + 最近聊过的联系人，与拖文件时的环形一致
    discs(&s.ring_devices())
}

/// 设备列表 → 环形头像（首字符 + 在线点），最多 8 个
fn discs(devices: &[Device]) -> Vec<Peer> {
    devices
        .iter()
        .take(8)
        .map(|peer| Peer {
            initial: peer
                .name
                .chars()
                .next()
                .map(String::from)
                .unwrap_or_default(),
            online: peer.online,
        })
        .collect()
}

fn pet_position(s: &Rc<State>) -> Option<(f32, f32)> {
    s.settings.borrow().pet_position
}

/* ---------- 图鉴 ---------- */

fn open_preview() {
    let mut attrs = WindowAttributes::default();
    attrs.transparent = Some(true);
    attrs.shadow = Some(false);
    attrs.level = Some(WindowLevel::Floating);
    attrs.resizable = Some(false);

    open_window(
        window()
            .id("preview")
            .kind(WindowKind::Dialog)
            .default_size(size(px(crate::preview::WIDTH), px(crate::preview::HEIGHT)))
            .attributes(attrs)
            .content(crate::preview::content),
    );
}
