//! 平台差异：桌宠的透明浮窗与原生文件对话框。
//!
//! 桌宠需要逐像素 alpha 与「透明处点击穿透」，NSH 的窗口模型给不了，
//! 所以三端都保留一个独立窗口：Windows 是分层窗口线程，macOS 是
//! 非不透明的 AppKit 窗口 + 定时器。

pub mod overlay;
pub mod picker;

/// 前台窗口是不是别的进程的（用来收起自己的弹窗，不依赖焦点事件）
#[cfg(target_os = "windows")]
pub fn foreground_is_other_process() -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    unsafe {
        let hwnd = GetForegroundWindow();

        if hwnd.is_null() {
            return false;
        }

        let mut pid = 0u32;

        GetWindowThreadProcessId(hwnd, &mut pid);

        pid != 0 && pid != GetCurrentProcessId()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_is_other_process() -> bool {
    false
}
