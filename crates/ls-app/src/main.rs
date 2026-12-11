// Windows 是窗口子系统，没有控制台；macOS / Linux 保留正常进程。
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod avatar;
mod icons;
mod logo;
mod model;
mod panel;
mod pet;
mod platform;
mod preview;
mod qr;
mod state;
mod theme;
mod widgets;

/// 主窗口的启动属性：透明、无边框、置顶浮层、不进任务栏。
///
/// 必须交给 `Root::main_window_json`：NSH 默认不显示主窗口
/// （"The host never shows: the app opens the windows it declares"）。
const MAIN_WINDOW: &str = r#"{
  "defaultSize": { "width": 300, "height": 380 },
  "defaultVisible": false,
  "transparent": true,
  "frame": "none",
  "titleBar": { "style": "hidden" },
  "shadow": false,
  "level": "floating",
  "resizable": false,
  "taskbar": false
}"#;

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attrs: *const core::ffi::c_void, inherit: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
}

/// 已有实例在跑就不再开第二个：双宠物窗口叠在一起，
/// 端口被占的那个只会静默降级，拖放/收文件都会落到没服务的那份上。
#[cfg(target_os = "windows")]
fn already_running() -> bool {
    const ERROR_ALREADY_EXISTS: u32 = 183;
    let name: Vec<u16> = "Local\\qingchuan-local-sender"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let handle = unsafe { CreateMutexW(core::ptr::null(), 0, name.as_ptr()) };

    handle != 0 && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS
}

#[cfg(target_os = "windows")]
fn main() -> std::process::ExitCode {
    init_logging();

    if already_running() {
        log::warn!("已有一个轻传在运行，这个副本直接退出");
        return std::process::ExitCode::SUCCESS;
    }

    let root = nsh_platform_windows::Root::of::<app::Root>().main_window_json(MAIN_WINDOW);

    let result = nsh_platform_windows::run_app(
        nsh_platform_windows::AppSource::Rust(root),
        nsh_platform_windows::AppOptions {
            title: "轻传".to_owned(),
            app_id: "com.qingchuan.local-sender".to_owned(),
            size: (300, 380),
            transparent: true,
            skip_taskbar: true,
            ..Default::default()
        },
    );

    log::warn!("run_app 返回：事件循环结束，进程退出");

    result
}

/// macOS：AppKit 后端。Accessory = 菜单栏应用，不进 Dock / Cmd+Tab；
/// `keep_alive_on_close` 让隐藏的主窗口不结束引擎，托盘与桌宠继续跑。
#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    init_logging();

    let root = nsh_platform_macos::Root::of::<app::Root>().main_window_json(MAIN_WINDOW);

    let result = nsh_platform_macos::run_app(
        nsh_platform_macos::AppSource::Rust(root),
        nsh_platform_macos::AppOptions {
            title: "轻传".to_owned(),
            app_id: "com.qingchuan.local-sender".to_owned(),
            size: (300, 380),
            transparent: true,
            activation_policy: nsh_platform_macos::ActivationPolicy::Accessory,
            keep_alive_on_close: true,
            ..Default::default()
        },
    );

    log::warn!("run_app 返回：事件循环结束，进程退出");

    result
}

/// Linux：GTK4 后端。单实例交给 `single_instance`（GApplication over D-Bus）；
/// 托盘/通知由后端接管。桌宠的透明浮窗在 Linux 上仍是空实现
/// （`platform::overlay` 的兜底 backend），面板与托盘不受影响。
/// 注意 rust 的 ohos 目标 `target_os` 也是 `linux`，用 `target_env` 排除；
/// 鸿蒙（平板）端走 `nsh-platform-harmonyos` 的 nshm 打包链，不经这里。
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn main() -> std::process::ExitCode {
    init_logging();

    let root = nsh_platform_linux::Root::of::<app::Root>().main_window_json(MAIN_WINDOW);

    // Linux 的 run_app 返回 glib::ExitCode，转成进程退出码
    let result = nsh_platform_linux::run_app(
        nsh_platform_linux::AppSource::Rust(root),
        nsh_platform_linux::AppOptions {
            title: "轻传".to_owned(),
            app_id: "com.qingchuan.local-sender".to_owned(),
            size: (300, 380),
            single_instance: true,
            ..Default::default()
        },
    );

    log::warn!("run_app 返回：事件循环结束，进程退出");

    result.into()
}

/// 窗口子系统没有 stderr，`env_logger::init()` 默认写 stderr 等于扔掉；
/// 改成写 `%TEMP%\local-sender.log`，双击启动也能事后查。
fn init_logging() {
    let path = std::env::temp_dir().join("local-sender.log");
    let Ok(file) = std::fs::File::create(&path) else {
        return;
    };

    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Pipe(Box::new(file)))
        .try_init();

    // 没有控制台，panic 默认写 stderr 等于丢掉；改记进日志
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
    }));
}
