#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fonts;
mod logo;
mod model;
mod platform;
mod theme;
mod tray;
mod widgets;
mod windows;

use iced::Font;

fn main() -> iced::Result {
    let lang = app::startup_lang();

    let daemon = iced::daemon(app::App::new, app::App::update, app::App::view)
        .title(app::App::title)
        .theme(app::App::theme)
        .subscription(app::App::subscription)
        // 透明背景：宠物窗、面板窗的圆角与玻璃感都靠它，缺了就是白底方块
        .style(|_, _| iced::theme::Style {
            background_color: iced::Color::TRANSPARENT,
            text_color: iced::Color::from_rgb(0.95, 0.96, 0.98),
        })
        .antialiasing(true)
        .default_font(Font::with_name(fonts::family_for(lang)));

    // Iced 不内置这些语言的字体，按界面语言注入系统字体，避免出现方块字
    match fonts::load_for(lang) {
        Some(bytes) => daemon.font(bytes).run(),
        None => daemon.run(),
    }
}
