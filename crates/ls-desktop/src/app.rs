//! 应用状态机：Elm 风格的 `Message → update → view`。
//!
//! daemon 形态：启动时不开任何窗口，所有窗口由 `window::open` 按需创建。
//! 这里只负责界面状态，不做任何网络 IO。

use std::time::{Duration, Instant};

use iced::widget::{container, text};
use iced::{window, Element, Point, Rectangle, Size, Subscription, Task, Theme};

use ls_core::contacts::ContactStore;
use ls_core::i18n::{tr, Lang};
use ls_core::settings::Store;

use crate::theme;
use crate::tray::{self, TrayAction};use crate::windows::panel::{self, Page, Tab};
use crate::windows::pet::{self, Mood, Skin};
use crate::windows::{preview, Registry, View};

#[derive(Debug, Clone)]
pub enum Message {
    /// 事件循环已启动（托盘等平台资源必须在此之后创建）
    Boot,
    Window(window::Id, window::Event),
    /// 图鉴窗打开后拿到 id
    PreviewOpened(window::Id),
    PreviewToggle(bool),
    /// 面板窗口真正创建完成（此时才能要焦点、裁圆角）
    PanelOpened(window::Id),
    /// 主屏逻辑尺寸，用于把面板夹紧在屏幕内
    ScreenSize(Option<Size>),

    #[cfg_attr(target_os = "windows", allow(dead_code))]
    PetOpened(window::Id),
    PetPress,
    PetPressAt(window::Id, Option<Point>),
    PetRelease,
    PetReleaseAt(window::Id, Option<Point>),
    PetTick,
    PeerClicked(String),
    /// 设置改动后落盘（拖窗时用定时器合并写入）
    FlushSettings,

    PetRightPress,
    /// Windows 分层窗口（桌宠）的事件泵
    OverlayTick,
    PanelPage(Page),
    PanelTab(Tab),
    SetDark(bool),
    SetPetEnabled(bool),
    SetPetSkin(Skin),
    ToggleFavorite(String),
    DeviceNameChanged(String),
    /// 改名提交（回车或失焦）：清洗后落盘
    RenameSubmit(String),
    /// 设备表全量重排与过期清理
    PeersRefresh,

    TrayTick,
    TrayBlink,
    /// 调试：在 17 种语言间循环
    CycleLanguage,

    Noop,
}

pub struct App {
    pub booted: bool,
    /// 当前窗口的缩放比例，托盘物理像素 → 逻辑像素换算要用
    pub scale: f32,
    /// 窗口 id → 界面角色
    pub windows: Registry,
    pub settings: ls_core::settings::Settings,
    store: Store,
    /// 深浅色，Task 8 之后由 `settings.dark` 取代
    pub dark: bool,
    /// 宠物形象，Task 8 之后由 `settings.pet_skin` 取代
    pub skin: Skin,
    /// 动画相位（秒）
    pub pet_clock: f32,
    /// 宠物窗左上角坐标
    pub pet_pos: Option<Point>,
    /// 宠物本体中心（坐标系与窗口位置一致，都是逻辑像素）
    pub pet_center: Option<Point>,
    /// 宠物窗当前尺寸，用来从左上角推算本体中心
    pub pet_size: Size,
    /// 环形是否展开
    pub ring_open: bool,
    /// 环形里展示的设备，本任务先用 mock 数据
    pub peers: Vec<crate::model::Device>,
    /// 消解重名后的展示名（peer_id → 名字），随设备表刷新
    pub display_names: std::collections::HashMap<String, String>,
    /// 按下时的窗口坐标，用来区分点击与拖动
    press_at: Option<Point>,
    pressed: bool,
    /// 设置改动待落盘
    settings_dirty: bool,
    /// 面板当前页
    pub page: Page,
    /// 「最近」页当前 Tab
    pub tab: Tab,
    /// 已收藏的设备，启动时从 contacts.json 读入
    pub favorites: Vec<ls_core::contacts::Contact>,
    contacts: ContactStore,
    /// 面板打开时刻；失焦关闭的宽限期从这里算
    panel_opened_at: Option<Instant>,
    /// 面板左上角（逻辑像素），点外面关闭时要用
    panel_at: Option<Point>,
    /// 主屏逻辑尺寸（默认 1920×1080，拿到 monitor_size 后覆盖）
    pub screen: Size,
    /// 未读数（阶段 3 之后由内核事件填充）
    pub unread: u32,
    /// 托盘红点当前是否点亮
    tray_blink: bool,
    /// 托盘是否创建成功（Ubuntu 缺 AppIndicator 时为 false）
    pub tray_ok: bool,
    /// 没有合成器时宠物窗退化为实心方块
    pub opaque: bool,
    /// 界面语言
    pub lang: Lang,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        // macOS 下把进程变成附件形态，Dock 里不留图标
        crate::platform::hide_dock_icon();

        let store = Store::new(Store::default_path());
        let settings = store.load();

        let contacts = ContactStore::new(ContactStore::default_path());
        let favorites = contacts.load();

        // 目检三款形象用：--skin=whale / --skin=boat（设置里也能改）
        let skin = std::env::args()
            .find_map(|arg| arg.strip_prefix("--skin=").map(Skin::from_key))
            .unwrap_or_else(|| Skin::from_key(&settings.pet_skin));

        #[cfg(not(target_os = "windows"))]
        let pet_position = settings.pet_position.map(|(x, y)| Point::new(x, y));
        let pet_enabled = settings.pet_enabled;
        let dark = settings.dark;
        let opaque = !crate::platform::supports_window_alpha();
        let lang = resolve_lang(&settings);

        // 托盘坐标是物理像素，没有 iced 窗口时也要能换算，所以这里先按系统 DPI 起步
        let scale = crate::platform::ui_scale();
        let screen = crate::platform::screen_size(scale);

        let mut app = Self {
            booted: false,
            scale,
            windows: Registry::default(),
            dark,
            skin,
            settings,
            store,
            pet_clock: 0.0,
            pet_pos: None,
            pet_center: None,
            pet_size: Size::new(pet::SIZE, pet::SIZE),
            ring_open: false,
            peers: crate::model::mock_devices(),
            display_names: std::collections::HashMap::new(),
            press_at: None,
            pressed: false,
            settings_dirty: false,
            page: Page::People,
            tab: Tab::Favorites,
            favorites,
            contacts,
            panel_opened_at: None,
            panel_at: None,
            screen,
            unread: 0,
            tray_blink: false,
            tray_ok: false,
            opaque,
            lang,
        };

        app.refresh_display_names();

        let mut tasks = Vec::new();

        // Windows 的桌宠不是 iced 窗口，而是分层窗口（Boot 时启动）
        #[cfg(not(target_os = "windows"))]
        if pet_enabled {
            tasks.push(
                window::open(pet::settings(pet_position, !opaque))
                    .1
                    .map(Message::PetOpened),
            );
        }

        #[cfg(target_os = "windows")]
        let _ = pet_enabled;

        if std::env::args().any(|arg| arg == "--preview") {
            tasks.push(window::open(preview::settings()).1.map(Message::PreviewOpened));
        }

        (app, Task::batch(tasks))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Boot => {
                self.booted = true;
                self.tray_ok = tray::init(
                    self.lang,
                    self.settings.accepting,
                    self.settings.pet_enabled,
                )
                .is_ok();

                // Windows 桌宠：分层窗口必须等事件循环起来（消息泵就绪）再建
                #[cfg(target_os = "windows")]
                if self.settings.pet_enabled {
                    crate::platform::overlay::start(self.overlay_scene(), self.settings.pet_position);
                }

                // 主屏尺寸：托盘坐标夹紧、面板贴边都要用
                let mut tasks = vec![window::oldest().then(|id| match id {
                    Some(id) => window::monitor_size(id).map(Message::ScreenSize),
                    None => Task::none(),
                })];

                // 调试用：按托盘点击的物理坐标直接弹面板（托盘图标自动化点击不可靠）
                #[cfg(debug_assertions)]
                if let Some(at) = debug_panel_anchor() {
                    tasks.push(self.open_panel(at));
                }

                return Task::batch(tasks);
            }
            Message::Window(_id, window::Event::Rescaled(scale)) => {
                self.scale = scale;
            }
            Message::Window(id, window::Event::Moved(position)) => {
                if self.windows.get(View::Pet) == Some(id) {
                    self.pet_pos = Some(position);
                    self.sync_pet_center();

                    // OS 拖动循环会吞掉 mouse release，位置改为随移动记下、定时落盘
                    self.settings.pet_position = Some((position.x, position.y));
                    self.settings_dirty = true;
                }
            }
            Message::Window(id, window::Event::Opened { position, size }) => {
                if self.windows.get(View::Pet) == Some(id) {
                    self.pet_size = size;
                    if let Some(position) = position {
                        self.pet_pos = Some(position);
                    }
                    self.sync_pet_center();
                }
            }
            Message::Window(id, window::Event::Resized(size)) => {
                if self.windows.get(View::Pet) == Some(id) {
                    self.pet_size = size;
                    self.sync_pet_center();

                    // 展开/收起后窗口尺寸变了，圆角裁剪要跟着改
                    return crate::platform::round_corners(
                        id,
                        size,
                        self.scale,
                        pet::CARD_RADIUS,
                    )
                    .map(|_| Message::Noop);
                }
            }
            Message::Window(id, window::Event::Closed) => {
                self.windows.forget(id);
            }
            Message::Window(id, window::Event::Unfocused) => {
                // 宽限期后失焦即关：不要求先收到 Focused，
                // 否则 Windows 上从托盘弹出的面板永远关不掉
                let expired = self
                    .panel_opened_at
                    .map_or(true, |opened| should_dismiss(opened, Instant::now()));

                if self.windows.get(View::Panel) == Some(id) && expired {
                    self.windows.forget(id);
                    self.panel_opened_at = None;
                    return window::close(id);
                }
            }
            Message::PreviewOpened(id) => {
                self.windows.set(View::Preview, id);
            }
            Message::PreviewToggle(dark) => {
                self.dark = dark;
            }
            Message::PetOpened(id) => {
                self.windows.set(View::Pet, id);

                return Task::batch([
                    self.round_pet(id),
                    window::monitor_size(id).map(Message::ScreenSize),
                ]);
            }
            Message::PanelOpened(id) => {
                // 窗口创建完成后再要焦点，任务太早会在窗口出现前失效
                return Task::batch([
                    window::gain_focus(id),
                    crate::platform::round_corners(
                        id,
                        Size::new(panel::WIDTH, panel::HEIGHT),
                        self.scale,
                        theme::RADIUS_PANEL,
                    )
                    .map(|_| Message::Noop),
                ]);
            }
            Message::ScreenSize(size) => {
                if let Some(size) = size {
                    self.screen = size;
                }
            }
            Message::PetPress => {
                self.pressed = true;

                let Some(id) = self.windows.get(View::Pet) else {
                    return Task::none();
                };

                return Task::batch([
                    window::position(id).map(move |at| Message::PetPressAt(id, at)),
                    window::drag(id),
                ]);
            }
            Message::PetPressAt(_id, at) => {
                self.press_at = at;
            }
            Message::PetRelease => {
                self.pressed = false;

                let Some(id) = self.windows.get(View::Pet) else {
                    return Task::none();
                };

                return window::position(id).map(move |at| Message::PetReleaseAt(id, at));
            }
            Message::PetReleaseAt(_id, at) => {
                let clicked = at.map_or(true, |to| self.is_click(to));
                self.press_at = None;

                // 松手时窗口位置是准的：直接按当前形态换算出本体中心，
                // 不依赖 Opened/Moved 事件是否已经到过（它们可能早于注册表登记）。
                if let Some(position) = at {
                    self.pet_pos = Some(position);
                    let size = if self.ring_open { pet::RING_SIZE } else { pet::SIZE };
                    self.pet_size = Size::new(size, size);
                    self.sync_pet_center();
                }

                if clicked {
                    return self.toggle_ring();
                }
            }
            Message::FlushSettings => {
                // 拖动结束后不会再有 release 事件，这里顺手把拖动态收回来
                self.pressed = false;

                if self.settings_dirty {
                    let _ = self.store.save(&self.settings);
                    self.settings_dirty = false;
                }
            }
            Message::PeerClicked(peer_id) => {
                // 阶段 6 接聊天窗，先留一行可观测的记录
                println!("选择联系人 {peer_id}");
            }
            Message::PetTick => {
                if self.windows.get(View::Pet).is_some() {
                    self.pet_clock += 0.016;
                }
            }
            Message::PetRightPress => {
                let position = self.pet_pos.unwrap_or_else(|| Point::new(640.0, 360.0));
                return self.open_panel(self.to_physical(Point::new(
                    position.x + 104.0,
                    position.y - 40.0,
                )));
            }
            Message::OverlayTick => {
                #[cfg(target_os = "windows")]
                return self.overlay_tick();
            }
            Message::PanelPage(page) => {
                self.page = page;
            }
            Message::PanelTab(tab) => {
                self.tab = tab;
            }
            Message::SetDark(dark) => {
                self.dark = dark;
                self.settings.dark = dark;
                self.settings_dirty = true;
            }
            Message::SetPetSkin(skin) => {
                self.skin = skin;
                self.settings.pet_skin = skin.key().to_string();
                self.settings_dirty = true;
            }
            Message::SetPetEnabled(enabled) => {
                return self.set_pet_enabled(enabled);
            }
            Message::ToggleFavorite(peer_id) => {
                let name = self
                    .peers
                    .iter()
                    .find(|peer| peer.id == peer_id)
                    .map(|peer| peer.name.clone())
                    .unwrap_or_default();

                let _ = self.contacts.toggle(&peer_id, &name);
                self.favorites = self.contacts.load();
            }
            Message::DeviceNameChanged(name) => {
                self.settings.device_name = name.chars().take(24).collect();
                self.settings_dirty = true;
            }
            Message::RenameSubmit(raw) => {
                self.settings.device_name = clean_name(&raw).unwrap_or_else(|| {
                    let ip = ls_core::naming::local_ipv4()
                        .unwrap_or(std::net::Ipv4Addr::LOCALHOST);
                    ls_core::naming::generate(self.lang, &self.settings.device_id, ip)
                });

                // 改名要立刻可见：不等 800ms 的合并写入
                let _ = self.store.save(&self.settings);
                self.settings_dirty = false;
            }
            Message::PeersRefresh => {
                // 5 分钟没再收到广播就从表里去掉
                self.peers.retain(|peer| peer.seen_secs <= 300);

                // 在线 → 最近在线 → 名字
                self.peers.sort_by(|left, right| {
                    let left_key = (left.seen_secs >= 30, left.seen_secs, &left.name);
                    let right_key = (right.seen_secs >= 30, right.seen_secs, &right.name);
                    left_key.cmp(&right_key)
                });

                self.refresh_display_names();
            }
            Message::TrayTick => {
                let mut tasks = Vec::new();

                for action in tray::poll() {
                    match action {
                        TrayAction::OpenPanel { x, y } => {
                            // 托盘报的是物理像素，换算只做一次（place 里统一折逻辑像素）
                            tasks.push(self.open_panel(Point::new(x as f32, y as f32)));
                        }
                        TrayAction::ShowQr => {
                            self.page = Page::Qr;
                            let at = self.pet_center.unwrap_or_else(|| Point::new(640.0, 360.0));
                            tasks.push(self.open_panel(self.to_physical(at)));
                        }
                        TrayAction::SetAccepting(accepting) => {
                            self.settings.accepting = accepting;
                            self.settings_dirty = true;
                        }
                        TrayAction::TogglePet(enabled) => {
                            tasks.push(self.set_pet_enabled(enabled));
                        }
                        TrayAction::Quit => {
                            return iced::exit();
                        }
                    }
                }

                // 点面板外面就关：托盘弹窗常常拿不到焦点，失焦事件并不可靠
                #[cfg(target_os = "windows")]
                if let Some(task) = self.dismiss_on_click_outside() {
                    tasks.push(task);
                }

                return Task::batch(tasks);
            }
            Message::TrayBlink => {
                self.tray_blink = !self.tray_blink;
                tray::set_alert(self.tray_blink);
            }
            Message::CycleLanguage => {
                self.lang = self.lang.next();
                self.settings.lang_override = Some(self.lang.code().to_string());
                self.settings_dirty = true;
                tray::set_lang(self.lang);
            }
            Message::Window(..) | Message::Noop => {}
        }

        Task::none()
    }

    /// 按下与抬起的位移不超过 4px 视为点击
    fn is_click(&self, to: Point) -> bool {
        let Some(from) = self.press_at.or(self.pet_pos) else {
            return true;
        };

        let dx = to.x - from.x;
        let dy = to.y - from.y;
        (dx * dx + dy * dy).sqrt() <= 4.0
    }

    /// 展开 / 收起环形：以宠物本体中心为锚点改窗口尺寸与位置
    #[cfg(not(target_os = "windows"))]
    fn toggle_ring(&mut self) -> Task<Message> {
        let Some(id) = self.windows.get(View::Pet) else {
            return Task::none();
        };

        let open = !self.ring_open;
        let center = self
            .pet_center
            .unwrap_or_else(|| Point::new(640.0, 360.0));
        let size = if open { pet::RING_SIZE } else { pet::SIZE };

        self.ring_open = open;
        self.pet_size = Size::new(size, size);

        let target = Point::new(center.x - size / 2.0, center.y - size / 2.0);

        Task::batch([
            window::move_to(id, target),
            window::resize(id, Size::new(size, size)),
        ])
    }

    /// Windows 的环形由分层窗口自己改尺寸，这里只翻状态
    #[cfg(target_os = "windows")]
    fn toggle_ring(&mut self) -> Task<Message> {
        self.ring_open = !self.ring_open;

        let size = if self.ring_open {
            pet::RING_SIZE
        } else {
            pet::SIZE
        };

        self.pet_size = Size::new(size, size);
        self.sync_pet_center();

        Task::none()
    }

    /// 窗口尺寸或位置变化后重算宠物本体中心
    fn sync_pet_center(&mut self) {
        if let Some(position) = self.pet_pos {
            self.pet_center = Some(Point::new(
                position.x + self.pet_size.width / 2.0,
                position.y + self.pet_size.height / 2.0,
            ));
        }
    }

    pub fn is_favorite(&self, peer_id: &str) -> bool {
        self.favorites
            .iter()
            .any(|contact| contact.peer_id == peer_id)
    }

    /// 重名按 device_id 字典序追加 -2/-3，只影响显示
    fn refresh_display_names(&mut self) {
        self.display_names = ls_core::naming::dedupe(
            self.peers
                .iter()
                .map(|peer| (peer.id.as_str(), peer.name.as_str())),
        )
        .into_iter()
        .map(|(id, name)| (id.to_string(), name))
        .collect();
    }

    /// 开关桌宠：关就关窗，开就按记住的位置重新开
    #[cfg(not(target_os = "windows"))]
    fn set_pet_enabled(&mut self, enabled: bool) -> Task<Message> {
        self.settings.pet_enabled = enabled;
        self.settings_dirty = true;

        if enabled {
            if self.windows.get(View::Pet).is_none() {
                let position = self.settings.pet_position.map(|(x, y)| Point::new(x, y));
                let (id, task) = window::open(pet::settings(position, !self.opaque));
                self.windows.set(View::Pet, id);
                return task.map(|_| Message::Noop);
            }
        } else if let Some(id) = self.windows.get(View::Pet) {
            self.windows.forget(id);
            self.ring_open = false;
            return window::close(id);
        }

        Task::none()
    }

    /// Windows：桌宠是分层窗口，开关只是显示/隐藏
    #[cfg(target_os = "windows")]
    fn set_pet_enabled(&mut self, enabled: bool) -> Task<Message> {
        use crate::platform::overlay;

        self.settings.pet_enabled = enabled;
        self.settings_dirty = true;

        if enabled {
            overlay::start(self.overlay_scene(), self.settings.pet_position);
            overlay::set_visible(true);
        } else {
            self.ring_open = false;
            overlay::set_visible(false);
        }

        Task::none()
    }

    /// 宠物窗圆角裁剪（仅非 Windows 的 iced 宠物窗用得上）
    #[cfg(not(target_os = "windows"))]
    fn round_pet(&self, id: window::Id) -> Task<Message> {
        crate::platform::round_corners(id, self.pet_size, self.scale, pet::CARD_RADIUS)
            .map(|_| Message::Noop)
    }

    #[cfg(target_os = "windows")]
    fn round_pet(&self, _id: window::Id) -> Task<Message> {
        Task::none()
    }

    /// 逻辑像素 → 物理像素
    fn to_physical(&self, at: Point) -> Point {
        let scale = self.scale();

        Point::new(at.x * scale, at.y * scale)
    }

    fn scale(&self) -> f32 {
        if self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// 在指定位置（**物理像素**）弹出面板；已经有一个时先关掉再开，避免叠加
    fn open_panel(&mut self, at: Point) -> Task<Message> {
        let mut tasks = Vec::new();

        if let Some(id) = self.windows.get(View::Panel) {
            self.windows.forget(id);
            tasks.push(window::close(id));
        }

        let scale = self.scale();
        let work = crate::platform::work_area(at).unwrap_or_else(|| {
            Rectangle::new(
                Point::ORIGIN,
                Size::new(self.screen.width * scale, self.screen.height * scale),
            )
        });

        // 先在工作区（物理像素）里摆好，再折算成 iced 的逻辑像素
        let at = panel::place(at, work, Size::new(panel::WIDTH, panel::HEIGHT), scale);

        let (id, task) = window::open(panel::settings(at, !self.opaque));
        self.windows.set(View::Panel, id);
        self.panel_opened_at = Some(Instant::now());
        self.panel_at = Some(at);

        tasks.push(task.map(Message::PanelOpened));

        Task::batch(tasks)
    }

    /// 面板打开时点了外面就关（Windows 托盘弹窗常常拿不到焦点）
    #[cfg(target_os = "windows")]
    fn dismiss_on_click_outside(&mut self) -> Option<Task<Message>> {
        let id = self.windows.get(View::Panel)?;
        let opened = self.panel_opened_at?;
        let at = self.panel_at?;

        if !should_dismiss(opened, Instant::now()) {
            return None;
        }

        let scale = self.scale();
        let rect = Rectangle::new(
            Point::new(at.x * scale, at.y * scale),
            Size::new(panel::WIDTH * scale, panel::HEIGHT * scale),
        );

        if !crate::platform::clicked_outside(rect) {
            return None;
        }

        self.windows.forget(id);
        self.panel_opened_at = None;
        self.panel_at = None;

        Some(window::close(id))
    }

    /// Windows 分层窗口的场景快照
    #[cfg(target_os = "windows")]
    fn overlay_scene(&self) -> crate::platform::overlay::Scene {
        use crate::platform::overlay::{Peer, Ring, Scene};

        Scene {
            skin: self.skin,
            mood: self.mood(),
            phase: 0.0,
            badge: self.unread > 0,
            ring: self.ring_open.then(|| Ring {
                peers: self
                    .peers
                    .iter()
                    .take(8)
                    .map(|peer| Peer {
                        initial: self
                            .display_names
                            .get(&peer.id)
                            .unwrap_or(&peer.name)
                            .chars()
                            .next()
                            .map(String::from)
                            .unwrap_or_default(),
                        online: peer.seen_secs < 30,
                    })
                    .collect(),
            }),
        }
    }

    /// 分层窗口的 16ms 泵：推场景、收鼠标事件
    #[cfg(target_os = "windows")]
    fn overlay_tick(&mut self) -> Task<Message> {
        use crate::platform::overlay::{self, Event as OverlayEvent};

        overlay::update(self.overlay_scene());

        let scale = self.scale();
        let mut tasks = Vec::new();

        for event in overlay::poll() {
            match event {
                OverlayEvent::Click => tasks.push(self.toggle_ring()),
                OverlayEvent::PeerClicked(index) => {
                    if let Some(peer) = self.peers.get(index) {
                        tasks.push(Task::done(Message::PeerClicked(peer.id.clone())));
                    }
                }
                OverlayEvent::RightClick { x, y } => {
                    tasks.push(self.open_panel(Point::new(x, y)));
                }
                OverlayEvent::Moved { x, y } => {
                    let at = Point::new(x / scale, y / scale);

                    self.pet_pos = Some(at);
                    self.settings.pet_position = Some((at.x, at.y));
                    self.settings_dirty = true;
                }
            }
        }

        Task::batch(tasks)
    }

    fn mood(&self) -> Mood {
        if self.pressed {
            Mood::Drag
        } else if self.unread > 0 {
            Mood::Unread
        } else {
            Mood::Idle
        }
    }

    /// 按窗口 id 分派视图；未知 id 给 1×1 透明容器，绝不 panic。
    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        match self.windows.route(id) {
            Some(View::Pet) if self.ring_open => pet::ring_view(
                &self.peers,
                self.skin,
                self.mood(),
                self.pet_clock,
                self.opaque,
            ),
            Some(View::Pet) => {
                pet::view(self.skin, self.mood(), self.pet_clock, self.opaque)
            }
            Some(View::Panel) => panel::view(self),
            Some(View::Preview) => preview::view(),
            _ => container(text("")).width(0).height(0).into(),
        }
    }

    pub fn title(&self, _id: window::Id) -> String {
        tr(self.lang).app_name.to_string()
    }

    pub fn theme(&self, _id: window::Id) -> Theme {
        theme::build(self.dark)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            window::events().map(|(id, event)| Message::Window(id, event)),
        ];

        // 托盘图标必须在事件循环跑起来之后才能创建：启动后先每 120ms 敲一次 Boot。
        if !self.booted {
            subscriptions.push(
                iced::time::every(Duration::from_millis(120)).map(|_| Message::Boot),
            );
        }

        // 宠物只在窗口存在时跑动画；关掉就不空转
        if self.windows.get(View::Pet).is_some() {
            subscriptions
                .push(iced::time::every(Duration::from_millis(16)).map(|_| Message::PetTick));
        }

        // Windows 桌宠是分层窗口：由它自己动画，这里只做事件泵与状态同步
        #[cfg(target_os = "windows")]
        if self.settings.pet_enabled && self.booted {
            subscriptions.push(
                iced::time::every(Duration::from_millis(16)).map(|_| Message::OverlayTick),
            );
        }

        // 合并设置写入，拖动时不至于每个像素都写盘
        subscriptions.push(
            iced::time::every(Duration::from_millis(800)).map(|_| Message::FlushSettings),
        );

        // 托盘事件靠轮询取回；托盘本体的创建也在事件循环启动之后
        if self.booted {
            subscriptions
                .push(iced::time::every(Duration::from_millis(200)).map(|_| Message::TrayTick));
            // 设备表全量重排与过期清理一分钟一次，避免每 5s 重绘整张列表
            subscriptions.push(
                iced::time::every(Duration::from_secs(60)).map(|_| Message::PeersRefresh),
            );
        }

        // 有未读时红点闪烁
        if self.unread > 0 {
            subscriptions
                .push(iced::time::every(Duration::from_millis(620)).map(|_| Message::TrayBlink));
        }

        Subscription::batch(subscriptions)
    }
}

/// 面板刚打开时可能还没拿到焦点，宽限期内收到 Unfocused 不能关
const DISMISS_GRACE: Duration = Duration::from_millis(250);

/// 失焦是否应该关面板。
///
/// 不要求先收到 `Focused`：Windows 上从托盘弹出的窗口经常拿不到焦点事件，
/// 若仍以「拿到过焦点」为前提，点桌面就永远关不掉。
pub fn should_dismiss(opened_at: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(opened_at) >= DISMISS_GRACE
}

/// 改名清洗：去控制字符、trim、最多 24 字符；空则返回 `None`（回退自动名）
fn clean_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(24)
        .collect();

    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// 调试：`--panel-at=x,y` 用托盘点击的物理坐标直接弹面板（托盘图标没法自动点击）
#[cfg(debug_assertions)]
fn debug_panel_anchor() -> Option<Point> {
    let anchor = std::env::args().find_map(|arg| arg.strip_prefix("--panel-at=").map(String::from))?;
    let (x, y) = anchor.split_once(',')?;

    Some(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// 启动参数 `--lang=ko` > 设置里的 `lang_override` > 跟随系统
fn resolve_lang(settings: &ls_core::settings::Settings) -> Lang {
    if let Some(tag) = std::env::args().find_map(|arg| arg.strip_prefix("--lang=").map(String::from))
    {
        return Lang::from_tag(&tag);
    }

    settings
        .lang_override
        .as_deref()
        .map(Lang::from_tag)
        .unwrap_or_else(Lang::detect)
}

/// `main` 注入字体时需要和 `App` 用同一份语言
pub fn startup_lang() -> Lang {
    let store = Store::new(Store::default_path());
    resolve_lang(&store.load())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn panel_dismisses_after_grace_even_without_focus_event() {
        let opened = Instant::now();

        assert!(
            !should_dismiss(opened, opened + Duration::from_millis(100)),
            "刚打开就失焦不能关，否则会「开窗即关」"
        );
        assert!(
            should_dismiss(opened, opened + Duration::from_millis(400)),
            "过了宽限期，点桌面必须能关面板"
        );
    }
}
