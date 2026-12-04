//! 系统托盘。
//!
//! 关键约束（来自 tray-icon 文档）：
//! * Windows / AppIndicator 后端要求「创建图标的线程上已有事件循环」；
//! * macOS 要求在主线程创建。
//!
//! 因此托盘**不在 Iced 启动前创建**，而是在 Iced 事件循环跑起来之后，
//! 由 `App::update`（主线程）首次收到 `Message::Boot` 时延迟初始化。
//! 事件通过 tray-icon 自带的 channel 轮询取回，再转成 Iced 的 Message。

use std::cell::RefCell;

use ls_core::i18n::{tr, Lang};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use crate::logo;

/// 托盘上可以触发的动作
#[derive(Debug, Clone, Copy)]
pub enum TrayAction {
    /// 左键单击；坐标是**物理像素**
    OpenPanel { x: f64, y: f64 },
    ShowQr,
    SetAccepting(bool),
    TogglePet(bool),
    Quit,
}

struct Tray {
    icon: TrayIcon,
    qr: MenuId,
    pet: MenuId,
    pause: MenuId,
    quit: MenuId,
    qr_item: MenuItem,
    pet_item: CheckMenuItem,
    pause_item: CheckMenuItem,
    autostart_item: CheckMenuItem,
    quit_item: MenuItem,
    alert: bool,
}

// tray-icon / muda 的句柄内部是 `Rc<RefCell<…>>`，不是 `Send`，
// 不能放进跨线程的 `Mutex`；而托盘的创建与访问都在 Iced 主线程，
// 所以用 `thread_local` 存储即可。
thread_local! {
    static TRAY: RefCell<Option<Tray>> = RefCell::new(None);
}

pub fn init(lang: Lang, accepting: bool, pet_enabled: bool) -> Result<(), String> {
    TRAY.with(|cell| -> Result<(), String> {
        if cell.borrow().is_some() {
            return Ok(());
        }

        let t = tr(lang);

        let qr = MenuItem::new(t.tray_qr, true, None);
        // 阶段 9 接真子菜单
        let subnets = MenuItem::new(t.tray_subnets, false, None);
        let pet = CheckMenuItem::new(t.tray_pet, true, pet_enabled, None);
        let pause = CheckMenuItem::new(t.tray_pause, true, !accepting, None);
        // 阶段 9 接注册表自启
        let autostart = CheckMenuItem::new(t.tray_autostart, false, false, None);
        let quit = MenuItem::new(t.tray_quit, true, None);

        let menu = Menu::new();
        let result = (|| -> Result<(), String> {
            let separator = PredefinedMenuItem::separator();
            let items: [&dyn tray_icon::menu::IsMenuItem; 8] = [
                &qr,
                &subnets,
                &separator,
                &pet,
                &pause,
                &autostart,
                &PredefinedMenuItem::separator(),
                &quit,
            ];

            for item in items {
                menu.append(item)
                    .map_err(|error| format!("托盘菜单创建失败：{error}"))?;
            }

            Ok(())
        })();

        if let Err(error) = result {
            return Err(error);
        }

        let icon = build_icon(false)?;

        let tray_icon = TrayIconBuilder::new()
            .with_tooltip("轻传 · 内网互传")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            // 左键留给面板，右键才弹原生菜单
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| format!("托盘图标创建失败：{error}"))?;

        *cell.borrow_mut() = Some(Tray {
            icon: tray_icon,
            qr: qr.id().clone(),
            pet: pet.id().clone(),
            pause: pause.id().clone(),
            quit: quit.id().clone(),
            qr_item: qr,
            pet_item: pet,
            pause_item: pause,
            autostart_item: autostart,
            quit_item: quit,
            alert: false,
        });

        Ok(())
    })
}

/// 轮询托盘事件（每 200ms 由订阅触发一次）
pub fn poll() -> Vec<TrayAction> {
    let mut actions = Vec::new();

    while let Ok(event) = TrayIconEvent::receiver().try_recv() {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            position,
            ..
        } = event
        {
            actions.push(TrayAction::OpenPanel {
                x: position.x,
                y: position.y,
            });
        }
    }

    TRAY.with(|cell| {
        let guard = cell.borrow();
        let Some(tray) = guard.as_ref() else {
            return;
        };

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == tray.qr {
                actions.push(TrayAction::ShowQr);
            } else if event.id == tray.pet {
                actions.push(TrayAction::TogglePet(tray.pet_item.is_checked()));
            } else if event.id == tray.pause {
                actions.push(TrayAction::SetAccepting(!tray.pause_item.is_checked()));
            } else if event.id == tray.quit {
                actions.push(TrayAction::Quit);
            }
        }
    });

    actions
}

/// 切换语言后重设菜单文案
pub fn set_lang(lang: Lang) {
    TRAY.with(|cell| {
        let guard = cell.borrow();
        let Some(tray) = guard.as_ref() else {
            return;
        };

        let t = tr(lang);
        tray.qr_item.set_text(t.tray_qr);
        tray.pet_item.set_text(t.tray_pet);
        tray.pause_item.set_text(t.tray_pause);
        tray.autostart_item.set_text(t.tray_autostart);
        tray.quit_item.set_text(t.tray_quit);
    });
}

pub fn set_accepting(accepting: bool) {    TRAY.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref() {
            tray.pause_item.set_checked(!accepting);
        }
    });
}

pub fn set_pet_enabled(enabled: bool) {
    TRAY.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref() {
            tray.pet_item.set_checked(enabled);
        }
    });
}

/// 有未读时在普通图标与带红点图标之间轮换
pub fn set_alert(alert: bool) {
    TRAY.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(tray) = guard.as_mut() else {
            return;
        };

        if tray.alert == alert {
            return;
        }
        tray.alert = alert;

        if let Ok(icon) = build_icon(alert) {
            let _ = tray.icon.set_icon(Some(icon));
        }
    });
}

fn build_icon(alert: bool) -> Result<Icon, String> {
    const SIZE: u32 = 32;

    let pixels = logo::raster(
        SIZE,
        iced::Color::from_rgb(0.95, 0.96, 0.98),
        alert,
    );

    Icon::from_rgba(pixels, SIZE, SIZE).map_err(|error| format!("托盘图标数据无效：{error}"))
}
