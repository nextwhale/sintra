# 轻传 · 桌面外壳（阶段 0–2）实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把现有的「单窗口 + 抽屉」mock UI 换成 iced daemon 驱动的无主窗口外壳：托盘 + 透明桌面宠物 + 玻璃面板，视觉与 `design/ui-demo.html` 的「玻璃极简」一致。

**Architecture:** 单进程 iced daemon，启动时不创建任何窗口；托盘与宠物窗按需打开，面板窗在鼠标位置弹出、失焦即关。所有窗口共享一份 `App` 状态，`view(state, window::Id)` 按窗口 id 分派。渲染后端从 tiny-skia 切到 wgpu，因为只有 wgpu 的 surface 带 alpha 通道。网络内核（`ls-core`）在本阶段只落地「设置持久化」，其余能力留给阶段 3 之后的独立计划。

**Tech Stack:** Rust 2021 · iced 0.14（wgpu + canvas 渲染）· tray-icon 0.27 · serde/serde_json · tokio（仅为后续内核预留）

**Spec:** [2026-12-02-ui-and-interaction-redesign-design.md](./2026-12-02-ui-and-interaction-redesign-design.md)（视觉稿：[design/ui-demo.html](../../design/ui-demo.html)）

## Global Constraints

- 只允许 iced 0.14 + wgpu；禁止引入 Tauri、Slint、Electron 或任何 WebView 壳。
- 三平台：Windows 10/11、macOS 12+、Ubuntu 22.04+（GNOME/KDE 合成器）。
- `rust-toolchain.toml` 只写 `channel = "stable"` + `components = ["rustfmt", "clippy"]`，**不再钉死 windows-gnu**；`.cargo/config.toml` 删除 `[build] target`，避免非 Windows 平台被强制交叉编译。
- 各平台构建命令：
  ```powershell
  # Windows（本机无 MSVC，必须显式把工具链指到 windows-gnu）
  $mingw="C:\Users\WW\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
  $env:PATH="$mingw;$env:USERPROFILE\.cargo\bin;$env:PATH"
  $env:RUSTUP_TOOLCHAIN="stable-x86_64-pc-windows-gnu"
  cargo build
  ```
  > 已实测：`rust-toolchain.toml` 写 `channel = "stable"` 时，rustup 会把 `stable` 解析成 **host 的 MSVC 变体**（即使 `rustup default` 是 gnu），于是找不到 `link.exe`。因此本机每次 cargo 命令都要带 `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu`；macOS / Ubuntu 不加此变量，`stable` 就是本机原生工具链。
  ```bash
  # macOS
  cargo build
  ```
  ```bash
  # Ubuntu 22.04（wgpu 走 Vulkan，winit 需要 x11/wayland 头文件）
  sudo apt install -y libxkbcommon-dev libwayland-dev libx11-xcb-dev libvulkan1 mesa-vulkan-drivers
  cargo build
  ```
- 界面文案一律中文、口语化，不出现「会话 / 握手 / 传输协议 / TLS」等技术词。
- 颜色、圆角、间距只能取自 `theme.rs` 的 token，视图函数里不得出现字面量颜色。
- 单个 `.rs` 文件不超过 400 行；超过即按职责拆文件。
- 面板/聊天窗不做系统级背景模糊：iced 在 Windows 上没有 backdrop-filter 能力，玻璃感用「半透明底色 + 1px 描边 + 投影」近似。
- 仓库当前**不是 git 仓库**。计划里的「提交」步骤在用户执行 `git init` 后才有效，否则跳过。
- 每个任务结束时必须能通过：`cargo check --workspace`。

## Review Focus

以下五类问题设计文档没有写、但一定会遇到，各自的验收步骤已挂到对应任务：

1. **高 DPI 错位**：托盘点击坐标是物理像素，`window::Position::Specific` 是逻辑像素，在 125%/150% 缩放下不做换算面板会飘（Task 10）。
2. **零窗口事件循环**：daemon 启动时没有任何窗口，需确认托盘轮询仍在跑；不成立就把宠物窗提前到 Boot 里开（Task 2）。
3. **失焦即关误伤**：面板刚打开时可能根本没拿到焦点，若直接监听 `Unfocused` 会「开窗即关」；面板内任何会抢焦点的操作（文件选择框、输入法候选窗）也会误伤（Task 9、Task 10）。
4. **窗口注册表残留**：窗口被系统关闭后 `Registry` 未清理，会让「再点托盘没反应」（Task 3）。
5. **透明窗降级**：虚拟机/老显卡上 wgpu 初始化失败会白窗或崩溃，需要能退回不透明实体窗（Task 6）。

---

## 阶段 0：工作区重构

### Task 1: 拆出 4 个 crate 骨架 + 三平台构建配置

**Files:**
- Modify: `Cargo.toml`、`rust-toolchain.toml`、`.cargo/config.toml`
- Create: `crates/ls-proto/Cargo.toml`、`crates/ls-proto/src/lib.rs`
- Create: `crates/ls-core/Cargo.toml`、`crates/ls-core/src/lib.rs`
- Create: `crates/ls-web/Cargo.toml`、`crates/ls-web/src/lib.rs`、`crates/ls-web/assets/index.html`

**Interfaces:**
- Produces: `ls_proto::PROTO_VERSION: u16`、`ls_web::INDEX: &'static str`、`ls_core::VERSION: &'static str`，后续任务按名引用。

- [ ] **Step 1: 改根 `Cargo.toml` 的成员列表**

```toml
[workspace]
resolver = "2"
members = ["crates/ls-proto", "crates/ls-core", "crates/ls-web", "crates/ls-desktop"]

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "MIT"

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

- [ ] **Step 2: 写 `ls-proto`（纯数据，无 IO）**

`Cargo.toml` 依赖 `serde.workspace = true`。`lib.rs` 内容：

```rust
//! 协议层：纯数据结构，不做 IO、不依赖 UI。
pub const PROTO_VERSION: u16 = 1;

#[cfg(test)]
mod tests {
    #[test]
    fn proto_version_is_one() {
        assert_eq!(super::PROTO_VERSION, 1);
    }
}
```

- [ ] **Step 3: 写 `ls-core`（内核门面）**

`Cargo.toml` 无第三方依赖。`lib.rs`：

```rust
//! 网络内核：发现、传输、信任、会话持久化。本阶段只放设置存储。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
```

- [ ] **Step 4: 写 `ls-web`（手机端静态资源）**

`assets/index.html` 先放占位页（阶段 7 换成真页面），`lib.rs`：

```rust
pub const INDEX: &str = include_str!("../assets/index.html");

#[cfg(test)]
mod tests {
    #[test]
    fn index_is_html() {
        assert!(super::INDEX.trim_start().starts_with("<!doctype html>"));
    }
}
```

- [ ] **Step 4b: 去掉 Windows 专用构建配置**

`rust-toolchain.toml` 改成：

```toml
[toolchain]
channel = "stable"
components = ["rustfmt", "clippy"]
```

`.cargo/config.toml` 删掉 `[build] target = "x86_64-pc-windows-gnu"`（macOS / Ubuntu 直接 `cargo build`）。

**偏差记录（Task 1 实测）**：本机 rustup 的 `stable` 别名解析为 `stable-x86_64-pc-windows-msvc`，与本机 `rustup default = stable-x86_64-pc-windows-gnu` 无关；因此 Windows 构建统一用环境变量 `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu` 覆盖，不写回 `rust-toolchain.toml`，以免破坏 macOS / Ubuntu 构建。

- [ ] **Step 5: 验证工作区可编译、可测试**

```powershell
cargo check --workspace
cargo test --workspace
```
Expected: 两条命令均退出码 0，测试共 2 个通过。

- [ ] **Step 6: 提交（仓库未初始化 git 时跳过）**

```bash
git add Cargo.toml crates/ls-proto crates/ls-core crates/ls-web
git commit -m "chore: split workspace into proto/core/web/desktop crates"
```

---

### Task 2: 切到 iced daemon + wgpu，删除旧 UI

**Files:**
- Modify: `crates/ls-desktop/Cargo.toml`
- Modify: `crates/ls-desktop/src/main.rs`、`crates/ls-desktop/src/app.rs`、`crates/ls-desktop/src/model.rs`
- Delete: `crates/ls-desktop/src/ui/`（`mod.rs`、`header.rs`、`devices.rs`、`composer.rs`、`queue.rs`、`inbox.rs`、`sheet.rs`、`widgets.rs`）

**Interfaces:**
- Consumes: 无
- Produces:
  - `App::new() -> (App, Task<Message>)`
  - `App::update(&mut self, Message) -> Task<Message>`
  - `App::view(&self, window::Id) -> Element<'_, Message>`
  - `App::title(&self, window::Id) -> String`
  - `App::theme(&self, window::Id) -> Theme`
  - `App::subscription(&self) -> Subscription<Message>`
  - `model::{Device, Platform, format_size, format_ago}` 保留，其余类型删除。

- [ ] **Step 1: 换 iced 特性开关**

`Cargo.toml` 中 iced 依赖改为（去掉 `tiny-skia`，加 `wgpu` 与 `canvas`）：

```toml
iced = { version = "0.14", default-features = false, features = [
    "wgpu",
    "canvas",
    "crisp",
    "web-colors",
    "thread-pool",
    "basic-shaping",
    "advanced-shaping",
    "linux-theme-detection",
    "x11",
    "wayland",
    "tokio",
] }
```

- [ ] **Step 2: 删除旧 UI 目录**

删除 `crates/ls-desktop/src/ui/` 整个目录（8 个文件）。`model.rs` 同步删除 `FileDraft`、`QueueState`、`QueueItem`、`InboxKind`、`InboxEntry`、`Settings`、`Sheet`、`Incoming`、`default_settings`、`default_download_dir`；保留 `Platform`、`Device`、`mock_devices`、`format_size`、`format_ago`、`default_device_name`。

- [ ] **Step 3: 重写 `app.rs` 为 daemon 状态机**

只保留这些字段与消息：

```rust
pub enum Message {
    Boot,
    Window(window::Id, window::Event),
    Noop,
}

pub struct App {
    pub booted: bool,
    pub scale: f32,
}

impl App {
    pub fn new() -> (Self, Task<Message>) { ... }
    pub fn update(&mut self, message: Message) -> Task<Message> { ... }
    pub fn view(&self, _id: window::Id) -> Element<'_, Message> { ... }
    pub fn title(&self, _id: window::Id) -> String { "轻传".into() }
    pub fn theme(&self, _id: window::Id) -> Theme { theme::build(true) }
    pub fn subscription(&self) -> Subscription<Message> { ... }
}
```

规则：
- `view` 暂时返回 `container(text("")).width(0).height(0)`（无窗口时不会被调用）。
- `subscription` 只包含 `iced::window::events()`，以及「未 booted 时每 120ms 触发一次 `Boot`」的定时器（与旧代码同款：托盘必须在事件循环启动后才能创建）。
- `Message::Boot` 只把 `booted` 置 true。
- `Message::Window(id, window::Event::Rescaled(scale))` 写入 `self.scale`。

- [ ] **Step 4: 重写 `main.rs` 为 daemon 启动**

```rust
let daemon = iced::daemon(App::new, App::update, App::view)
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .style(|_, _| iced::theme::Style {
        background_color: iced::Color::TRANSPARENT,
        text_color: iced::Color::from_rgb(0.95, 0.96, 0.98),
    })
    .antialiasing(true)
    .default_font(Font::with_name(fonts::cjk_family()));
```

保留 `fonts::system_cjk()` 注入字体；`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` 保留。

- [ ] **Step 5: 编译并确认零窗口能跑起来**

```powershell
cargo build -p ls-desktop
```
Expected: 编译通过。手动运行 `target\debug\local-sender.exe`，观察约 5 秒：**不应出现任何窗口，进程应持续存活**（任务管理器可见），Ctrl+C 结束。

If 进程立刻退出（零窗口时事件循环不工作）：把 `App::new` 改为返回 `window::open(pet::settings(None))` 的任务，并把 Task 6 的宠物窗实现提前到本任务；在计划文件里记录这一偏差。

- [ ] **Step 6: 提交**

```bash
git add -A crates/ls-desktop
git commit -m "refactor(desktop): switch to iced daemon with wgpu, drop legacy panel UI"
```

---

## 阶段 1：视觉基座

### Task 3: 窗口注册表与路由

**Files:**
- Create: `crates/ls-desktop/src/windows/mod.rs`
- Modify: `crates/ls-desktop/src/main.rs`（`mod windows;`）、`crates/ls-desktop/src/app.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum View { Preview, Pet, Panel }

  #[derive(Debug, Default)]
  pub struct Registry { /* 私有字段 */ }

  impl Registry {
      pub fn route(&self, id: window::Id) -> Option<View>;
      pub fn set(&mut self, view: View, id: window::Id);
      pub fn get(&self, view: View) -> Option<window::Id>;
      pub fn forget(&mut self, id: window::Id);
  }
  ```

- [ ] **Step 1: 写失败测试**

`windows/mod.rs` 末尾：

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_known_window() {
        let mut registry = Registry::default();
        let id = window::Id::unique();
        registry.set(View::Pet, id);
        assert_eq!(registry.route(id), Some(View::Pet));
        assert_eq!(registry.get(View::Pet), Some(id));
    }

    #[test]
    fn forgetting_window_clears_slot() {
        let mut registry = Registry::default();
        let id = window::Id::unique();
        registry.set(View::Panel, id);
        registry.forget(id);
        assert_eq!(registry.route(id), None);
        assert_eq!(registry.get(View::Panel), None);
    }

    #[test]
    fn unknown_window_routes_nowhere() {
        let registry = Registry::default();
        assert_eq!(registry.route(window::Id::unique()), None);
    }
}
```

- [ ] **Step 2: 运行测试确认失败**

```powershell
cargo test -p ls-desktop windows::tests
```
Expected: 编译失败，`Registry` 未定义。

- [ ] **Step 3: 实现 `Registry`**

三个字段 `preview/pet/panel: Option<window::Id>`；`set` 覆盖同槽旧值，`forget` 清空匹配槽位。

- [ ] **Step 4: 接进 `App`**

`App` 增加 `pub windows: Registry`；`Message::Window(id, window::Event::Closed)` 调 `windows.forget(id)`；`view` 在未命中路由时返回 1×1 透明 container，禁止对未知 id `panic!`。

- [ ] **Step 5: 运行测试确认通过**

```powershell
cargo test -p ls-desktop windows::tests
cargo check --workspace
```
Expected: 3 个测试通过。

- [ ] **Step 6: 提交**

```bash
git add crates/ls-desktop/src/windows/mod.rs crates/ls-desktop/src/app.rs crates/ls-desktop/src/main.rs
git commit -m "feat(desktop): add window registry and view routing"
```

---

### Task 4: 玻璃 token 与样式

**Files:**
- Rewrite: `crates/ls-desktop/src/theme.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const PANEL_BG: Color;      // rgba(22,25,32,0.88)
  pub const SURFACE: Color;       // rgba(255,255,255,0.075)
  pub const LINE: Color;          // rgba(255,255,255,0.13)
  pub const TEXT: Color;          // #f3f6fb
  pub const TEXT_MUTED: Color;    // #9aa4b5
  pub const BRAND: Color;         // #3b82f6
  pub const BRAND_PRESSED: Color; // #2563eb
  pub const DANGER: Color;        // #ef4444
  pub const RADIUS_PANEL: f32;    // 22.0
  pub const RADIUS_ITEM: f32;     // 14.0
  pub const GAP: f32;             // 10.0
  pub const PAD: f32;             // 14.0
  pub const FS_TITLE: f32;        // 15.0
  pub const FS_BODY: f32;         // 13.0
  pub const FS_SMALL: f32;        // 12.0

  pub fn hex(color: Color) -> String;
  pub fn build(dark: bool) -> Theme;
  pub fn glass(theme: &Theme) -> container::Style;
  pub fn card(theme: &Theme) -> container::Style;
  pub fn pill(theme: &Theme, active: bool) -> container::Style;
  pub fn primary(theme: &Theme, status: button::Status) -> button::Style;
  pub fn ghost(theme: &Theme, status: button::Status) -> button::Style;
  pub fn danger(theme: &Theme, status: button::Status) -> button::Style;
  pub fn shadow() -> Shadow;      // 0 22 54 rgba(0,0,0,.48)
  ```

- [ ] **Step 1: 写失败测试**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_matches_design() {
        assert_eq!(hex(BRAND), "#3b82f6");
        assert_eq!(hex(BRAND_PRESSED), "#2563eb");
        assert_eq!(hex(DANGER), "#ef4444");
    }

    #[test]
    fn panel_is_translucent_but_readable() {
        assert!(PANEL_BG.a > 0.8 && PANEL_BG.a < 1.0);
        assert_eq!(hex(PANEL_BG), "#161920");
    }

    #[test]
    fn radius_tokens_match_design() {
        assert_eq!(RADIUS_PANEL, 22.0);
        assert_eq!(RADIUS_ITEM, 14.0);
    }
}
```

- [ ] **Step 2: 运行测试确认失败**

```powershell
cargo test -p ls-desktop theme::tests
```
Expected: 编译失败，`hex` / `BRAND` 未定义。

- [ ] **Step 3: 写 token 与样式函数**

要点：
- `hex` 用四舍五入到 `u8` 再格式化为小写；`PANEL_BG` 的 alpha 不进 `hex`。
- `glass` 用 `PANEL_BG` + `LINE` 1px 描边 + `RADIUS_PANEL`；浅色模式用 `rgba(246,247,250,0.94)`，由 `build(dark)` 的选择决定，因此 `glass` 需要读 `theme` 判断明暗。
- `card` 用 `SURFACE` 底色、无投影、`RADIUS_ITEM`。
- `primary/ghost/danger` 三态（Hovered/Pressed/Disabled/Active），文字色分别为白 / `TEXT` / 白。

- [ ] **Step 4: 运行测试确认通过**

```powershell
cargo test -p ls-desktop theme::tests
```
Expected: 3 个测试通过。

- [ ] **Step 5: 提交**

```bash
git add crates/ls-desktop/src/theme.rs
git commit -m "feat(desktop): add glass design tokens and styles"
```

---

### Task 5: 通用组件与组件图鉴窗

**Files:**
- Create: `crates/ls-desktop/src/widgets/mod.rs`
- Create: `crates/ls-desktop/src/windows/preview.rs`
- Modify: `crates/ls-desktop/src/app.rs`、`crates/ls-desktop/src/main.rs`

**Interfaces:**
- Consumes: `theme::*`、`Registry`
- Produces:
  ```rust
  pub fn avatar<'a>(name: &'a str, size: f32, online: bool) -> Element<'a, Message>;
  pub fn avatar_tile<'a>(name: &'a str, caption: &'a str, online: bool) -> Element<'a, Message>;
  pub fn pill<'a>(label: &'a str, active: bool, on_press: Message) -> Element<'a, Message>;
  pub fn switch<'a>(on: bool, on_toggle: Message) -> Element<'a, Message>;
  pub fn dot(color: Color, size: f32) -> Element<'a, Message>;
  pub fn section<'a>(title: &'a str) -> Element<'a, Message>;

  // windows/preview.rs
  pub fn settings() -> window::Settings;
  pub fn view() -> Element<'static, Message>;
  ```
- 新增消息：`Message::Noop`、`Message::PreviewToggle(bool)`、`Message::PreviewOpened(window::Id)`

- [ ] **Step 1: 实现 `widgets/mod.rs`**

- `avatar`：圆形容器（`border.radius = size/2`），底色 `BRAND` 22% 透明叠加，中央取 `name` 首字符，字号 `size * 0.42`；`online` 时用 `stack!` 在右下角叠一个 10px 绿色圆点 + 2px `PANEL_BG` 描边。
- `avatar_tile`：`avatar(44.0)` + 12px 名字 + 11px 状态，宽 84、居中。
- `pill`：胶囊按钮，`active` 用 `BRAND` 实底白字，非 active 用 `card` 样式。
- `switch`：用 `iced::widget::toggler(on).on_toggle(move |_| on_toggle.clone()).style(...)`，尺寸取默认。
- `dot`：圆形小容器。
- `section`：12px `TEXT_MUTED` 标题，带 `PAD` 左内边距。

- [ ] **Step 2: 实现 `windows/preview.rs`**

```rust
pub fn settings() -> window::Settings {
    window::Settings {
        size: Size::new(420.0, 680.0),
        decorations: true,
        resizable: false,
        position: window::Position::Centered,
        ..Default::default()
    }
}
```

`view()`：外层 `container(...).style(theme::glass)` 撑满，内含三段：按钮（primary / ghost / danger 各一）、头像（64 与 44 两种 + 离线态）、开关（开 / 关）与 pill 三态。整屉不接网络、不接状态。

- [ ] **Step 3: 接启动参数 `--preview`**

`App::new` 中若 `std::env::args().any(|a| a == "--preview")`，返回
`(app, window::open(preview::settings()).1.map(Message::PreviewOpened))`；
`Message::PreviewOpened(id)` 写入 `windows.set(View::Preview, id)`；
`view` 命中 `View::Preview` 时返回 `preview::view()`。

同时把主题接到状态上：`App` 增加 `pub dark: bool`（默认 `true`），`App::theme` 改为 `theme::build(self.dark)`，`Message::PreviewToggle(dark) => self.dark = dark`。这个字段在 Task 8 被 `settings.dark` 取代。

在 `windows/mod.rs` 顶部加 `pub mod preview;`。

- [ ] **Step 4: 目检**

```powershell
cargo run -p ls-desktop -- --preview
```
Expected: 出现 420×680 无系统模糊的深色玻璃窗，圆角 22、1px 描边、投影可见；与 `design/ui-demo.html` 中「玻璃极简」区块观感一致。**截图留存**，若圆角出现黑角或白边，说明窗口未开 `transparent`，回看 Task 2 的 `.style` 是否返回了透明背景。

- [ ] **Step 5: 提交**

```bash
git add crates/ls-desktop/src/widgets crates/ls-desktop/src/windows/preview.rs crates/ls-desktop/src/app.rs
git commit -m "feat(desktop): add glass widgets and preview gallery"
```

---

## 阶段 2：窗口骨架

### Task 6: 宠物引擎（三款形象 + 动画 + 拖动）

**Files:**
- Create: `crates/ls-desktop/src/windows/pet.rs`
- Modify: `crates/ls-desktop/src/app.rs`、`crates/ls-desktop/src/main.rs`、`crates/ls-desktop/src/windows/mod.rs`

**Interfaces:**
- Consumes: `theme`、`Registry`
- Produces:
  ```rust
  pub const SIZE: f32 = 96.0;
  pub const RING_SIZE: f32 = 340.0;

  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum Skin { Kangaroo, Whale, Boat }

  /// 待机 / 拖动 / 刚收到 / 有未读
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum Mood { Idle, Drag, Receive, Unread }

  pub fn settings(position: Option<Point>) -> window::Settings;
  pub fn view<'a>(skin: Skin, mood: Mood, phase: f32) -> Element<'a, Message>;
  ```
- 新增消息：`PetPress`、`PetPressAt(window::Id, Option<Point>)`、`PetRelease`、`PetReleaseAt(window::Id, Option<Point>)`、`PetOpened(window::Id)`、`PetMoved(Point)`、`PetTick`

- [ ] **Step 0: 注册模块**

在 `windows/mod.rs` 顶部加 `pub mod pet;`，并在 `View::Pet` 分支里调用 `pet::view(...)`。

- [ ] **Step 1: 写窗口设置**

```rust
pub fn settings(position: Option<Point>) -> window::Settings {
    window::Settings {
        size: Size::new(SIZE, SIZE),
        transparent: true,
        decorations: false,
        resizable: false,
        level: window::Level::AlwaysOnTop,
        position: position.map(window::Position::Specific).unwrap_or_default(),
        #[cfg(target_os = "windows")]
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            ..Default::default()
        },
        ..Default::default()
    }
}
```

- [ ] **Step 2: 拆成三个文件**

```
windows/pet/mod.rs      // 窗口设置、view、mouse_area、拖动
windows/pet/art.rs      // draw_kangaroo / draw_whale / draw_boat
windows/pet/motion.rs   // Skin、Mood、相位推进与分块位移
```

`motion.rs` 只做纯计算，方便单测：

```rust
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub bob: f32,        // 整体纵向偏移，±4
    pub tilt: f32,       // 整体旋转，弧度
    pub blink: f32,      // 0=睁眼 1=闭眼（眼睛纵向缩放）
    pub ear: f32,        // 耳朵摆动，±0.16 rad
    pub tail: f32,       // 尾巴摆动，±0.2 rad
    pub wheel: f32,      // 桨轮角度，0..2π
    pub flag: f32,       // 旗面 skew，±0.12
    pub puff: f32,       // 气泡/云团进度，0..1
}

pub fn pose(skin: Skin, mood: Mood, t: f32) -> Pose;
```

`pose` 的节奏：`bob = sin(t * 2.6) * 3`；`blink` 用 4.4s 周期，仅在最后 3% 时间为 1；`Receive` 时幅度 ×1.8、`Drag` 时 `tilt = -bob * 0.06`。

- [ ] **Step 3: 三款矢量绘制**

坐标与配色**直接照抄** [design/brand-and-pets.html](../../design/brand-and-pets.html) 里对应的 SVG（`viewBox="0 0 96 96"`），把每个 `<path>` 的 `d` 转成 `canvas::Path::new(|b| b.move_to/line_to/bezier_curve_to/close())`。三款必须包含的分块：

- 袋鼠：尾、后脚、身体、育袋（`BRAND` + 12% 白）、前臂、耳朵、头、口鼻、鼻、眼、腮红。
- 巨鲸：尾鳍、身体、背鳍、腹线、眼（白色眼白 + 深色瞳 + 高光）、眉、气泡 ×3。
- 飞舟：云团、双翼、桅杆、旗、船体与木板线、船头眼睛、桨轮 ×2（十字桨叶）。

每块用 `Pose` 的对应字段做位移/旋转：整体 `bob + tilt` 作用于所有块；`ear/tail/wheel/flag` 只作用于各自分组。未读时在 `(78,20)` 画半径 7 的 `DANGER` 圆 + 2px `PANEL_BG` 描边。

- [ ] **Step 4: 动画驱动**

- `App` 增加 `pet_clock: f32`；`subscription` 在宠物窗存在时加 `iced::time::every(Duration::from_millis(16)).map(|_| Message::PetTick)`。
- `Message::PetTick`：`pet_clock += 0.016`，仅当 `windows.get(View::Pet).is_some()` 时推进（宠物关掉就自动停止，不空转）。
- `view` 把 `motion::pose(skin, mood, pet_clock)` 的结果传给 canvas；`canvas::Cache` 的键为 `(skin, mood, 相位量化到 0.02)`，避免每帧重建路径缓存。

- [ ] **Step 3: 接拖动与点击**

- `view` 用 `mouse_area(canvas(...))`，`.on_press(Message::PetPress).on_release(Message::PetRelease)`。
- `PetPress`：若已有宠物 id，返回 `Task::batch([window::position(id).map(move |p| Message::PetPressAt(id, p)), window::drag(id)])`。
- `PetRelease`：`window::position(id).map(|p| Message::PetReleaseAt(id, p))`。
- `PetReleaseAt(_, Some(p))`：与 `press_at` 比较，位移 ≤ 4px 视为点击（本任务先只记录，展开逻辑在 Task 7）。
- `window::Event::Moved(p)` 且 `id == pet` 时写 `self.pet_pos = p`。

- [ ] **Step 4: 启动时按需开窗**

`App::new` 返回的任务里加入「若 `pet_enabled` 则 `window::open(pet::settings(None))`」，用 `.map(Message::PetOpened)` 写注册表。
`view` 命中 `View::Pet` 时返回 `pet::view(self.skin, self.mood(), self.pet_clock)`；本任务 `skin` 先固定 `Skin::Kangaroo`，Task 8 接设置项。

- [ ] **Step 5: 目检**

```powershell
cargo run -p ls-desktop
```
Expected: 桌面出现一只无边框、无白底的袋鼠，呼吸浮动、会眨眼、耳朵与尾巴偶尔动；按住可拖动；任务栏**没有**它。若出现不透明黑底，检查宠物 `view` 外层容器是否 `background: None`。

- [ ] **Step 6: 提交**

```bash
git add crates/ls-desktop/src/windows/pet.rs crates/ls-desktop/src/app.rs crates/ls-desktop/src/windows/mod.rs
git commit -m "feat(desktop): add transparent desktop pet window"
```

---

### Task 7: 宠物环形展开与收起

**Files:**
- Modify: `crates/ls-desktop/src/app.rs`

**Interfaces:**
- Consumes: `pet::SIZE`、`pet::RING_SIZE`、`Registry`
- Produces:
  ```rust
  // pet.rs
  pub fn ring_view<'a>(peers: &'a [model::Device], phase: f32) -> Element<'a, Message>;
  pub fn expanded_position(center: Point) -> Point;   // center - (RING_SIZE/2)
  ```
- 新增消息：`PetClick`、`RingToggled(bool)`、`PeerClicked(String)`、`CycleSkin`
- 新增状态：`App.ring_open: bool`、`App.peers: Vec<model::Device>`（本任务用 `model::mock_devices()` 的前 6 个）

- [ ] **Step 1: 环形布局**

`ring_view`：`RING_SIZE × RING_SIZE` 的透明画布 + 绝对定位头像。用 `stack!` 叠 6 个 `container(widgets::avatar(44.0))`，每个 `container` 用 `.padding(...)` 到指定偏移，圆心 `(170,170)`、半径 96、角度 `-90° + i*60°`。中心放当前皮肤的小尺寸绘制（复用 `pet::view` 的 canvas，尺寸缩到 96）。

- [ ] **Step 2: 展开 / 收起**

```rust
fn toggle_ring(&mut self) -> Task<Message> {
    let Some(id) = self.windows.get(View::Pet) else { return Task::none() };
    let center = self.pet_pos.unwrap_or_default();
    if self.ring_open { /* resize(96) + move_to(center - Size/2) */ }
    else { /* resize(340) + move_to(center - 170) */ }
}
```

展开后，宠物本体固定在 `(122,122)..(218,218)` 区域内绘制，环形头像围绕它。

- [ ] **Step 3: 点击语义**

- `PetReleaseAt` 位移 ≤ 4px 且 `!ring_open` → 展开；`ring_open` 时对宠物本体的点击 → 收起。
- 头像点击 → `Message::PeerClicked(id)`：本任务只 `println!` 一行（阶段 6 接聊天窗）。
- 环形展开时，按住中心宠物拖动 → `Mood::Drag`（耳朵后压、身体倾斜），松手回到 `Idle`。
- 窗口缩放过程中若窗口 id 失配（`resize` 与 `move_to` 的顺序导致闪动），按「先 move_to 再 resize」重试一次。

- [ ] **Step 4: 目检**

```powershell
cargo run -p ls-desktop
```
Expected: 点一下宠物 → 窗口扩到 340×340，6 个头像绕宠物排成环；宠物不会被裁掉；再点宠物 → 收回 96×96，且位置不漂移。快速连点 5 次不出现两个环。

- [ ] **Step 5: 提交**

```bash
git add crates/ls-desktop/src/windows/pet.rs crates/ls-desktop/src/app.rs
git commit -m "feat(desktop): expand pet into contact ring"
```

---

### Task 8: 设置持久化（ls-core）与宠物位置接线

**Files:**
- Create: `crates/ls-core/src/settings.rs`
- Modify: `crates/ls-core/src/lib.rs`、`crates/ls-core/Cargo.toml`、`crates/ls-desktop/Cargo.toml`、`crates/ls-desktop/src/app.rs`、`crates/ls-desktop/src/model.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Settings {
      pub device_name: String,
      pub lang_override: Option<String>,   // 仅调试用；None = 跟随系统
      pub download_dir: PathBuf,
      pub pet_enabled: bool,
      pub pet_skin: String,          // "kangaroo" | "whale" | "boat"
      pub pet_position: Option<(f32, f32)>,
      pub dark: bool,
      pub accepting: bool,
      pub accept_trusted: bool,
      pub notify: bool,
      pub subnets: Vec<String>,
  }
  impl Default for Settings;

  pub struct Store { /* path */ }
  impl Store {
      pub fn default_path() -> PathBuf;                 // %APPDATA%\轻传\settings.json
      pub fn new(path: PathBuf) -> Self;
      pub fn load(&self) -> Settings;                   // 缺失或损坏返回默认值
      pub fn save(&self, settings: &Settings) -> std::io::Result<()>;  // 临时文件 + rename
  }
  ```
- `serde` 派生，`#[serde(default)]`；`pub fn default_download_dir() -> PathBuf`（`%USERPROFILE%\Downloads\轻传`）、`pub fn default_device_name() -> String`（`COMPUTERNAME` → `USER` → "我的电脑"）。

- [ ] **Step 1: 写失败测试**

`settings.rs` 末尾，用 `tempfile` dev-dependency：

```rust
#[test]
fn save_then_load_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("settings.json"));
    let mut settings = Settings::default();
    settings.device_name = "书房台式".into();
    settings.pet_position = Some((120.0, 340.0));
    store.save(&settings).unwrap();
    assert_eq!(store.load(), settings);
}

#[test]
fn missing_file_yields_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("nope.json"));
    assert_eq!(store.load(), Settings::default());
}

#[test]
fn corrupt_file_yields_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, b"{ not json").unwrap();
    assert_eq!(Store::new(path).load(), Settings::default());
}

#[test]
fn save_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let store = Store::new(path.clone());
    store.save(&Settings::default()).unwrap();
    assert!(path.exists());
    assert!(!path.with_extension("json.tmp").exists());
}
```

- [ ] **Step 2: 运行确认失败**

```powershell
cargo test -p ls-core settings::tests
```
Expected: 编译失败，`Settings` 未定义。

- [ ] **Step 3: 实现 `Settings` 与 `Store`**

- `Default`：`device_name = default_device_name()`、`lang_override = None`、`download_dir = default_download_dir()`、`pet_enabled = true`、`pet_skin = "kangaroo"`、`pet_position = None`、`dark = true`、`accepting = true`、`accept_trusted = true`、`notify = true`、`subnets = vec![]`（阶段 3 填默认网段）。
- `default_path`：`std::env::var_os("APPDATA")` → 无则 `USERPROFILE\.轻传`；文件名 `settings.json`。
- `save`：先写 `settings.json.tmp`，`sync_all` 后 `std::fs::rename` 覆盖；父目录不存在先 `create_dir_all`。
- `load`：读文件 → `serde_json::from_slice` → 失败一律 `Settings::default()`，不 panic、不打印技术错误。

- [ ] **Step 4: 接到桌面端**

- `ls-desktop/Cargo.toml` 加 `ls-core = { path = "../ls-core" }`。
- `App` 增加 `pub settings: ls_core::settings::Settings`、`store: ls_core::settings::Store`；`App::new` 里 `store.load()`。
- 宠物开窗改用 `settings.pet_enabled` 与 `settings.pet_position.map(|(x, y)| Point::new(x, y))`。
- `Message::PetReleaseAt`（位移 > 4px 视为拖动结束）触发一次 `store.save()`，把 `pet_pos` 写进 `settings.pet_position`。
- 删除 `model.rs` 里已迁移到 `ls-core` 的 `default_device_name`，`mock_devices` 里的名字保持不变。

- [ ] **Step 5: 运行测试与整体检查**

```powershell
cargo test -p ls-core
cargo check --workspace
```
Expected: 4 个测试通过；`%APPDATA%\轻传\settings.json` 在手动拖一次宠物后出现。

- [ ] **Step 6: 提交**

```bash
git add crates/ls-core crates/ls-desktop
git commit -m "feat(core): persist settings atomically; remember pet position"
```

---

### Task 9: 面板窗口（三页骨架）

**Files:**
- Create: `crates/ls-desktop/src/windows/panel.rs`
- Modify: `crates/ls-desktop/src/app.rs`、`crates/ls-desktop/src/windows/mod.rs`

**Interfaces:**
- Consumes: `theme`、`widgets`、`Registry`、`ls_core::settings::Settings`
- Produces:
  ```rust
  pub const WIDTH: f32 = 300.0;
  pub const HEIGHT: f32 = 380.0;

  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum Page { People, Qr, Setup }

  pub fn settings(at: Point) -> window::Settings;
  pub fn view<'a>(app: &'a App) -> Element<'a, Message>;   // 内含三页
  ```
- 新增消息：`PanelOpened(window::Id)`、`PanelPage(Page)`、`PanelTab(Tab)`、`PanelDismiss`、`PanelFocused`、`SetDark(bool)`、`SetPetEnabled(bool)`、`SetPetSkin(pet::Skin)`、`ToggleFavorite(String)`、`RenameSubmit(String)`、`DeviceNameChanged(String)`、`PetRightPress`

- [ ] **Step 1: 窗口设置**

在 `windows/mod.rs` 顶部加 `pub mod panel;`。

300×380、`transparent: true`、`decorations: false`、`resizable: false`、`level: AlwaysOnTop`、`position: Specific(at)`、Windows 上 `skip_taskbar: true`。

- [ ] **Step 2: 三页**

- 顶部：`widgets::pill` 三连（"最近" / "扫码" / "设置"），当前页高亮。
- `People`：顶部两个 Tab「已收藏 / 局域网」；3 列 `avatar_tile` 网格（已收藏最多 9 个；局域网按在线→最近在线排序，只渲染前 9 个，超出显示「还有 N 台…」）；每块右下角一颗星，空心=未收藏、实心 `BRAND`=已收藏，点击立即落盘。
- 名字就地编辑：点 `avatar_tile` 的名字 → 变 `text_input`，回车或失焦提交；1–24 字符，空则还原。
- `Qr`：居中的 180×180 `card` 占位方块 + 文案 "网络服务启动后，这里显示二维码"，下方一个 `ghost` 按钮 "复制链接"（本阶段禁用）。
- `Setup`：设备名 `text_input`（占位 "这台电脑的名字"）+ "深色" 开关 + "桌面宠物" 开关 + **形象三选一**（三个 44px 小头像：袋鼠 / 鲸鱼 / 飞舟，选中描边 `BRAND`），切换即时生效并落盘 `pet_skin`。

- [ ] **Step 3: 打开与关闭**

- `Message::PetRightPress`（`mouse_area` 的 `on_right_press`）→ 在宠物右上角 `Point::new(pet.x + 104.0, pet.y - 40.0)` 打开面板。
- `window::Event::Unfocused` 且 `id == panel` → `window::close(id)`；`Closed` 事件由 `Registry::forget` 清理。
- **防「开窗即关」**：开窗任务里追加 `window::gain_focus(id)`；`App` 增加 `panel_focused: bool`，收到 `window::Event::Focused` 置 true，只有 `panel_focused == true` 时的 `Unfocused` 才关闭；`panel_focused` 在每次开窗时重置为 false。
- `Message::SetPetEnabled(false)` → `.and_then` 关闭宠物窗；`true` 且无宠物窗时重新 `window::open`。
- `SetDark` 写 `settings.dark` 并落盘（沿用 `Store::save`）。

- [ ] **Step 4: 目检**

```powershell
cargo run -p ls-desktop
```
Expected: 右键宠物 → 面板出现在宠物右上方；三页可切；点桌面 → 面板自动消失；关掉「桌面宠物」开关 → 宠物立刻消失；点「最近」里的头像目前无反应（阶段 6 接聊天）。

- [ ] **Step 5: 提交**

```bash
git add crates/ls-desktop/src/windows/panel.rs crates/ls-desktop/src/app.rs
git commit -m "feat(desktop): add glass panel with three pages"
```

---

### Task 10: 托盘重写与接线

**Files:**
- Rewrite: `crates/ls-desktop/src/tray.rs`
- Modify: `crates/ls-desktop/src/app.rs`

**Interfaces:**
- Consumes: `Registry`、`ls_core::settings::Settings`
- Produces:
  ```rust
  pub enum TrayAction {
      OpenPanel { x: f64, y: f64 },  // 物理像素
      ShowQr,
      SetAccepting(bool),
      TogglePet(bool),
      Quit,
  }

  pub fn init(accepting: bool, pet_enabled: bool) -> Result<(), String>;
  pub fn poll() -> Vec<TrayAction>;
  pub fn set_accepting(accepting: bool);
  pub fn set_pet_enabled(enabled: bool);
  pub fn set_alert(alert: bool);
  ```

- [ ] **Step 1: 菜单收敛为 6 项**

顺序：`显示二维码` / `网络范围…`（CheckMenuItem 的父级占位，`set_enabled(false)`，阶段 9 接真子菜单）/ `桌面宠物`（CheckMenuItem）/ `暂停接收`（CheckMenuItem）/ `开机自启`（CheckMenuItem，`set_enabled(false)` 占位）/ 分隔线 / `退出轻传`。

- [ ] **Step 2: 左键带坐标**

`TrayIconEvent::Click { button: Left, button_state: Up, position, .. }` → `TrayAction::OpenPanel { x: position.x, y: position.y }`。

- [ ] **Step 3: 物理 → 逻辑换算**

`Message::TrayOpenPanel { x, y }` 中用 `self.scale` 换算：

```rust
let at = Point::new((x / self.scale as f64) as f32, (y / self.scale as f64) as f32);
```

再夹到屏幕内（`x.max(8.0)`、`y.max(8.0)`），避免面板跑到任务栏之外。

- [ ] **Step 4: 事件接线**

- `OpenPanel` → 若面板已存在先 `window::close` 再重开；否则 `window::open(panel::settings(at))`。
- `ShowQr` → 打开面板并切到 `Page::Qr`。
- `SetAccepting(v)` → 写 `settings.accepting` + 落盘，不改窗口。
- `TogglePet(v)` → 与 Task 9 的 `SetPetEnabled` 同一条路径。
- `Quit` → `iced::exit()`。
- `set_alert`：`unread > 0` 时 620ms 交替普通图标 / 带红点图标；图标绘制改为**三叉交叉箭头**（见 Step 4b）。

- [ ] **Step 4b: 托盘图标改成三叉箭头**

新建 `crates/ls-desktop/src/logo.rs`：

```rust
/// 把三支 120° 交叉的箭头栅格化成 RGBA，size 为 16/32/48 等像素边长。
pub fn raster(size: u32, color: Color, alert: bool) -> Vec<u8>;
```

实现：在归一化 `0..1` 坐标系里对每像素做「三支旋转后的箭头多边形」的点内判定 + 4×4 超采样抗锯齿。单支箭头（64 视图，底边朝下、箭头朝中心）为
`M32 38 L41 50 L36 50 L36 62 L28 62 L28 50 L23 50 Z`，三支按 `rotate(0/120/240, 32, 32)` 叠加，中心自然留出半径 6 的负空间。`alert` 时右上角叠加 `DANGER` 红点 + 2px 描边。单元测试：

```rust
#[test]
fn icon_has_transparent_corners_and_opaque_center() {
    let px = raster(32, Color::WHITE, false);
    assert_eq!(px[3], 0);                        // 左上角透明
    let center = ((16 * 32 + 16) * 4 + 3) as usize;
    assert_eq!(px[center], 255);                 // 中心被箭杆覆盖
}
```

`tray.rs` 的 `build_icon` 改为调用 `logo::raster(32, Color::from_rgb(0.95, 0.96, 0.98), alert)`；深浅任务栏都用浅色版本，红点保持 `DANGER`。

- [ ] **Step 5: 目检（含高 DPI）**

```powershell
cargo run -p ls-desktop
```
Expected：
1. 左键托盘 → 面板出现在鼠标正上方附近（100% 缩放误差 ≤ 8px）。
2. 把系统缩放改成 125% 重启程序，重复上一步，面板仍出现在鼠标附近（误差 ≤ 12px）。
3. 右键托盘 → 6 项菜单，勾选「桌面宠物」与面板里的开关联动。
4. 重复点左键 5 次，只会有一个面板窗（关旧开新不叠加）。

- [ ] **Step 6: 提交**

```bash
git add crates/ls-desktop/src/tray.rs crates/ls-desktop/src/app.rs
git commit -m "feat(desktop): rewire tray with cursor-anchored panel"
```

---

### Task 11: 三平台差异收口

**Files:**
- Create: `crates/ls-desktop/src/platform/mod.rs`（内部按 `cfg` 分 `windows.rs` / `macos.rs` / `linux.rs`）
- Modify: `crates/ls-desktop/src/main.rs`、`src/tray.rs`、`src/windows/pet/mod.rs`

**Interfaces:**
- Produces:
  ```rust
  pub fn hide_dock_icon();            // macOS：NSApplicationActivationPolicy::Accessory
  pub fn has_compositor() -> bool;    // Linux：X11 下检查 _NET_WM_CM_S0 是否有人持有
  pub fn tray_available() -> bool;    // tray::init 成功与否的结果缓存
  ```

- [ ] **Step 1: macOS 去 Dock 图标**

`App::new` 里 `#[cfg(target_os = "macos")] platform::hide_dock_icon();`，实现用 `objc2` + `objc2-app-kit` 调 `NSApplication::setActivationPolicy(1)`（Accessory）。这两个 crate 只在 `[target.'cfg(target_os = "macos")'.dependencies]` 出现，Windows/Linux 包体不受影响。

- [ ] **Step 2: Linux 合成器检测**

`has_compositor()`：`XDG_SESSION_TYPE=wayland` 直接返回 true；X11 下用 `x11-dl` 查询 `_NET_WM_CM_S0` 选择所有者。
`pet::settings()` 增加参数 `transparent: bool`：不支持合成器时传 `false`，并把宠物窗改成 `RADIUS_ITEM` 圆角的实心 `PANEL_BG` 方块（视觉降级，不影响功能）。

- [ ] **Step 3: 托盘不可用时的兜底**

`tray::init` 失败（Ubuntu 未装 AppIndicator 扩展）时不阻塞启动：宠物窗照常出现，右键宠物即可打开面板；同时在面板顶部显示一行 `TEXT_MUTED`：「这台系统没有托盘，右键桌宠即可打开面板」。

- [ ] **Step 4: 验证**

```powershell
cargo check --workspace
cargo test --workspace
```
Expected: Windows 上零回归（所有测试通过、宠物仍透明）。
macOS / Ubuntu 各人工跑一次 `cargo run -p ls-desktop`，确认：Dock 无图标（mac）、宠物可见、右键能开面板；Ubuntu 纯 X11 无合成器时宠物变成实心方块而不是黑窗。

- [ ] **Step 5: 提交**

```bash
git add crates/ls-desktop
git commit -m "feat(desktop): platform-specific tray, dock and transparency fallbacks"
```

---

### Task 12: 国际化基座（阶段 1c）

**Files:**
- Create: `crates/ls-core/src/i18n/mod.rs`、`crates/ls-core/src/i18n/{zh_hans,zh_hant,en,ja,ko,es,pt,fr,de,it,ru,tr,vi,id,ar,hi,th}.rs`
- Modify: `crates/ls-core/src/lib.rs`、`crates/ls-core/Cargo.toml`（加 `sys-locale = "0.3"`）、`crates/ls-desktop/Cargo.toml`（iced 特性加 `advanced-shaping`）、`crates/ls-desktop/src/{app.rs,fonts.rs,main.rs}`、所有视图文件（把硬编码中文换成 `t.xxx`）

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum Lang { ZhHans, ZhHant, En, Ja, Ko, Es, Pt, Fr, De, It, Ru, Tr, Vi, Id, Ar, Hi, Th }

  impl Lang {
      pub fn from_tag(tag: &str) -> Lang;   // "ko-KR" -> Ko，"zh-TW" -> ZhHant，"ar-EG" -> Ar，未知 -> En
      pub fn detect() -> Lang;              // 读 sys_locale，失败 -> En
      pub fn code(self) -> &'static str;    // "ko"
      pub fn is_rtl(self) -> bool;          // 仅 Ar 为 true，用于文本对齐
  }

  pub struct Tr {
      pub app_name, tray_open_panel, tray_qr, tray_pet, tray_pause, tray_autostart, tray_quit,
      pub tab_favorites, tab_lan, empty_favorites, empty_lan, peers_more,
      pub status_online, status_offline, action_favorite, action_unfavorite,
      pub rename_hint, rename_too_long,
      pub setup_name, setup_dark, setup_pet, setup_skin, setup_language_debug,
      pub skin_kangaroo, skin_whale, skin_boat: &'static str,
  }

  pub fn tr(lang: Lang) -> &'static Tr;
  ```

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn every_language_is_registered() {
    for lang in Lang::ALL {
        let t = tr(lang);
        assert!(!t.app_name.is_empty(), "{} 缺少 app_name", lang.code());
        assert!(t.values().iter().all(|v| !v.trim().is_empty()), "{} 有空文案", lang.code());
    }
}

#[test]
fn detects_required_locales() {
    assert_eq!(Lang::from_tag("ko-KR"), Lang::Ko);
    assert_eq!(Lang::from_tag("tr"), Lang::Tr);
    assert_eq!(Lang::from_tag("vi-VN"), Lang::Vi);
    assert_eq!(Lang::from_tag("id-ID"), Lang::Id);
    assert_eq!(Lang::from_tag("ar-EG"), Lang::Ar);
    assert_eq!(Lang::from_tag("hi-IN"), Lang::Hi);
    assert_eq!(Lang::from_tag("th-TH"), Lang::Th);
    assert_eq!(Lang::from_tag("zh-TW"), Lang::ZhHant);
    assert_eq!(Lang::from_tag("zh-CN"), Lang::ZhHans);
    assert_eq!(Lang::from_tag("xx-YY"), Lang::En);
}
```

`Tr::values(&self) -> Vec<&'static str>` 由 `macro_rules! tr_fields` 自动生成，新增字段只改一处，忘翻译会直接编译失败或测试失败。

- [ ] **Step 2: 实现 `Lang` 与 `tr()`**

`from_tag` 只看语言主标签（`-` 前两字母）：`zh` 再看地区（`TW/HK/MO` → ZhHant，其余 ZhHans）；`in` 视为 `id`。`detect()` 用 `sys_locale::get_locale()` 后走 `from_tag`。

- [ ] **Step 3: 写 17 份文案**

每份一个 `pub const TR: Tr = Tr { ... };`，先覆盖上面列出的 26 个字段。英文为基准，其余语种按语义翻译，**禁止机翻腔**（例如「用完就走」译为 "Send it and move on"，不要逐字直译）。`zh_hans` 可用现有界面文案。阿拉伯语文案需人工校验连写与方向。

- [ ] **Step 4: 按语言选字体**

`fonts.rs` 增加：

```rust
pub fn family_for(lang: Lang) -> &'static str;
pub fn load_for(lang: Lang) -> Option<Vec<u8>>;
```

映射：zh → 微软雅黑 / 苹方，ja → Yu Gothic（`YuGothM.ttc`），ko → Malgun Gothic（`malgun.ttf`），ar → Segoe UI / Noto Naskh Arabic，hi → Nirmala UI / Noto Sans Devanagari，th → Leelawadee UI / Noto Sans Thai，其余 → 系统默认（不加字体）。linux 对应 Noto CJK 各字重路径。`main.rs` 的 `default_font` 改为按 `lang` 取；`App::theme` 的文本对齐在 `lang.is_rtl()` 时改为右对齐（仅文本块，布局不镜像）。

- [ ] **Step 5: 接进 App 与调试开关**

- `App` 增加 `lang: Lang`，启动时 `settings.lang_override` 优先，否则 `Lang::detect()`。
- `--lang=ko` 启动参数；面板设置页右下角放一个地球图标，点击在 17 种语言间循环切换，仅在 `cfg!(debug_assertions)` 或 `--debug` 时渲染。
- 所有视图把中文字面量替换为 `let t = tr(self.lang);` 取值。

- [ ] **Step 6: 目检**

```powershell
cargo run -p ls-desktop -- --debug
```
Expected: 点击地球依次切换语言，托盘菜单、面板三页、空状态全部跟着变；切到 `ko` 后不出现中文残留、不出现方块字；重启后仍保持上次语言（因为写进了 `lang_override`）。

- [ ] **Step 7: 提交**

```bash
git add crates/ls-core/src/i18n crates/ls-desktop
git commit -m "feat(i18n): add 14-locale string tables and per-language fonts"
```

---

### Task 13: 默认名字、设备表与收藏（阶段 1d）

**Files:**
- Create: `crates/ls-core/src/naming/mod.rs`、`crates/ls-core/src/naming/words/{zh_hans,zh_hant,en,ja,ko,es,pt,fr,de,it,ru,tr,vi,id,ar,hi,th}.rs`
- Create: `crates/ls-core/src/contacts.rs`
- Modify: `crates/ls-core/src/settings.rs`、`crates/ls-desktop/src/{app.rs,model.rs}`、`crates/ls-desktop/src/windows/panel.rs`、`widgets/mod.rs`

**Interfaces:**
- Produces:
  ```rust
  // naming
  pub fn generate(lang: Lang, seed: &str, ip: Ipv4Addr) -> String;
  pub fn local_ipv4() -> Option<Ipv4Addr>;
  /// 按 device_id 字典序去重：首个保留，其余追加 -2/-3
  pub fn dedupe<'a>(items: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(&'a str, String)>;

  // contacts
  pub struct Contact { pub peer_id: String, pub favorited_at: u64 }
  pub struct ContactStore { /* path */ }
  impl ContactStore {
      pub fn new(path: PathBuf) -> Self;
      pub fn load(&self) -> Vec<Contact>;
      pub fn is_favorite(&self, peer_id: &str) -> bool;
      pub fn toggle(&self, peer_id: &str) -> std::io::Result<bool>;  // 返回切换后的状态
  }
  ```

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn name_is_stable_and_carries_ip_tail() {
    let ip: Ipv4Addr = "192.168.1.137".parse().unwrap();
    let a = generate(Lang::ZhHans, "device-a", ip);
    let b = generate(Lang::ZhHans, "device-a", ip);
    assert_eq!(a, b);
    assert!(a.ends_with("137"), "名字应带 IP 尾号：{a}");
    assert_ne!(generate(Lang::ZhHans, "device-b", ip), a);
}

#[test]
fn latin_languages_use_spaces() {
    let ip: Ipv4Addr = "10.0.0.42".parse().unwrap();
    let name = generate(Lang::En, "seed", ip);
    assert_eq!(name.split_whitespace().count(), 3, "英文名应为 形容词 名词 尾号：{name}");
}

#[test]
fn dedupe_suffixes_after_the_first() {
    let items = vec![("b", "海豚137"), ("a", "海豚137"), ("c", "海豚137")];
    let out = dedupe(items.into_iter());
    assert_eq!(out, vec![("a", "海豚137"), ("b", "海豚137-2"), ("c", "海豚137-3")]);
}

#[test]
fn favorite_toggle_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let store = ContactStore::new(dir.path().join("contacts.json"));
    assert!(!store.is_favorite("p1"));
    assert!(store.toggle("p1").unwrap());
    assert!(ContactStore::new(store.path()).is_favorite("p1"));
    assert!(!store.toggle("p1").unwrap());
}
```

- [ ] **Step 2: 写词表**

每种语言一个文件，结构固定：

```rust
pub const ADJECTIVES: [&str; 12] = [...];   // 如 漂亮/可爱/凶猛/安静/飞快…
pub const ANIMALS:   [&str; 4] = [...];     // 海豚/袋鼠/猫头鹰/水獭
pub const FRUITS:    [&str; 4] = [...];     // 西瓜/柠檬/荔枝/芒果
pub const VEGGIES:   [&str; 4] = [...];     // 南瓜/萝卜/玉米/豌豆
```

17 个语种共 17 × 24 = 408 个词条，全部人工编写，禁止机翻。风格基准：中文「漂亮海豚、凶猛西瓜、可爱南瓜」；英文 "Brave Dolphin, Sunny Mango"；韩语 "용감한 고래, 귀여운 수박"；土耳其语 "Cesur Yunus, Tatlı Karpuz"；越南语 "Cá heo dũng cảm, Dưa hấu đáng yêu"；印尼语 "Dolphin Pemberani, Semangka Lucu"；阿语 "دولفين شجاع، بطيخ لطيف"；印地语 "बहादुर डॉल्फिन, प्यारा तरबूज"；泰语 "โลมาผู้กล้า, แตงโมน้อย".
测试：每个词表长度正确、无空串、无重复。

- [ ] **Step 3: 实现 `generate`**

哈希 `seed` 到 `u64`（`DefaultHasher` 即可，不引入依赖），取模选形容词与名词（名词池 = 动物+水果+蔬菜 12 个），再拼 IP 尾号；无空格语言直接拼接，拉丁/韩/土/越/印尼用单空格连接。`local_ipv4()` 用 `UdpSocket::bind("0.0.0.0:0")` + `connect("8.8.8.8:80")` + `local_addr()`，失败返回 `None`。

- [ ] **Step 4: 首次启动写名字**

`Settings::default()` 不再用 `COMPUTERNAME`：改为 `generate(lang, &device_id, local_ipv4().unwrap_or(Ipv4Addr::LOCALHOST))`。`device_id` 在 `ls-core` 里生成并持久化到 `settings.json`（本任务先加到 `Settings`）。

- [ ] **Step 5: 面板接线**

- `App` 增加 `peers: Vec<PeerRow>`（本任务仍用 `model::mock_devices()` 填充，阶段 3 换成真实广播）、`tab: Tab`。
- 60s 定时器（`Message::PeersRefresh`）重排一次设备表并清理 5min 未见的项；名字变化走增量更新，不整表替换。
- 星标 → `contacts.toggle(id)` 落盘 + 立即刷新当前 Tab。
- 名字就地编辑：`RenameSubmit(name)` 写 `settings.device_name` 并落盘；阶段 3 接到广播后立即推送一次 announce。

- [ ] **Step 6: 目检**

```powershell
cargo run -p ls-desktop
```
Expected: 首次启动名字形如「可爱南瓜-137」；点星标后设备出现在「已收藏」，重启仍在；把名字改成 30 个字符会被截断到 24 并提示；两个 Tab 空状态文案正确。

- [ ] **Step 7: 提交**

```bash
git add crates/ls-core crates/ls-desktop
git commit -m "feat(core): localized default names, contact favorites and two-tab panel"
```

**偏差记录（Task 9–13 实测）**

- Task 9：面板「最近」页名字就地编辑未做，改名统一走设置页输入框（回车触发 `RenameSubmit`，空值回退自动名）；设备表最多渲染 50 条，重名按 `device_id` 字典序追加 `-2/-3`，只影响显示。
- Task 10：托盘左键弹面板无法在本机自动化验证（合成的 `mouse_event` 不触发 tray-icon 的 Click），已人工点击确认可用；高 DPI 换算按「托盘物理像素 ÷ `App.scale`」实现。
- Task 12：阿语只做字符整形，不做整窗 RTL 镜像（设计阶段已认可）。
- Task 13：`device_id` 在进程内用 `OnceLock` 生成一次并写入 `settings.json`；`Settings::default()` 改用 `naming::generate`（语言取 `Lang::detect()`，IP 取 `local_ipv4()`，离线回退 `127.0.0.1`）；收藏落 `contacts.json`；面板每 60s 触发 `PeersRefresh`，按「在线 → 最近在线 → 名字」排序并清理 5 分钟未见的设备。

**缺陷修复记录（手工验收）**

- **Windows 透明窗不可用**：实测 DX12 / Vulkan / OpenGL 三个后端下，DWM 都把窗口当不透明处理（半透明洋红清屏最终像素 alpha 恒为 1）；DXGI 的 HWND 交换链只声明 `Opaque`。阶段 0 里「wgpu surface 带 alpha」的假设在 Windows 上不成立。
  - 回落方案：`platform::supports_window_alpha()` 在 Windows 返回 `false` → 桌宠/环形/面板改用实心底色（`theme::PANEL_SOLID`）+ Win32 `SetWindowRgn` 圆角裁剪；四角不再出现黑色方块，但失去「真透明浮在桌面上」的效果。
  - macOS / Linux 仍走透明窗 + 玻璃面板，不受影响。
- **托盘面板被屏幕底部截断**：新增纯函数 `panel::position_for(anchor, screen, panel, scale)`：物理坐标先除 `scale`，默认贴图标上方、上方放不下翻到下方，最后夹紧屏幕内 8px。单测 `tray_icon_at_bottom_right_keeps_panel_on_screen` / `physical_anchor_is_divided_by_scale` 覆盖。
- **点桌面面板不消失**：原逻辑要求先收到 `Focused` 才允许 `Unfocused` 关闭，而托盘弹出的窗口常常拿不到焦点事件。改为「打开满 250ms 后失焦即关」，`App` 记录 `panel_opened_at`，并在窗口真正创建后（`PanelOpened`）再 `gain_focus`。单测 `panel_dismisses_after_grace_even_without_focus_event`；实机验证：右键宠物开面板 → 点桌面 → 面板消失。

---

## 阶段 0–2 完成后的目录

```
crates/
  ls-proto/  src/lib.rs                     # 纯数据（阶段 3 填充）
  ls-core/   src/lib.rs, settings.rs, contacts.rs
             src/i18n/{mod,zh_hans,…,id}.rs      # 14 语言文案
             src/naming/{mod,words/*}.rs         # 默认名字词表与生成
  ls-web/    src/lib.rs, assets/index.html  # 手机端占位页
  ls-desktop/
    src/main.rs        # daemon 启动、透明背景、字体
    src/app.rs         # 状态机、消息、订阅
    src/theme.rs       # 玻璃 token 与样式
    src/tray.rs        # 6 项托盘 + 红点闪烁
    src/model.rs       # mock 设备（阶段 3 删除）
    src/logo.rs        # 三叉箭头栅格化（托盘 / 窗口图标）
    src/fonts.rs       # CJK 字体
    src/platform/      # windows / macos / linux 差异收口
    src/widgets/mod.rs # 头像 / 胶囊 / 开关 / 圆点
    src/windows/{mod,panel,preview}.rs
    src/windows/pet/{mod,art,motion}.rs   # 三款形象 + 动画
```

---

## 阶段 3–9 路线图

每个阶段开工前，先按本文件的格式单独产出一份 `docs/plans/YYYY-MM-DD-<phase>-plan.md`，再动代码。

| 阶段 | 交付物 | 关键决策 | 验收 |
| --- | --- | --- | --- |
| 3 · 发现 | `ls-proto` 的 `Announce` / `Device` 类型；`ls-core` 网段枚举 + UDP 广播；`settings.subnets` 默认全选私有网段 | 网卡枚举用 `network-interface`，广播用 `socket2`；组播不可用时退化 `/24` 广播地址 | 同一台机器起两个实例，10s 内互相出现在面板里；拔网线 30s 内变灰离线 |
| 4 · 传输 | TLS 服务端与客户端、`/api/v1/inbox/*`、`.part` 临时文件 + `rename` 转正、SHA-256 校验 | `rustls`（ring，避免 aws-lc-rs 的 cmake 依赖）+ `rcgen` 自签；协议层不做压缩与断点续传 | 传一个 200MB 文件与一个含 10 个文件的文件夹，两端 SHA-256 全部一致；中断后重发成功 |
| 5 · 信任 | `trust.json`、TOFU 指纹固定、右下角接收卡片窗、托盘红点、60s 超时拒绝 | 卡片窗 `skip_taskbar + AlwaysOnTop`，10s 自动收起但请求保留在面板 | 未信任发送方弹卡片；勾「信任」后同设备再次发送静默接收；指纹变化立刻撤销信任并提示 |
| 6 · 聊天与焚毁 | 聊天窗、`conversations/<peer_id>.jsonl`、已读回执、按 `read_at + burn_ttl` 清理 | 已读回执由「消息进入可视区」触发；双方各用本地时钟起算，不做时钟同步；删除走回收站 | 开 5 分钟档，B 打开聊天窗后 5 分钟两端同时消失；B 全程不看则 1 小时后仍在 |
| 7 · 手机端 | `ls-web` 真实三屏页面、`/m` 路由、面板二维码换成真码（iced `qr_code` 特性） | H5 无构建、单文件内联 CSS/JS；退出页面即断开会话，不留缓存 | 安卓与 iOS 各扫码一次，完成「手机发文件给电脑」与「电脑发文字给手机」 |
| 8 · 宠物拖拽发送 | `FileHovered` 展开环形、拖到头像松手直发 | **`window::Event::FileDropped` 不带坐标**：落点判定必须用 Win32 `GetCursorPos`（`windows-sys` 已有传递依赖）取全局光标，再和环形布局做命中测试 | 从资源管理器拖文件到某个头像松手 → 立即发送；拖到空白处松手 → 收起环形不发 |
| 9 · 打磨 | 设置页补全（接收目录、网段勾选、已信任设备）、开机自启（注册表 `Run`）、单实例（命名互斥量）、文件日志 | 单实例用 `CreateMutexW` + `GetLastError == ERROR_ALREADY_EXISTS`；日志落 `%APPDATA%\轻传\logs\`，只留最近 7 天 | 通读全部界面文案无技术黑话；双击 exe 第二次只唤起面板不启新进程；重启后设置与宠物位置全部保留 |

## 风险与对策（本阶段相关）

| 风险 | 对策 |
| --- | --- |
| wgpu 在老显卡/虚拟机上初始化失败 → 白窗或崩溃 | Task 6 目检时在虚拟机跑一次；失败则加启动探测，降级为「无宠物 + 不透明面板」，并在托盘提示「当前显卡不支持透明窗口」 |
| 零窗口 daemon 事件循环不跑托盘轮询 | Task 2 Step 5 明确验证；不成立则宠物业提前到 Boot 打开 |
| `window::Position::Specific` 是逻辑像素 | Task 10 用 `App.scale` 换算并做 125% 缩放验收 |
| 面板失焦即关，误伤文件选择框 | 阶段 9 引入选择框时，改为「对话框打开期间暂停自动收起」，本阶段不做 |
| 透明窗圆角出现黑角 | 窗口 `transparent: true` + daemon `.style` 背景透明 + 视图自绘圆角，三者缺一不可，Task 5 目检会暴露 |

## 缺陷修复记录（2026-12-03，实测驱动）

| 反馈 | 根因 | 处理 | 验证 |
| --- | --- | --- | --- |
| 宠物有正方形黑色背景 | Windows 的 DXGI 交换链不向 DWM 透传逐像素 alpha，iced 窗口只能是不透明方窗；实心底 + 圆角裁剪仍是「深色卡片」 | 桌宠改走 Win32 **分层窗口**（`platform/overlay`）：独立线程 + `WS_EX_LAYERED|TOOLWINDOW|TOPMOST|NOACTIVATE`，每 16ms 用 tiny-skia 把三款宠物与环形头像软件光栅化为 premultiplied BGRA，`UpdateLayeredWindow` 交给 DWM 合成 | 截图：宠物四角直接露出桌面图标；单测 `pet_corners_are_transparent` / `pixels_are_premultiplied` / `ring_corners_are_transparent` |
| 托盘浮窗上对齐图标、底部看不到 | 托盘坐标是物理像素，被 `scale` 除了两次；且夹紧用的是 iced 的逻辑屏幕尺寸（无窗口时是 1920×1080 默认值） | 坐标只换算一次；定位改为 `panel::place(anchor, monitor_work_area, panel, scale)`：在**显示器工作区**（物理像素，已扣任务栏）内摆放，上方放不下翻到下方，最后整体夹紧 | 单测 4 条（右下角托盘、贴图标上方、顶部任务栏翻转、1.5 倍 DPI）；实测锚点 (2400,1415) → 面板 (2250,1012) 300×380，底边 1392 < 任务栏 1400 |
| 点桌面浮窗不隐藏 | 托盘弹出的窗口常常拿不到焦点，收不到 `Unfocused`，失焦即关形同虚设 | Windows 增加确定性判定：面板打开 250ms 后，用 `GetAsyncKeyState`+`GetCursorPos` 轮询「左键刚按下且光标在面板矩形外」即关；`Unfocused` 保留 | 实测：点桌面后 300×380 面板消失，宠物保留 |
| 环形展开时宠物跳位 | 分层窗口改尺寸只改右下角，左上角没动 | `tick` 里按 `(新边长-旧边长)/2` 反推左上角，宠物本体中心保持不动 | 实测：展开前后窗口中心都是 (1602,986) |

分层窗口里没有 iced 的文字栈，环形头像的首字符用 swash + 系统字体（微软雅黑）软件光栅化，读不到字体时只画底盘。
透明像素给窗口加 `WS_EX_TRANSPARENT` 让点击落到桌面；有键按着时不再改该样式，避免按下与抬起落到不同窗口。
