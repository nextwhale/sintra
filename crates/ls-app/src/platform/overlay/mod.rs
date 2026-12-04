//! Windows 桌宠的分层窗口（逐像素 alpha）。
//!
//! iced/wgpu 在 Windows 上拿不到透明 surface，所以桌宠不走 iced 窗口：
//! 独立线程建 WS_EX_LAYERED 窗口，用 tiny-skia 软件画出 premultiplied 位图，
//! 交给 `UpdateLayeredWindow` 让 DWM 按 alpha 合成 —— 四角真的是桌面壁纸。

mod paint;
mod pet;
mod text;
mod win;

pub use paint::{Bubble, Peer, Ring, Scene};

/// 主线程消费的鼠标事件；坐标都是**屏幕物理像素**
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// 点了一下宠物本体（展开 / 收起环形）
    Click,
    /// 点到未读气泡：打开消息面板
    BubbleClick,
    RightClick { x: f32, y: f32 },
    /// 拖动结束后的窗口左上角
    Moved { x: f32, y: f32 },
    /// 点中环形里第 n 个头像
    PeerClicked(usize),
    /// 环形展开时点到了别处（桌面 / 别的窗口），应收起
    Dismiss,
}

pub fn start(scene: Scene, position: Option<(f32, f32)>) {
    win::start(scene, position);
}

pub fn update(scene: Scene) {
    win::update(scene);
}

pub fn poll() -> Vec<Event> {
    win::poll()
}

pub fn set_visible(visible: bool) {
    win::set_visible(visible);
}
