//! macOS：把进程变成「附件」形态，Dock 里不出现图标。

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

pub fn hide_dock_icon() {
    // 必须主线程调用；拿不到主线程标记说明时机不对，直接跳过
    let Some(marker) = MainThreadMarker::new() else {
        return;
    };

    let app = NSApplication::sharedApplication(marker);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}
