# 桌面消息气泡与联系人面板重做 + 发现可靠性 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把桌宠气泡改成窄云朵单行文本，面板改为「消息/联系人」双 tab 且联系人视图可控可筛，并让 UDP 发现按真实网卡定向广播。

**Architecture:** 继续用 NSH 反应式 UI + tiny-skia 软件光栅化。纯函数承担消息汇总、联系人排序、广播地址计算并配单测；`panel.rs` 按职责拆出消息页与联系人页；发现层复用 `naming` 的网卡过滤规则。

**Tech Stack:** Rust 2021/2024 workspace · NSH 0.8 · tiny-skia 0.11 · if-addrs 0.15 · serde_json

**Spec:** `docs/superpowers/specs/2026-12-06-panel-and-discovery-design.md`

## Global Constraints

- 界面文案走 `ls_core::i18n::Tr`，新增字段必须补齐 17 个语言文件。
- 颜色、圆角、间距取自 `theme.rs`。
- 逻辑尺寸：气泡宽 ≤150px；面板 300×380。
- 广播端口 53316、间隔 2s、离线判定 7s 不变。
- 每个纯函数先写失败测试再实现。

## Review Focus

- 长昵称 + 长文本的气泡是否只显示一行并省略 → `bubble_text` 单测断言宽度预算与末尾 `…`。
- 消息列表是否重复显示同一条收件 → `recent_messages` 单测断言长度与顺序。
- 联系人排序是否让离线收藏压过在线未联系 → `sort_contacts` 单测覆盖四象限。
- 过滤框输入是否影响消息 tab → 单测 `filter_contacts` 纯函数只按名字/收藏过滤。
- macOS 虚拟网卡/VPN 是否成为广播目标 → `announce_targets` 单测排除 `utun/awdl/127/169.254/198.18`。
- 设置入口是否因替换 tab 而丢失 → 实机截图确认 header 齿轮可进设置页。

---

### Task 1: i18n 新字段

**Files:** Modify `crates/ls-core/src/i18n/mod.rs` 与 17 个 `crates/ls-core/src/i18n/*.rs`（mod.rs 自身除外）

**Interfaces:**
- Produces: `Tr.tab_messages`, `Tr.tab_contacts`, `Tr.filter_hint`, `Tr.empty_messages`

- [ ] **Step 1:** 在 `tr_fields!` 增加四个字段；运行 `cargo check -p ls-core`，预期因 17 个语言文件缺字段而失败。
- [ ] **Step 2:** 每个语言文件补四个字段，中文为「消息」「联系人」「过滤联系人…」「还没有消息」；英文等按语义翻译。
- [ ] **Step 3:** `cargo test -p ls-core i18n::tests` 通过。
- [ ] **Step 4:** 提交变更。

### Task 2: 云朵气泡单行文本与命中区域

**Files:** Modify `crates/ls-app/src/platform/overlay/paint.rs`

**Interfaces:**
- Consumes: `Bubble { title, body }`
- Produces: `bubble_text(&Bubble) -> String`; `bubble_bounds() -> (f32, f32, f32, f32)`; `draw_bubble`; `bubble_hit`

- [ ] **Step 1:** 写失败测试：长昵称+长文本生成单行、宽度预算 ≤150、以 `…` 结尾；点云朵中心命中、点尾端外不命中。
- [ ] **Step 2:** 运行 `cargo test -p ls-app platform::overlay::paint::tests::bubble`，确认因函数缺失失败。
- [ ] **Step 3:** 实现 `bubble_text`（复用 `panel::ellipsize_by` 宽度模型），云朵尺寸约 150×44 + 尾巴；`draw_bubble` 用云朵路径替换圆角矩形，单行 `text::line`；`bubble_hit` 同步。
- [ ] **Step 4:** `cargo test -p ls-app platform::overlay::paint::tests::bubble` 通过。
- [ ] **Step 5:** 提交。

### Task 3: 状态层消息与联系人纯函数

**Files:** Modify `crates/ls-app/src/state.rs`

**Interfaces:**
- Consumes: `history: HashMap<String, Vec<ChatLine>>`, `received`, `peers`, `favorites`
- Produces: `Tab::{Messages, Contacts}`; `ContactLayout::{Grid, List}`; signals `contact_layout/only_favorites/contact_filter`; `recent_messages(&self) -> Vec<MessageRow>`; `sort_contacts(&self, Vec<Device>) -> Vec<Device>`; `resolve_name(&self, id: &str) -> String`

- [ ] **Step 1:** 写失败测试：`recent_messages` 按 `at` 倒序且不重复；`sort_contacts` 排序键 `(在线, 已收藏, 有消息, 最后消息时间, 名字)`；`filter_contacts` 默认全部、勾选仅收藏、输入过滤。
- [ ] **Step 2:** 运行 `cargo test -p ls-app state::tests`，确认失败。
- [ ] **Step 3:** 实现纯函数与信号；`Tab` 改为 `Messages | Contacts`；`resolve_name` 依次查 peers/favorites/`phone`。
- [ ] **Step 4:** `cargo test -p ls-app state::tests` 通过。
- [ ] **Step 5:** 提交。

### Task 4: 面板双 tab 与联系人控制栏

**Files:** Modify `crates/ls-app/src/panel.rs`; Create `crates/ls-app/src/panel/messages.rs`, `crates/ls-app/src/panel/contacts.rs`, `crates/ls-app/src/panel/mod.rs`（如需要保持模块路径）

**Interfaces:**
- Consumes: Task 1/3 的字段与信号；`theme`、`widgets`、`icons`
- Produces: `panel::content()` 不变；header 的齿轮按钮进入 `Page::Setup`；`pages()` 只渲染两个 tab。

- [ ] **Step 1:** 删除 `received()` 与其调用；把 `pages()` 的「最近/设置」换成「🕰 消息/联系人」，header 增加 `Icon::Settings` 按钮指向设置页。
- [ ] **Step 2:** 新建 `panel/messages.rs`：`fn view(s: &Rc<State>, dark: bool) -> AnyElement`，平铺 `recent_messages()`，每行单行 `{昵称}:{消息}` + 时间，点击 `open_chat(id)`。
- [ ] **Step 3:** 新建 `panel/contacts.rs`：`fn view(s: &Rc<State>, t: &'static Tr, dark: bool) -> AnyElement`，首行控制栏 = 布局切换按钮（复用 `Icon::Qr` 作 grid，新增 `Icon::List`）、仅收藏 checkbox（自绘）、`input()` 过滤框；下方按 `sort_contacts` 渲染 grid/list。
- [ ] **Step 4:** `cargo check -p ls-app` 与 `cargo test -p ls-app` 通过；实机截图确认三处：无「最近收到」、两个 tab 可切换、控制栏可见。
- [ ] **Step 5:** 提交。

### Task 5: 发现层定向广播

**Files:** Modify `crates/ls-core/src/naming/mod.rs`、`crates/ls-core/src/discovery.rs`

**Interfaces:**
- Consumes: `if_addrs::get_if_addrs()`
- Produces: `pub(crate) is_virtual_interface`, `pub(crate) is_lan_candidate`; `directed_broadcast(ip, mask) -> Ipv4Addr`; `announce_targets(interfaces, port) -> Vec<SocketAddr>`

- [ ] **Step 1:** 写失败测试：`directed_broadcast(192.168.1.42, 255.255.255.0) == 192.168.1.255`；`announce_targets` 排除 `utun/awdl/127/169.254/198.18`，无合格网卡时返回单个 `255.255.255.255`。
- [ ] **Step 2:** 运行 `cargo test -p ls-core discovery::tests`，确认失败。
- [ ] **Step 3:** 把 `naming` 两个过滤函数改为 `pub(crate)`；实现 `directed_broadcast`/`announce_targets`；`bind()` 增 `set_reuse_port(true)`；`run()` 枚举网卡生成目标，逐目标发 announce/bye，失败记 `debug!`。
- [ ] **Step 4:** `cargo test -p ls-core` 通过。
- [ ] **Step 5:** 提交。

### Task 6: 全量验证

- [ ] **Step 1:** `cargo check --workspace` 与 `cargo test --workspace` 全绿。
- [ ] **Step 2:** macOS 实机启动，截图验证气泡/双 tab/控制栏；日志确认发现发送目标。
- [ ] **Step 3:** 提交最终变更。
