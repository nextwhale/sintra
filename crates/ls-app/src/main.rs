// 无控制台：debug 包也走窗口子系统，日志改写文件（见 `init_logging`）
#![windows_subsystem = "windows"]

mod app;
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

fn main() -> impl std::process::Termination {
    init_logging();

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
