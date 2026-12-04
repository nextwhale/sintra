//! 组件图鉴窗：`--preview` 启动时打开，只用来目检玻璃 token 与通用组件。
//!
//! 不接网络、不接状态；正式包里不会出现。

use iced::widget::{button, column, container, row, text};
use iced::{window, Element, Length, Size};

use crate::app::Message;
use crate::theme;
use crate::widgets;

pub fn settings() -> window::Settings {
    window::Settings {
        size: Size::new(420.0, 680.0),
        decorations: true,
        resizable: false,
        position: window::Position::Centered,
        ..Default::default()
    }
}

pub fn view() -> Element<'static, Message> {
    let buttons = row![
        button(text("主要按钮").size(theme::FS_BODY))
            .style(theme::primary)
            .padding([8.0, 16.0])
            .on_press(Message::Noop),
        button(text("次要按钮").size(theme::FS_BODY))
            .style(theme::ghost)
            .padding([8.0, 16.0])
            .on_press(Message::Noop),
        button(text("危险").size(theme::FS_BODY))
            .style(theme::danger)
            .padding([8.0, 16.0])
            .on_press(Message::Noop),
    ]
    .spacing(theme::GAP);

    let avatars = row![
        widgets::avatar("晓伟的 MacBook", 64.0, true),
        widgets::avatar("办公室 Windows", 64.0, false),
        widgets::avatar("Pixel 8", 44.0, true),
        widgets::avatar("小周的 iPhone", 44.0, false),
    ]
    .spacing(theme::GAP)
    .align_y(iced::Alignment::Center);

    let tiles = row![
        widgets::avatar_tile("晓伟", "刚刚在线", true),
        widgets::avatar_tile("小周", "3 分钟前", false),
        widgets::avatar_tile("阿岚", "离线", false),
    ]
    .spacing(theme::GAP);

    let switches = row![
        widgets::switch(true, Message::PreviewToggle(true)),
        widgets::switch(false, Message::PreviewToggle(false)),
    ]
    .spacing(theme::GAP);

    let pills = row![
        widgets::pill("最近", true, Message::Noop),
        widgets::pill("扫码", false, Message::Noop),
        widgets::pill("设置", false, Message::Noop),
    ]
    .spacing(8.0);

    let body = column![
        widgets::section("按钮"),
        buttons,
        widgets::section("头像"),
        avatars,
        widgets::section("网格头像"),
        tiles,
        widgets::section("开关"),
        switches,
        widgets::section("标签"),
        pills,
    ]
    .spacing(theme::GAP);

    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::PAD + 8.0)
        .style(theme::glass)
        .into()
}
