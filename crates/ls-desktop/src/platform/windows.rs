//! Windows：窗口区域圆角、屏幕/工作区换算、点外面关面板。
//!
//! Windows 的 DXGI 交换链不会把逐像素 alpha 交给 DWM，透明窗会显示成黑方块，
//! 所以**窗口**层面只能退「实心底色 + 圆角裁剪」；桌宠另走分层窗口
//! （`platform::overlay`），那里是真正的逐像素透明。

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::window;
use iced::{Point, Rectangle, Size, Task};

pub fn round_corners(id: window::Id, size: Size, scale: f32, radius: f32) -> Task<()> {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let width = (size.width * scale).round() as i32;
    let height = (size.height * scale).round() as i32;
    let diameter = ((radius * 2.0) * scale).round() as i32;

    window::run(id, move |managed| {
        use window::raw_window_handle::RawWindowHandle;
        let Ok(handle) = managed.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let hwnd = raw.hwnd.get() as *mut c_void;

        unsafe {
            // 右下角 +1 是因为区域坐标是开区间
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);

            if !region.is_null() {
                SetWindowRgn(hwnd, region, 1);
            }
        }
    })
}

/// 系统 DPI 缩放（1.0 = 96 DPI）。没有 iced 窗口时也能拿到。
pub fn ui_scale() -> f32 {
    let dpi = unsafe { GetDpiForSystem() };

    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

/// 主屏尺寸（逻辑像素）
pub fn screen_size(scale: f32) -> Size {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let (width, height) = unsafe {
        (
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
    };

    if width <= 0 || height <= 0 {
        return Size::new(1920.0, 1080.0);
    }

    Size::new(width as f32 / scale, height as f32 / scale)
}

/// 锚点所在显示器的工作区（**物理像素**，已扣掉任务栏）
pub fn work_area(anchor: Point) -> Option<Rectangle> {
    let point = POINT {
        x: anchor.x.round() as i32,
        y: anchor.y.round() as i32,
    };

    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);

        if monitor == 0 {
            return None;
        }

        let mut info = MONITORINFO {
            cb_size: std::mem::size_of::<MONITORINFO>() as u32,
            rc_monitor: RECT::default(),
            rc_work: RECT::default(),
            flags: 0,
        };

        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }

        let work = info.rc_work;

        Some(Rectangle::new(
            Point::new(work.left as f32, work.top as f32),
            Size::new(
                (work.right - work.left) as f32,
                (work.bottom - work.top) as f32,
            ),
        ))
    }
}

/// 面板是否刚被“点了外面”：左键按下且光标不在面板矩形里（`rect` 为物理像素）。
///
/// 用轮询而不是失焦事件：从托盘弹出的窗口经常拿不到焦点，
/// 那种情况下点桌面根本不会给它发 `Unfocused`。
pub fn clicked_outside(rect: Rectangle) -> bool {
    static PRESSED: AtomicBool = AtomicBool::new(false);

    let down = unsafe { GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000 } != 0;
    let was_down = PRESSED.swap(down, Ordering::Relaxed);

    // 只在“按下的那一刻”判断一次，避免按住拖动时反复触
    if !down || was_down {
        return false;
    }

    let mut point = POINT { x: 0, y: 0 };

    if unsafe { GetCursorPos(&mut point) } == 0 {
        return false;
    }

    !rect.contains(Point::new(point.x as f32, point.y as f32))
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MONITORINFO {
    cb_size: u32,
    rc_monitor: RECT,
    rc_work: RECT,
    flags: u32,
}

const MONITOR_DEFAULTTONEAREST: u32 = 2;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const VK_LBUTTON: i32 = 0x01;

#[link(name = "gdi32")]
extern "system" {
    fn CreateRoundRectRgn(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> *mut c_void;
}

#[link(name = "user32")]
extern "system" {
    fn SetWindowRgn(hwnd: *mut c_void, region: *mut c_void, redraw: i32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn MonitorFromPoint(point: POINT, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MONITORINFO) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetCursorPos(point: *mut POINT) -> i32;
}
