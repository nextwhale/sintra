//! 平台差异收口：Dock 图标、合成器检测、托盘可用性。

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Windows 桌宠分层窗口（逐像素透明的唯一可行路线）
#[cfg(target_os = "windows")]
pub mod overlay;

#[cfg(target_os = "macos")]
pub use macos::hide_dock_icon;
#[cfg(target_os = "windows")]
pub use windows::{clicked_outside, round_corners, screen_size, ui_scale, work_area};

/// 其余平台窗口本来就是圆的或能透传 alpha，不需要裁剪
#[cfg(not(target_os = "windows"))]
pub fn round_corners(
    _id: iced::window::Id,
    _size: iced::Size,
    _scale: f32,
    _radius: f32,
) -> iced::Task<()> {
    iced::Task::none()
}

/// 非 Windows 平台由 iced 的 `Rescaled` 事件提供缩放
#[cfg(not(target_os = "windows"))]
pub fn ui_scale() -> f32 {
    1.0
}

/// 非 Windows 平台的默认屏幕尺寸，拿到 `monitor_size` 后会被覆盖
#[cfg(not(target_os = "windows"))]
pub fn screen_size(_scale: f32) -> iced::Size {
    iced::Size::new(1920.0, 1080.0)
}

/// 非 Windows 平台用失焦事件关面板，不需要工作区
#[cfg(not(target_os = "windows"))]
pub fn work_area(_anchor: iced::Point) -> Option<iced::Rectangle> {
    None
}

#[cfg(not(target_os = "windows"))]
pub fn clicked_outside(_rect: iced::Rectangle) -> bool {
    false
}

/// 非 macOS 平台没有 Dock 图标概念
#[cfg(not(target_os = "macos"))]
pub fn hide_dock_icon() {}

#[cfg(target_os = "linux")]
pub use linux::has_compositor;

/// macOS 的窗口 surface 天然带 alpha
#[cfg(target_os = "macos")]
pub fn has_compositor() -> bool {
    true
}

/// 窗口能否把逐像素 alpha 交给系统合成。
///
/// Windows 上 DXGI 的 HWND 交换链只支持 `Opaque`（wgpu 的 DX12 后端直接如此声明），
/// 即使 surface 报 PreMultiplied，DWM 也会把窗口当不透明处理。
/// 因此 Windows 按「不能透传 alpha」处理，改用实心底色 + 圆角裁剪。
#[cfg(target_os = "windows")]
pub fn supports_window_alpha() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn supports_window_alpha() -> bool {
    has_compositor()
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "windows")]
    fn windows_falls_back_to_opaque_windows() {
        assert!(
            !super::supports_window_alpha(),
            "Windows 交换链不透传 alpha，必须走实心窗回落"
        );
    }
}

