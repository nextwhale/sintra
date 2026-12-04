//! 通用组件：头像、胶囊标签、开关、圆点、分组标题。
//!
//! 只做视觉，不持有状态；颜色一律取自 `theme` 的 token。

use iced::widget::{
    button, container, text, toggler, Container, Stack,
};
use iced::{Alignment, Border, Color, Element, Length, Theme};

use crate::app::Message;
use crate::theme;

/// 圆头像：品牌色 22% 叠加 + 首字符；在线时右下角一颗绿点
pub fn avatar<'a>(name: &'a str, size: f32, online: bool) -> Element<'a, Message> {
    let initial = name.chars().next().map(String::from).unwrap_or_default();

    let face = container(
        text(initial)
            .size(size * 0.42)
            .color(Color::WHITE),
    )
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(move |_| container::Style {
        background: Some(
            Color {
                a: 0.22,
                ..theme::BRAND
            }
            .into(),
        ),
        border: Border {
            color: theme::LINE,
            width: 1.0,
            radius: (size / 2.0).into(),
        },
        ..container::Style::default()
    });

    let mut stack = Stack::new().push(face);

    if online {
        let badge = container(dot(theme::SUCCESS, 11.0))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .align_x(Alignment::End)
            .align_y(Alignment::End)
            .padding(1.0);

        stack = stack.push(badge);
    }

    stack.into()
}

/// 头像 + 名字 + 状态，面板网格里的一格
pub fn avatar_tile<'a>(
    name: &'a str,
    caption: &'a str,
    online: bool,
) -> Element<'a, Message> {
    iced::widget::column![
        avatar(name, 44.0, online),
        text(name).size(theme::FS_SMALL).color(theme::TEXT).width(84),
        text(caption).size(11.0).color(theme::TEXT_MUTED),
    ]
    .width(Length::Fixed(84.0))
    .align_x(Alignment::Center)
    .spacing(6.0)
    .into()
}

/// 胶囊标签，`active` 时品牌实底
pub fn pill<'a>(label: &'a str, active: bool, on_press: Message) -> Element<'a, Message> {
    button(
        container(
            text(label)
                .size(theme::FS_SMALL)
                .color(if active { Color::WHITE } else { theme::TEXT_MUTED }),
        )
        .padding([5.0, 12.0])
        .style(move |theme: &Theme| theme::pill(theme, active)),
    )
    .padding(0)
    .style(|_, _| button::Style {
        background: None,
        text_color: Color::WHITE,
        border: Border::default(),
        ..button::Style::default()
    })
    .on_press(on_press)
    .into()
}

/// 开关
pub fn switch<'a>(on: bool, on_toggle: Message) -> Element<'a, Message> {
    toggler(on)
        .on_toggle(move |_| on_toggle.clone())
        .style(|_theme: &Theme, status: toggler::Status| {
            let is_toggled = match status {
                toggler::Status::Active { is_toggled }
                | toggler::Status::Hovered { is_toggled }
                | toggler::Status::Disabled { is_toggled } => is_toggled,
            };

            toggler::Style {
                background: if is_toggled {
                    theme::BRAND.into()
                } else {
                    theme::SURFACE.into()
                },
                background_border_width: 1.0,
                background_border_color: theme::LINE,
                foreground: Color::WHITE.into(),
                foreground_border_width: 0.0,
                foreground_border_color: Color::TRANSPARENT,
                text_color: None,
                border_radius: None,
                padding_ratio: 0.12,
            }
        })
        .into()
}

/// 纯色小圆点（未读、在线状态用）
pub fn dot<'a>(color: Color, size: f32) -> Element<'a, Message> {
    container(text(""))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: Border {
                color: theme::PANEL_BG,
                width: 1.0,
                radius: (size / 2.0).into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// 分组标题（12px、次文字色）
pub fn section<'a>(title: &'a str) -> Element<'a, Message> {
    Container::new(text(title).size(theme::FS_SMALL).color(theme::TEXT_MUTED))
        .padding([6.0, theme::PAD])
        .into()
}
