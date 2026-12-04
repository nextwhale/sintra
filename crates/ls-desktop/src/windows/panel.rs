//! 托盘/右键弹出的玻璃面板：最近、扫码、设置三页。
//!
//! 面板不自己有状态，全部读 `App`；所有交互都转成 `Message` 回到状态机。

use iced::widget::{
    button, column, container, row, scrollable, text, text_input, Column, Row,
};
use iced::{
    window, Alignment, Border, Element, Length, Point, Rectangle, Size, Theme,
};

use crate::app::{App, Message};
use crate::model::Device;
use crate::theme;
use crate::widgets;
use crate::windows::pet::Skin;
use ls_core::i18n::{tr, Lang};

pub const WIDTH: f32 = 300.0;
pub const HEIGHT: f32 = 380.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    People,
    Qr,
    Setup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Favorites,
    Lan,
}

pub fn settings(at: Point, transparent: bool) -> window::Settings {
    window::Settings {
        size: Size::new(WIDTH, HEIGHT),
        transparent,
        decorations: false,
        resizable: false,
        level: window::Level::AlwaysOnTop,
        position: window::Position::Specific(at),
        #[cfg(target_os = "windows")]
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// 弹窗定位：先按物理像素在**工作区**内摆好，再折算成 iced 要的逻辑像素。
///
/// 规则：默认贴在锚点（托盘图标）**上方**并水平居中；上方放不下就翻到下方；
/// 最后整体夹紧在工作区内 —— 任务栏以上，所以底部不会被屏幕边缘截断。
pub fn place(anchor: Point, work: Rectangle, panel: Size, scale: f32) -> Point {
    const GAP: f32 = 8.0;

    let scale = if scale > 0.0 { scale } else { 1.0 };
    let width = panel.width * scale;
    let height = panel.height * scale;
    let gap = GAP * scale;

    let x = anchor.x - width / 2.0;
    let mut y = anchor.y - height - gap;

    // 锚点贴着屏幕顶部（任务栏在上的布局）时上方放不下，翻到下方
    if y < work.y + gap {
        y = anchor.y + gap;
    }

    let min_x = work.x + gap;
    let max_x = (work.x + work.width - width - gap).max(min_x);
    let min_y = work.y + gap;
    let max_y = (work.y + work.height - height - gap).max(min_y);

    Point::new(x.clamp(min_x, max_x) / scale, y.clamp(min_y, max_y) / scale)
}

pub fn view<'a>(app: &'a App) -> Element<'a, Message> {
    let t = tr(app.lang);

    let pages = row![
        widgets::pill(
            t.page_recent,
            app.page == Page::People,
            Message::PanelPage(Page::People),
        ),
        widgets::pill(
            t.page_qr,
            app.page == Page::Qr,
            Message::PanelPage(Page::Qr),
        ),
        widgets::pill(
            t.page_setup,
            app.page == Page::Setup,
            Message::PanelPage(Page::Setup),
        ),
    ]
    .spacing(6.0);

    let body = match app.page {
        Page::People => people(app),
        Page::Qr => qr(),
        Page::Setup => setup(app),
    };

    let mut content = Column::new().spacing(theme::GAP).push(pages);

    // Ubuntu 没装 AppIndicator 扩展时托盘建不起来，这里给一句替代入口
    if !app.tray_ok && app.booted {
        content = content.push(
            text(t.hint_no_tray)
                .size(theme::FS_SMALL)
                .color(theme::TEXT_MUTED),
        );
    }

    content = content.push(body);

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::PAD)
        // 无窗口 alpha 时用实心底，避免四角发黑
        .style(if app.opaque {
            theme::glass_solid
        } else {
            theme::glass
        })
        .into()
}

/* ---------- 最近 ---------- */

fn people<'a>(app: &'a App) -> Element<'a, Message> {
    let t = tr(app.lang);

    let tabs = row![
        widgets::pill(
            t.tab_favorites,
            app.tab == Tab::Favorites,
            Message::PanelTab(Tab::Favorites)
        ),
        widgets::pill(
            t.tab_others,
            app.tab == Tab::Lan,
            Message::PanelTab(Tab::Lan)
        ),
    ]
    .spacing(6.0);

    let visible: Vec<&Device> = app
        .peers
        .iter()
        .filter(|peer| app.tab == Tab::Lan || app.is_favorite(&peer.id))
        .collect();

    let total = visible.len();
    let peers: Vec<&Device> = visible.into_iter().take(50).collect();

    let empty = match app.tab {
        Tab::Favorites => t.empty_favorites,
        Tab::Lan => t.empty_lan,
    };

    let grid: Element<'a, Message> = if peers.is_empty() {
        container(text(empty).size(theme::FS_SMALL).color(theme::TEXT_MUTED))
            .width(Length::Fill)
            .padding([theme::PAD, 0.0])
            .into()
    } else {
        let mut rows = Column::new().spacing(theme::GAP).width(Length::Fill);

        for chunk in peers.chunks(3) {
            let mut line = Row::new().spacing(theme::GAP);
            for peer in chunk {
                let name = app
                    .display_names
                    .get(&peer.id)
                    .map(String::as_str)
                    .unwrap_or(&peer.name);
                line = line.push(tile(app, peer, name));
            }
            rows = rows.push(line);
        }

        rows.into()
    };

    let mut content = Column::new().spacing(theme::GAP).push(tabs).push(
        scrollable(grid)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|theme: &Theme, _status| scrollable::Style {
                container: theme::card(theme),
                ..scrollable::default(theme, _status)
            }),
    );

    if total > peers.len() {
        content = content.push(
            text(t.peers_more.replace("{}", &(total - peers.len()).to_string()))
                .size(theme::FS_SMALL)
                .color(theme::TEXT_MUTED),
        );
    }

    content.height(Length::Fill).into()
}

fn tile<'a>(app: &'a App, peer: &'a Device, name: &'a str) -> Element<'a, Message> {
    let t = tr(app.lang);
    let online = peer.seen_secs < 30;
    let caption = if online {
        t.status_online.to_string()
    } else {
        t.status_offline.to_string()
    };

    column![
        widgets::avatar(name, 44.0, online),
        text(name)
            .size(theme::FS_SMALL)
            .color(theme::TEXT)
            .width(Length::Fixed(84.0)),
        text(caption).size(11.0).color(theme::TEXT_MUTED),
        star(app.is_favorite(&peer.id), &peer.id),
    ]
    .width(Length::Fixed(84.0))
    .align_x(Alignment::Center)
    .spacing(2.0)
    .into()
}

fn star<'a>(active: bool, peer_id: &str) -> Element<'a, Message> {
    button(
        text(if active { "★" } else { "☆" })
            .size(13.0)
            .color(if active { theme::BRAND } else { theme::TEXT_MUTED }),
    )
    .padding(0)
    .style(|_, _| button::Style {
        background: None,
        border: Border::default(),
        ..button::Style::default()
    })
    .on_press(Message::ToggleFavorite(peer_id.to_string()))
    .into()
}

/* ---------- 扫码 ---------- */

fn qr<'a>() -> Element<'a, Message> {
    let placeholder = container(text(""))
        .width(Length::Fixed(180.0))
        .height(Length::Fixed(180.0))
        .style(theme::card);

    container(
        column![placeholder]
            .spacing(theme::GAP)
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .into()
}

/* ---------- 设置 ---------- */

fn setup<'a>(app: &'a App) -> Element<'a, Message> {
    let t = tr(app.lang);

    let name = text_input(t.setup_name, &app.settings.device_name)
        .on_input(Message::DeviceNameChanged)
        .on_submit(Message::RenameSubmit(app.settings.device_name.clone()))
        .size(theme::FS_BODY)
        .padding(8.0)
        .style(theme::field);

    let name_hint: Element<'a, Message> = if app.settings.device_name.chars().count() >= 24 {
        text(t.rename_too_long)
            .size(theme::FS_SMALL)
            .color(theme::WARNING)
            .into()
    } else {
        text(t.rename_hint)
            .size(theme::FS_SMALL)
            .color(theme::TEXT_MUTED)
            .into()
    };

    let dark = switch_row(t.setup_dark, app.settings.dark, Message::SetDark(!app.settings.dark));

    let pet = switch_row(
        t.setup_pet,
        app.settings.pet_enabled,
        Message::SetPetEnabled(!app.settings.pet_enabled),
    );

    let skins = row![
        skin_choice(t.skin_kangaroo, app.skin == Skin::Kangaroo, Skin::Kangaroo),
        skin_choice(t.skin_whale, app.skin == Skin::Whale, Skin::Whale),
        skin_choice(t.skin_boat, app.skin == Skin::Boat, Skin::Boat),
    ]
    .spacing(6.0);

    let mut content = column![
        widgets::section(t.setup_name),
        name,
        name_hint,
        widgets::section(t.setup_dark),
        dark,
        widgets::section(t.setup_pet),
        pet,
        widgets::section(t.setup_skin),
        skins,
    ]
    .spacing(theme::GAP);

    // 调试期才露出的语言切换：正式包不渲染
    if debug_ui() {
        content = content.push(language_row(app.lang));
    }

    content.height(Length::Fill).into()
}

fn language_row<'a>(lang: Lang) -> Element<'a, Message> {
    let t = tr(lang);

    row![
        widgets::section(t.setup_language_debug),
        button(text(lang.code()).size(theme::FS_SMALL))
            .style(theme::ghost)
            .padding([4.0, 10.0])
            .on_press(Message::CycleLanguage),
    ]
    .align_y(Alignment::Center)
    .spacing(theme::GAP)
    .into()
}

fn debug_ui() -> bool {
    cfg!(debug_assertions) || std::env::args().any(|arg| arg == "--debug")
}

fn skin_choice<'a>(label: &'a str, active: bool, skin: Skin) -> Element<'a, Message> {
    button(
        container(text(label).size(theme::FS_SMALL))
            .width(Length::Fixed(72.0))
            .align_x(Alignment::Center)
            .padding([7.0, 0.0])
            .style(move |theme: &Theme| theme::pill(theme, active)),
    )
    .padding(0)
    .style(|_, _| button::Style {
        background: None,
        border: Border::default(),
        ..button::Style::default()
    })
    .on_press(Message::SetPetSkin(skin))
    .into()
}

fn switch_row<'a>(label: &'a str, on: bool, message: Message) -> Element<'a, Message> {
    row![
        text(label).size(theme::FS_BODY).color(theme::TEXT).width(Length::Fill),
        widgets::switch(on, message),
    ]
    .align_y(Alignment::Center)
    .spacing(theme::GAP)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Rectangle;

    fn panel() -> Size {
        Size::new(WIDTH, HEIGHT)
    }

    /// 2560×1440 屏、底部 40px 任务栏
    fn work() -> Rectangle {
        Rectangle::new(Point::new(0.0, 0.0), Size::new(2560.0, 1400.0))
    }

    #[test]
    fn tray_icon_at_bottom_right_keeps_panel_on_screen() {
        let at = place(Point::new(2500.0, 1415.0), work(), panel(), 1.0);

        assert!(at.y + HEIGHT <= 1400.0 - 8.0, "面板底部被截断：{at:?}");
        assert!(at.x + WIDTH <= 2560.0 - 8.0, "面板右侧越界：{at:?}");
        assert!(at.y >= 8.0 && at.x >= 8.0, "面板左上角越界：{at:?}");
    }

    #[test]
    fn panel_sits_above_a_bottom_tray_icon() {
        let at = place(Point::new(960.0, 1415.0), work(), panel(), 1.0);

        assert!(at.y + HEIGHT <= 1415.0, "面板应贴在图标上方：{at:?}");
    }

    #[test]
    fn panel_flips_below_a_top_taskbar() {
        let top = Rectangle::new(Point::new(0.0, 40.0), Size::new(1920.0, 1040.0));
        let at = place(Point::new(960.0, 20.0), top, panel(), 1.0);

        assert!(at.y >= 40.0, "顶部任务栏时面板要翻到图标下方：{at:?}");
        assert!(at.y + HEIGHT <= 1080.0, "面板底部被截断：{at:?}");
    }

    #[test]
    fn high_dpi_anchor_is_converted_once() {
        // 1.5 倍缩放：1920×1080 逻辑屏 = 2880×1620 物理像素
        let work = Rectangle::new(Point::new(0.0, 0.0), Size::new(2880.0, 1620.0));
        let at = place(Point::new(2400.0, 1605.0), work, panel(), 1.5);

        assert!(at.y * 1.5 + HEIGHT * 1.5 <= 1620.0 - 12.0, "高 DPI 下底部越界：{at:?}");
        assert!(at.y >= 8.0, "高 DPI 下顶部越界：{at:?}");
        // 换算回物理像素后，面板正好水平居中于锚点
        assert!(
            (at.x * 1.5 + WIDTH * 1.5 / 2.0 - 2400.0).abs() <= 1.0,
            "水平没有居中：{at:?}"
        );
    }
}
