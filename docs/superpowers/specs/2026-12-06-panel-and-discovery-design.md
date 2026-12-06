# 桌宠气泡与联系人面板重做 + 发现可靠性 设计

- 日期：2026-12-06
- 状态：用户已口头批准（"可行"）
- 范围：消息气泡、面板页签与联系人视图、UDP 发现可靠性

## 意图与原因

用户反馈 macOS 上桌宠头顶消息气泡样式难看；"最近收到"板块冗余；联系人窗只展示联系人、用途太窄。同时 macOS 实例无法发现 Windows 设备，而 Windows 能发现 macOS，说明发现链路在 macOS 上不可靠。

## 目标

1. 头顶气泡改为云朵形、单行 `{昵称}:{消息}`、逻辑宽 ≤150px、超出省略号。
2. 删除面板中的"最近收到"整块。
3. 面板联系人窗重做为两个 tab：
   - `🕰 消息`：全部消息按时间倒序平铺，点击行打开对应会话。
   - `联系人`：首行控制栏 = 布局切换（grid/list）+ "仅收藏"复选框（默认不勾）+ 本地过滤输入框；排序按 在线 → 已收藏 → 最近联系 → 离线 → 名字。
4. 广播发现按真实网卡发定向广播，补 `SO_REUSEPORT`，记录发送错误。

## 非目标

- 不改包格式、端口、协议版本。
- 不实现单播状态推送或 IP 段扫描（效率分析结论：广播用于发现最优，扫描未知 IP 太贵；单播推送留作后续）。
- 不迁移历史消息到磁盘；会话记录仍只在内存。

## 约束

- 继续用 NSH + tiny-skia，不引入新 UI 框架。
- 文案走 `ls_core::i18n::Tr`；新增字段必须补齐 17 个语言文件。
- 颜色、圆角、间距取自 `theme.rs`。
- 排序/筛选/气泡裁剪写成纯函数并配单测；TDD：先红后绿。
- 单个 `.rs` 文件尽量保持职责单一；`panel.rs` 已超 1000 行，本轮拆出联系人视图和消息视图。

## 方案与取舍

**方案 A（采用）**：沿用现有栈。气泡用 tiny-skia 画云朵路径 + 已有 `text::line` 省略；面板拆出 `panel/messages.rs`、`panel/contacts.rs`；状态排序/筛选/消息汇总放 `state.rs` 纯函数；发现层枚举 `if_addrs` 得到真实网卡，按 `ip | !mask` 算定向广播，同时保留 `255.255.255.255` 作为兜底。
- 优点：改动局部、可测、无新依赖（除已引入的 `if-addrs`）、保留现有视觉语言。
- 代价：气泡是软件光栅化的单线图元，不如原生视图灵活；但当前需要透明穿透，原生 NSH 窗口给不了。

**方案 B（不采用）**：把气泡改成 NSH 窗口内的 canvas 文本。NSH 浮窗拿不到逐像素 alpha 与点击穿透，Mac 上会出现方块背景，且要重写云朵绘制，得不偿失。

**方案 C（不采用）**：已知联系人单播 + 定时扫 IP。发现新设备延迟高、探测量 O(254×主机数)，且 DHCP/重装会留下失效地址；只适合作为后续补充，不替代广播。

## 实现要点

- `overlay/paint.rs`：`Bubble` 仍含 `title/body`；新增 `bubble_text(&Bubble) -> String` 生成单行文本；`draw_bubble` 画约 150×44 的云朵与尾巴，`bubble_hit` 同步；`text::line` 已有省略号逻辑。
- `state.rs`：新增 `recent_messages()`（跨 `history` + `received` 按 `at` 倒序）、`sort_contacts()`（在线/收藏/最近联系优先级）、`last_contact_at()`；新增信号 `contact_layout`、`only_favorites`、`contact_filter`，`Tab` 改为 `Messages | Contacts`。
- `panel.rs` 删收到块与旧 `grid/tab_button`，`pages()` 切换 `Page::People` 下的两个 tab；新文件承担消息列表与联系人列表渲染。
- `i18n`：新增 `tab_messages`、`tab_contacts`、`filter_hint` 等字段并补齐 17 种语言；中文按用户原文写"消息"/"联系人"。
- `discovery.rs`：新增纯函数 `directed_broadcast(ip, mask)`、`announce_targets(interfaces, port)`；`bind()` 加 `set_reuse_port(true)`；`run()` 对每个目标发 announce/bye；`send_to` 失败写 `debug!` 日志。

## Builder check 决定（无需再问）
1. `recent_messages()` 只从 `history` 取全量消息；`received` 只提供手机来源的显示名与"手机"占位，不重复生成消息行。`refresh_inbox()` 已经把每条收件写入 `history`，直接 flatten 会重复。
2. 设置页保留可达性：把顶部 `pages()` 彻底换成「消息 / 联系人」两个 tab，设置入口移到 header 里的齿轮图标（QR 图标旁边）。扫码仍走 header 的二维码图标。
3. 消息行带 `id/name/text/at`；`open_chat(id)` 的联系人解析同时查 `peers`、`favorites`，`phone` 用固定的"手机"显示名，允许离线联系人打开历史会话。
4. `discovery` 直接复用 `naming` 的过滤规则：把 `is_virtual_interface`、`is_lan_candidate` 改为 `pub(crate)`；定向广播按每个合格网卡发一次，`255.255.255.255` 只作为无合格网卡时的兜底发一次。
5. `bubble_text()` 生成 `{昵称}:{消息}` 并按 150px 预算截断加「…」（复用 `panel::ellipsize_by` 的宽度模型）；`text::line` 的 `max_width` 留作最后防线。
6. 联系人排序键定为 `(在线, 已收藏, 有消息记录, 最后消息时间, 名字)`；有消息记录优先于从未联系的，`last_at` 从 `history` 与 `received` 取最大值。


## 验收

- 测试：云朵命中/宽度上限/单行省略；消息倒序；联系人排序与过滤；定向广播计算与虚拟网卡剔除；全工作区 `cargo test`。
- `cargo test --workspace` 全绿。
- macOS 实机：桌宠气泡为窄云朵、单行省略；面板无"最近收到"；两个 tab 可切换；联系人布局/过滤/仅收藏生效。
- 日志出现 `手机端入口` 与发现包发送目标；Windows/Mac 双向可见（需双机环境确认，现有环境只能验证发送目标正确）。
