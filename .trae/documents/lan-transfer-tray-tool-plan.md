# 内网互传托盘工具 —— 实施方案（Rust + Iced 原生外壳）

## 1. 目标与范围

做一个跨端局域网互传工具：常驻系统托盘，点开即可看到同网段在线设备，支持发送文件 / 文件夹 / 剪贴板图片 / 文本消息；接收方需确认，或把某设备设为信任后自动接收；有新消息或待确认请求时，托盘图标像 QQ 一样闪烁提醒。

**V1（本次实现）范围 = 完整 MVP，仅桌面三端：Windows / macOS / Linux。**

- 设备自动发现（同网段，无需手动输 IP）+ 我的二维码用于快速配对
- 发送：多选文件、拖拽文件/文件夹（保留目录结构）、粘贴文本、粘贴剪贴板图片、发送队列（可重试、可取消、跨重启保留）
- 接收：待确认弹窗、信任后自动接收、接收目录可配置、进度展示、文本消息收件箱
- 托盘：左键打开面板、右键菜单、未读时图标闪烁 + 系统通知
- 文案面向普通用户，中文为默认语言，内置英文

**V1 不做（明确排除）**：移动端 App、断点续传、局域网外穿透、账号体系、开机自启、自动更新。

## 2. 已确认决策

| 决策点 | 结论 |
| --- | --- |
| 桌面 UI 技术栈 | **Iced**（MIT 许可，纯 Rust 原生渲染，无 WebView）；**不使用 Slint**（GPLv3/商业双授权，闭源商用需付费） |
| 渲染后端 | Iced `tiny-skia`（CPU 渲染，体积更小、老机器/虚拟机兼容性更好），性能不足可切 `wgpu` |
| 中文字体 | 内置 **GB2312 常用字子集字体**（约 2–3MB，`scripts/subset-font.py` 生成）保证三端渲染一致；启动时再注册系统 CJK 字体作为生僻字兜底 |
| 移动端路线 | V1 不做。**不使用 Tauri**；Iced 无官方移动端后端，故 V2 采用「原生外壳（Kotlin Compose / SwiftUI）+ `uniffi` 绑定复用 `ls-core`」。因此 V1 必须把网络/协议全部放在与 UI 无关的 crate 里 |
| 首版范围 | 一次性完整 MVP（上文全部功能） |
| 信任主体 | **设备指纹**（持久 `device_id` + TLS 证书 SHA-256 指纹），IP 仅用于界面展示 |
| 发送能力 | 文件 + 文件夹 + 剪贴板图片 + 文本，并带发送队列（自动重试、后台进行） |
| 二维码角色 | V1 为「展示方」：显示含 IP/端口/指纹/邀请码的二维码与可复制链接，也支持粘贴邀请链接手动加设备；摄像头扫码属于 V2 移动端能力 |

## 3. 技术选型

| 领域 | 选择 | 理由 / 注意点 |
| --- | --- | --- |
| UI | `iced`（`default-features = false`，features: `tiny-skia`, `tokio`, `image`, `svg`, `qr_code`, `advanced`） | Elm 式 `Message/update/view`；`qr_code` 是内置 widget |
| 异步 | `tokio`（由 iced 的 `tokio` feature 托管运行时） | 内核任务全部跑在 tokio 上，UI 不阻塞 |
| 接收服务 | `axum` + `axum-server`（rustls） | 流式上传、路由清晰 |
| 发送客户端 | `reqwest`（rustls，自定义证书校验做指纹固定） | 流式 body + 上传进度 |
| TLS 身份 | `rcgen` 自签证书 + `rustls` | 每设备一证书，指纹即身份；mTLS 让身份不可伪造 |
| 发现 | UDP 组播 `239.255.77.77:39271`（`socket2`）+ 单播回应 | 跨平台、无额外服务；不可用时退化 `/24` 广播 |
| 托盘 | `tray-icon` + `muda` | **与 Iced 同为主线程**：在 Iced 启动后由 Subscription 首次 tick 延迟创建，事件经 channel 回灌 `Message` |
| 通知 | `notify-rust` | 闪烁之外的补充提醒（Linux 托盘不闪时为主要提醒） |
| 剪贴板 | `iced` 自带文本剪贴板 + `arboard`（读图片） | 文本粘贴零额外代码 |
| 拖放 | Iced `window::Event::FileDropped(PathBuf)` | 目录用 `walkdir` 展开，保留相对路径 |
| 深浅色 | `dark-light` | 跟随系统外观，设置页可强制 |
| 配置/持久化 | `serde` + `serde_json` + `directories`，临时文件 + rename 原子写 | 零数据库依赖 |
| 单实例 | `single-instance` | 二次启动聚焦已有窗口并退出 |
| 日志 | `tracing` + `tracing-subscriber`（滚动到配置目录） | 便于用户反馈问题 |

## 4. 目录结构

```
e:\codes\local_sender\
├── Cargo.toml                     # workspace: members = ["crates/*"]，统一版本与 release profile
├── rust-toolchain.toml
├── README.md                      # 构建/运行/打包（简短）
├── .gitignore
├── crates/
│   ├── ls-proto/                  # 纯协议层：模型 + 报文 + 常量，无 IO/UI 依赖（V2 FFI 复用起点）
│   │   ├── Cargo.toml
│   │   └── src/{lib.rs, model.rs, api.rs, discovery.rs, constants.rs}
│   ├── ls-core/                   # 内核：发现、TLS、服务端、客户端、信任、队列、存储、事件
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs             # Core 门面：start()/stop()/send_items()/respond()/events()
│   │       ├── identity.rs        # 证书生成/加载、device_id、指纹
│   │       ├── tls.rs             # rustls 服务端/客户端配置、指纹固定校验器
│   │       ├── discovery.rs       # 组播收发、在线表、过期清理、bye
│   │       ├── server.rs          # axum 路由、待确认请求 oneshot 挂起、流式落盘
│   │       ├── client.rs          # request / PUT 文件 / 进度回调
│   │       ├── queue.rs           # 发送队列状态机、重试、持久化
│   │       ├── trust.rs           # 信任表（按 device_id）
│   │       ├── store.rs           # settings/history/queue 文件读写
│   │       ├── inbox.rs           # 接收目录布局、临时文件、完成后重命名
│   │       ├── paths.rs           # 平台目录（trait 注入，方便移动端替换）
│   │       └── events.rs          # CoreEvent 定义
│   └── ls-desktop/                # Iced 应用 + 托盘 + 平台集成
│       ├── Cargo.toml
│       ├── assets/fonts/{NotoSansSC-Subset.ttf}
│       ├── assets/i18n/{zh-CN.json, en.json}
│       ├── assets/icons/{tray.png, tray-alert.png, app.png, app.ico, app.icns}
│       └── src/
│           ├── main.rs            # 单实例、日志、窗口 Settings、字体注册、启动
│           ├── app.rs             # App 状态、Message 枚举、update()、view() 路由
│           ├── tray.rs            # 托盘延迟创建、菜单、点击、闪烁切换
│           ├── bridge.rs          # Subscription：CoreEvent → Message，命令下发
│           ├── qr.rs              # 邀请链接拼接 + 二维码数据
│           ├── notify.rs          # 系统通知
│           ├── theme.rs           # 颜色/间距/字号 token + 深浅色
│           ├── i18n.rs            # 极简 JSON 词典 + 取词函数（避免引入额外框架）
│           └── ui/{devices.rs, composer.rs, queue.rs, inbox.rs, settings.rs, dialogs.rs, widgets.rs}
├── scripts/{build-windows.ps1, build-macos.sh, build-linux.sh, subset-font.py}
└── .trae/documents/lan-transfer-tray-tool-plan.md
```

分层铁律：`ls-desktop` 只依赖 `ls-core` 公开门面；`ls-core` 不出现 iced / 托盘 / 硬编码用户目录 → V2 移动端可直接用 `uniffi` 生成 Kotlin/Swift 绑定。

## 5. 协议设计

### 5.1 发现（UDP 组播 239.255.77.77:39271）

每 5s 广播一次，收到后单播回一次（新设备 1s 内可见），30s 未更新视为离线：

```json
{ "v": 1, "type": "announce", "device_id": "uuid-v4", "name": "晓伟的 MacBook",
  "platform": "macos", "port": 39281, "fingerprint": "<证书SHA256 hex>", "accepting": true }
```

退出时发 `{"v":1,"type":"bye","device_id":"..."}`。组播不可用时退化为向 `/24` 广播地址发送同样的包。

### 5.2 HTTP API（HTTPS + mTLS，端口默认 39281，占用则换随机端口并广播实际值）

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| GET | `/api/v1/info` | 本机身份（id/name/platform/version/fingerprint） |
| POST | `/api/v1/inbox/request` | 发起传输，服务端可挂起等待用户确认 |
| PUT | `/api/v1/inbox/{session}/items/{item}` | 流式上传单个文件（`X-Content-Sha256`） |
| POST | `/api/v1/inbox/{session}/finish` | 结束会话，临时文件转正 |

请求体：

```json
{ "session": "uuid", "sender": { "device_id": "...", "name": "...", "platform": "android" },
  "items": [
    { "id": "i1", "kind": "file", "name": "report.pdf", "rel_path": "report.pdf", "size": 1823423, "sha256": "..." },
    { "id": "i2", "kind": "text", "text": "会议室改到 3 楼" }
  ],
  "total_size": 1823423 }
```

响应 `200 {"accept": true}` / `{"accept": false, "reason": "declined"}`；待确认超时(60s)、拒绝、忙三类都带可读原因，发送端据此给出人话提示。

### 5.3 关键流程

**接收**：`POST /inbox/request` → 按 `sender.device_id` 查信任表
- 命中且证书指纹一致 → 自动接受 → 文本进收件箱、文件落盘，仅发一条「已自动接收」通知
- 未命中 / 指纹变更 → `CoreEvent::IncomingRequest` → 弹窗（发送方名称、IP、文件数、总大小）→「接收 / 拒绝」+ 勾选「信任此设备，以后自动接收」→ oneshot 唤醒挂起请求；窗口隐藏时先弹窗并闪烁托盘；60s 无人处理按拒绝
- 落盘路径 `<接收目录>/<设备名>/<日期>/…`，先写 `.part`，校验大小与 SHA-256 后 rename

**发送**：入队 → 按目标设备串行执行 `request → PUT(逐文件带进度) → finish` → 失败退避重试 3 次（2s/5s/15s）后标记失败可手动重试；成功后进度 100%。队列持久化 `queue.json`，重启续传。

**安全**：mTLS（双向自签证书，服务端记录客户端指纹但不强制信任）+ 客户端固定服务端指纹（来自 announce，TOFU）。指纹与信任记录不一致立即撤销信任并重新询问，防同网段伪装。

## 6. 数据模型（`ls-proto`）

```rust
pub struct Device { pub id: String, pub name: String, pub platform: Platform,
                    pub ip: IpAddr, pub port: u16, pub fingerprint: String,
                    pub trusted: bool, pub accepting: bool, pub last_seen: SystemTime }

pub enum ItemKind { File, Text }
pub struct TransferItem { pub id: String, pub kind: ItemKind, pub name: String,
                          pub rel_path: Option<String>, pub size: u64, pub sha256: Option<String>,
                          pub text: Option<String> }
```

`ls-core` 事件（UI 消费，`bridge.rs` 转成 `Message`）：

```rust
pub enum CoreEvent {
    DevicesChanged(Vec<Device>),
    IncomingRequest { session: String, sender: Device, items: Vec<TransferItem>, total: u64, summary: String },
    IncomingFinished { session: String, saved_paths: Vec<PathBuf>, text: Option<String> },
    OutgoingProgress { item: String, sent: u64, total: u64 },
    OutgoingState { item: String, state: QueueState, error: Option<String> },
    MessageReceived { sender_name: String, text: String },
    UnreadChanged { count: u32 },
    Error { summary: String },
}
```

## 7. 界面与 Iced 集成要点

主窗口 480×680（可缩放，最小 380×520），单列卡片式，跟随系统深浅色：

1. 顶栏：本机头像 + 名称（点击改名）、「我的二维码」、设置
2. 「附近设备」横滑卡片：名称 + 平台图标 + 「信任」小标；空态「正在寻找同一 Wi-Fi 下的设备…」+「手动添加」
3. 拖放区：`把文件或文件夹拖到这里`；按钮「选择文件」「粘贴文本」；选中设备后按钮变「发送给 晓伟的 MacBook」
4. 待发送队列：文件名 + 大小 + `progress_bar` + 取消/重试，可折叠
5. 收件箱：最近记录（文本可一键复制，文件可「打开所在文件夹」）

对话框（接收确认 / 二维码 / 设置）不做多窗口，用 `stack` 叠加居中遮罩层，状态机 `Option<Dialog>`，避免平台窗口焦点差异。

**托盘与 Iced 的接线（关键设计）**
- Iced 的 `update()`/Subscription 回调都跑在主线程，而 `tray-icon` 要求 Windows/macOS 在主线程创建 → 在 `Subscription::run` 的 `State` 初始化里一次性创建托盘（此时 Iced 事件循环已启动，macOS 的 `NSApplication` 已就绪），结果存入 `OnceLock`
- 托盘点击/菜单事件写入 `crossbeam_channel`；`iced::time::every(200ms)` 的 Subscription 轮询取出并产生 `Message::Tray(TrayAction)`（左键 → 显示并聚焦窗口；右键菜单由 `muda` 原生弹出）
- 闪烁：`unread > 0` 时启用 `time::every(600ms)` 的 Subscription，交替 `set_icon(tray)` / `set_icon(tray_alert)`；`unread == 0` 时返回 `Subscription::none()` 停止
- 关闭窗口 = 隐藏到托盘：拦截 `window::Event::CloseRequested` 后用 `iced::window::set_mode(WindowMode::Hidden)`，托盘左键 `commands::window::change_mode`/`gain_focus` 恢复
- 拖放：`window::Event::FileDropped(path)` → 判断目录则 `walkdir` 展开；同时支持 `Ctrl+V` 粘贴文本与图片
- 二维码：用 Iced 内置 `qr_code` widget 直接绘制（不生成位图文件）

**文案示例**：不说「会话/握手/传输协议」，而说「正在接收 3 个文件」「对方拒绝了这次发送」「已保存到 下载/轻传」。

## 8. 平台差异与处理

| 项 | Windows | macOS | Linux |
| --- | --- | --- | --- |
| 托盘 | `Shell_NotifyIcon`；双击打开面板 | 托盘延迟创建（见上）；`.app` 内 `LSUIElement=true` 隐藏 Dock | AppIndicator（需 `libayatana-appindicator3`）；创建失败则直接显示主窗口并在设置页提示 |
| 无控制台 | `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` | — | — |
| 闪烁 | 换图标 | 换图标（状态栏） | 图标可能不刷新 → 系统通知兜底 |
| 防火墙 | 首启提示允许私有网络 | 系统弹窗允许传入连接 | 提示放行 39281/tcp、39271/udp |
| 配置目录 | `%APPDATA%\local-sender` | `~/Library/Application Support/local-sender` | `~/.local/share/local-sender` |

## 9. 打包

- Windows：`scripts/build-windows.ps1` → release exe + 图标 + 说明，打 zip；静态链接 MSVC CRT
- macOS：`cargo-bundle` 生成 `.app`（Info.plist：`LSUIElement`、文件类型声明），`scripts/build-macos.sh`
- Linux：`scripts/build-linux.sh` → tar.gz；可选 AppImage
- 体积/内存目标：单文件 10–20MB（`tiny-skia` 后端），空闲内存 < 80MB

## 10. 实施步骤

**阶段 0｜环境（先决条件）**
本机当前**没有 Rust 工具链**。需安装 `rustup`（stable，含 cargo）与 Windows 的 MSVC Build Tools；Linux/macOS 需对应构建机。
验收：`cargo --version` 可用并能编译运行。

**阶段 1｜技术验证 spike（先做，降低 UI 风险）**
1. Iced 空窗口 + 内置中文字体，确认中文、标点、Emoji 缺失时表现；
2. `tray-icon` 在 Subscription 首次 tick 中延迟创建，Windows/macOS 菜单与点击回调可用，图标可运行时替换（闪烁验证）；
3. 拖入文件与文件夹（含子目录）能拿到路径；
4. `qr_code` widget 渲染与窗口隐藏/恢复（`WindowMode::Hidden` → 显示并聚焦）。
验收：Windows 上四项全部跑通；macOS/Linux 至少确认创建托盘不 panic 或记录明确降级方案（直接显示窗口 + 通知）。

**阶段 2｜骨架**
workspace + 三个 crate + `.gitignore` + `rust-toolchain.toml` + release profile（`lto=true`、`strip=true`、`codegen-units=1`）；空窗口可运行。
验收：`cargo run -p ls-desktop` 出窗口；`cargo test`、`cargo clippy -- -D warnings` 干净。

**阶段 3｜协议层 `ls-proto`**
模型、报文、发现包、常量、错误类型；serde 往返与 `v` 字段兼容单测。
验收：`cargo test -p ls-proto` 全绿。

**阶段 4｜内核 `ls-core`**
identity → tls → store → trust → discovery → server（`/info`、`/inbox` 全套 + oneshot 挂起）→ client → queue → inbox → `Core` 门面与事件流。
验收：`127.0.0.1` 起两个 Core（关组播、手动注入对端），集成测试覆盖：
① 文本直发并进收件箱 ② 多文件发送 + SHA-256 一致 ③ 未信任时接受 / 拒绝 / 超时三条路径 ④ 信任后自动接收 ⑤ 指纹变更撤销信任 ⑥ 失败重试后成功。

**阶段 5｜UI 与托盘 `ls-desktop`**
`theme.rs`/`i18n.rs`/`widgets.rs` → `app.rs` 状态与 `update` → 设备列表与发送 → 拖放与剪贴板 → 队列页 → 收件箱 → 二维码 → 接收确认弹层 → 设置页 → 托盘 + 闪烁 + 通知 → 单实例 + 隐藏到托盘。
验收：Windows 双实例（不同端口）全链路；含子目录的文件夹发送后对端结构一致；未读时图标闪烁、打开后停止。

**阶段 6｜打磨**
i18n 词典齐全、所有错误转人话、空态、隐藏到托盘的提示（首次关闭弹一次气泡「我已缩到托盘，点图标即可打开」）、深浅色、日志滚动、接收目录不存在自动创建。
验收：通读界面无技术黑话；断网/对端退出提示可理解。

**阶段 7｜打包与验证**
三平台脚本 + README；Windows 实测体积与内存；macOS/Linux 记录构建依赖与已知限制。
验收：见第 12 节。

## 11. 风险与对策

| 风险 | 对策 |
| --- | --- |
| Iced 与 `tray-icon` 事件循环冲突（macOS 必须主线程、Windows 需消息泵） | 阶段 1 spike 先验证「Iced 启动后由 Subscription 延迟创建 + 主线程调用」路线；失败则降级为「独立托盘线程 + 无窗口图标菜单」或 Linux 走 `ksni`，并保留窗口内兜底入口 |
| Iced 中文字体缺失导致方块字 | 内置 GB2312 子集字体为默认字体（`default_font`），另注册系统 CJK 字体兜底；阶段 1 必须实测三端 |
| Linux 托盘兼容性差（GNOME 默认无托盘扩展） | AppIndicator + 系统通知兜底 + 设置页提示；创建失败自动显示主窗口 |
| 组播被交换机/防火墙拦截 | 退化 `/24` 广播 + 手动添加（二维码链接/IP 输入） |
| 「指纹固定」与「信任」概念混淆 | 代码区分 `verify_peer`（TOFU 固定）与 `trusted`（自动接收），UI 只暴露「信任」 |
| 大文件内存占用 | 全程流式（`tokio::fs` + 64KB 缓冲 + 边传边算 SHA-256），禁止整文件读入内存 |
| Iced 版本 API 变动（0.13 → 更高） | 实施时锁定精确版本；只使用稳定公开 API，不用 `advanced` 私有细节 |
| 体积超标 | `tiny-skia` + `default-features=false` + LTO/strip；实测超 25MB 再裁剪 `svg`/`image` 特性 |

## 12. 验证清单

- [ ] `cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test --workspace` 全绿
- [ ] 两机（或本机两实例）10s 内互相出现在「附近设备」
- [ ] 未信任：触发确认弹窗，接受后文件到接收目录且 SHA-256 一致；拒绝后发送端显示「对方拒绝了这次发送」
- [ ] 勾选信任后第二次发送无需确认，仅一条通知
- [ ] 文本消息双向可达、可复制；剪贴板图片可粘贴发送并落盘
- [ ] 文件夹（含子目录）发送后对端结构一致
- [ ] 拖拽/多选/队列重试/取消均生效；断网自动重试 3 次后提示失败
- [ ] 未读时托盘闪烁，打开后停止；系统通知出现一次
- [ ] 二维码显示与链接复制、粘贴链接加设备均可用
- [ ] 关闭窗口后进程驻留托盘，菜单可用，退出后端口释放
- [ ] 中文字体无方块字；深浅色切换正常
- [ ] release 体积与空闲内存达标（< 20MB / < 80MB）

## 13. V2 移动端预留（本次不实现，仅约束 V1 设计）

- `ls-core` / `ls-proto` 保持 UI 与平台路径无关（`paths.rs` 用 trait 注入），可被 `uniffi` 直接包装
- 移动端 = 原生外壳（Kotlin Compose / SwiftUI）+ `uniffi` 生成的绑定调用 `ls-core`，不引入 Tauri / WebView
- 协议 `platform` 已含 `android` / `ios`；邀请链接固定 `localsend://pair?v=1&ip=..&port=..&fp=..&code=..`
- 二维码生成与解析分离：展示在 `ls-desktop`/移动端各自实现，解析与校验在 `ls-proto`，移动端只需接摄像头
