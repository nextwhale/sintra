//! 原生「选择文件」对话框：Windows 走 Win32，macOS 走 AppKit 的 NSOpenPanel。

use std::path::PathBuf;

/// 弹出系统文件选择框；取消返回 `None`
#[cfg(target_os = "windows")]
pub fn pick_file() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OPENFILENAMEW};

    const OFN_EXPLORER: u32 = 0x0008_0000;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

    let mut buffer = [0u16; 1024];
    // 过滤器是「说明\0模式\0」重复，最后再来一个 \0
    let mut filter: Vec<u16> = "所有文件\0*.*\0\0".encode_utf16().collect();

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrFilter: filter.as_mut_ptr(),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..unsafe { std::mem::zeroed() }
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };

    if ok == 0 {
        return None;
    }

    let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);

    if end == 0 {
        return None;
    }

    let path = std::ffi::OsString::from_wide(&buffer[..end]);

    Some(PathBuf::from(path))
}

/// NSOpenPanel 只能在主线程跑；调用方在 macOS 上经 `run_on_main_thread` 调过来。
#[cfg(target_os = "macos")]
pub fn pick_file() -> Option<PathBuf> {
    use nsh_platform_macos::objc2::{
        msg_send, rc::Retained, runtime::AnyClass, runtime::AnyObject,
    };
    use nsh_platform_macos::objc2_foundation::NSURL;

    let class = AnyClass::get(c"NSOpenPanel")?;

    // SAFETY: AppKit 的 NSOpenPanel API，主线程调用。
    unsafe {
        let panel: Retained<AnyObject> = msg_send![class, openPanel];
        let _: () = msg_send![&panel, setCanChooseFiles: true];
        let _: () = msg_send![&panel, setCanChooseDirectories: false];
        let _: () = msg_send![&panel, setAllowsMultipleSelection: false];

        // NSModalResponseOK = 1
        let response: isize = msg_send![&panel, runModal];
        if response != 1 {
            return None;
        }

        let url: Option<Retained<NSURL>> = msg_send![&panel, URL];
        url.and_then(|url| url.path())
            .map(|path| PathBuf::from(path.to_string()))
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn pick_file() -> Option<PathBuf> {
    None
}
