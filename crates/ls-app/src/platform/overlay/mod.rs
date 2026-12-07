//! 桌宠窗口的跨平台门面：同一套场景与事件，平台各自负责透明呈现。
//!
//! Windows 用 WS_EX_LAYERED + `UpdateLayeredWindow`；macOS 用非不透明的
//! AppKit 窗口把 tiny-skia 的预乘位图画进 CGImage。两者都要求逐像素 alpha
//! 与「透明处点击穿透」，NSH 自己的窗口模型给不了。

mod paint;
mod pet;
mod text;

#[cfg(target_os = "windows")]
mod win;
#[cfg(target_os = "windows")]
use win as backend;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as backend;
#[cfg(target_os = "macos")]
pub use mac::take_drag_paths;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod backend {
    use super::{Event, Scene};

    pub fn start(_: Scene, _: Option<(f32, f32)>) {}
    pub fn update(_: Scene) {}
    pub fn poll() -> Vec<Event> {
        Vec::new()
    }
    pub fn set_visible(_: bool) {}
}

pub use paint::{Bubble, Peer, Ring, Scene};

/// 主线程消费的鼠标事件；坐标都是**屏幕物理像素**
#[derive(Debug, Clone, PartialEq)]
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
    /// 系统文件拖入宠物窗口：主线程展开环形并暂存路径
    /// （构造在 `win` 后端；macOS 走 `performDragOperation` + `take_drag_paths`）
    #[allow(dead_code)]
    DragFiles(Vec<std::path::PathBuf>),
    /// 拖拽离开了窗口：收起环形
    DragLeave,
    /// 拖拽松手：`Some(n)` = 落在第 n 个头像上，把文件发给该联系人
    FileDropped(Option<usize>),
}

pub fn start(scene: Scene, position: Option<(f32, f32)>) {
    backend::start(scene, position);
}

pub fn update(scene: Scene) {
    backend::update(scene);
}

pub fn poll() -> Vec<Event> {
    backend::poll()
}

pub fn set_visible(visible: bool) {
    backend::set_visible(visible);
}
