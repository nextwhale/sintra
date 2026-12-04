//! Linux：判断有没有合成器。没有合成器时透明窗会变成黑框，必须降级。

use std::ffi::CString;

use x11_dl::xlib;

pub fn has_compositor() -> bool {
    // Wayland 一定有合成器
    if std::env::var("XDG_SESSION_TYPE")
        .map(|kind| kind.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
    {
        return true;
    }

    // 纯 X11：看 _NET_WM_CM_S0 有没有持有者
    let Ok(library) = xlib::Xlib::open() else {
        return true;
    };

    unsafe {
        let display = (library.XOpenDisplay)(std::ptr::null());

        if display.is_null() {
            return true;
        }

        let name = CString::new("_NET_WM_CM_S0").expect("atom 名称不含 NUL");
        let atom = (library.XInternAtom)(display, name.as_ptr(), 0);
        let owner = (library.XGetSelectionOwner)(display, atom);

        (library.XCloseDisplay)(display);

        owner != 0
    }
}
