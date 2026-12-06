//! 全局界面状态：响应式信号 + 持久化存储。
//!
//! NSH 的信号在主线程上创建，窗口内容闭包与托盘回调共享同一份；
//! 非响应式的东西（设置、联系人、窗口句柄）放在 `RefCell` 里。

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ls_core::contacts::ContactStore;
use ls_core::i18n::Lang;
use ls_core::settings::{Settings, Store};
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use crate::model::Device;
use crate::pet::Skin;

/// 昵称上限（按字符算）
pub const NAME_LIMIT: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    People,
    Qr,
    Setup,
    /// 和某个联系人的会话（发送文字/文件）
    Chat,
    /// 语言选择（设置页里点语言行进来）
    Lang,
}

/// 会话里的一条记录
#[derive(Debug, Clone, PartialEq)]
pub struct ChatLine {
    pub outgoing: bool,
    pub text: String,
    pub at: std::time::Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Messages,
    Contacts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContactLayout {
    #[default]
    Grid,
    List,
}

pub struct State {
    pub lang: Signal<Lang>,
    pub page: Signal<Page>,
    pub tab: Signal<Tab>,
    pub contact_layout: Signal<ContactLayout>,
    pub only_favorites: Signal<bool>,
    pub contact_filter: Signal<String>,
    pub dark: Signal<bool>,
    pub name: Signal<String>,
    pub peers: Signal<Vec<Device>>,
    pub favorites: Signal<Vec<ls_core::contacts::Contact>>,
    pub unread: Signal<u32>,
    /// 托盘图标明暗闪烁的相位（有未读/待确认文件时每 600ms 翻转）
    pub flash: Signal<bool>,
    pub pet: Signal<bool>,
    pub accepting: Signal<bool>,
    pub skin: Signal<Skin>,
    pub ring: Signal<bool>,
    /// 当前会话的联系人 id
    pub active: Signal<Option<String>>,
    /// 当前会话的记录（界面上只看这一份）
    pub lines: Signal<Vec<ChatLine>>,
    /// 发送成功后 `set` 一次，让输入框重建来清空
    pub clear_tick: Signal<u32>,
    /// 语言下拉是否展开

    pub settings: RefCell<Settings>,
    pub store: Store,
    pub contacts: ContactStore,
    /// 设置改动待落盘（输入框逐字改时不立刻写盘）
    pub dirty: Cell<bool>,
    /// 面板窗口句柄；打开后常驻，托盘点击只做定位与显示/隐藏
    pub panel: RefCell<Option<WindowRef>>,
    /// 面板最近一次的左上角（屏幕坐标，points）
    pub panel_at: Cell<Option<(f32, f32)>>,
    /// 面板最近一次显示的时刻：刚弹出时的失焦事件要忽略
    pub shown_at: Cell<Option<std::time::Instant>>,
    /// 输入框里还没提交的昵称：逐字输入时不写设置、不广播信号
    name_draft: RefCell<Option<String>>,
    /// 局域网发现（UDP 广播）；端口被占时为 None，界面只显示空列表
    discovery: Option<ls_core::discovery::Discovery>,
    /// 收件箱：手机/别的设备发来的文字与文件（后台线程写）
    inbox: ls_core::transfer::Inbox,
    /// 界面上的收件列表（最新在前）
    pub received: Signal<Vec<ls_core::transfer::Item>>,
    /// 待确认的文件提议（传输线程写，界面读）
    offers: ls_core::transfer::Offers,
    /// 界面上的待确认列表
    pub pending: Signal<Vec<ls_core::transfer::Offer>>,
    /// 文件接收提示窗口句柄
    pub offer_window: RefCell<Option<WindowRef>>,
    /// 已经看过的条数，用来算未读
    seen: Cell<usize>,
    /// 手机端/传输服务句柄：只为了 drop 时停线程
    _web: Option<ls_core::transfer::Server>,
    /// 每个联系人的会话记录
    history: RefCell<HashMap<String, Vec<ChatLine>>>,
    /// 会话输入框的暂存文本：逐字输入不重绘，发送后才清空
    draft: RefCell<String>,
}

impl State {
    fn new() -> Self {
        let store = Store::new(Store::default_path());
        let mut settings = store.load();

        // 收件目录统一用英文名：旧版本存的是「轻传」，这里迁一次并落盘
        let migrated_dir =
            settings.download_dir.file_name().and_then(|name| name.to_str()) == Some("轻传");

        if migrated_dir {
            settings.download_dir = ls_core::settings::default_download_dir();
        }

        let contacts = ContactStore::new(ContactStore::default_path());
        let favorites = contacts.load();

        let skin = std::env::args()
            .find_map(|arg| arg.strip_prefix("--skin=").map(Skin::from_key))
            .unwrap_or_else(|| Skin::from_key(&settings.pet_skin));

        let discovery = ls_core::discovery::Discovery::start(
            &settings.device_id,
            &settings.device_name,
            platform_key(),
            ls_core::transfer::PORT,
            settings.accepting,
        )
        .map_err(|err| log::warn!("局域网发现没起来（{err}），联系人列表会是空的"))
        .ok();

        // 手机扫码就是打这个端口，没起来等于二维码点开是空白
        let inbox = ls_core::transfer::inbox();
        let offers = ls_core::transfer::offers();
        let web = ls_core::transfer::serve(
            Arc::clone(&inbox),
            Arc::clone(&offers),
            settings.download_dir.clone(),
            ls_core::transfer::PORT,
        )
        .map_err(|err| log::warn!("传输服务没起来（{err}），手机扫码会连不上"))
        .ok();

        if let Some(ip) = ls_core::naming::local_ipv4() {
            log::info!(
                "手机端入口：http://{ip}:{}/m",
                ls_core::transfer::PORT
            );
        }

        Self {
            lang: signal(resolve_lang(&settings)),
            page: signal(Page::People),
            tab: signal(Tab::Messages),
            contact_layout: signal(ContactLayout::Grid),
            only_favorites: signal(false),
            contact_filter: signal(String::new()),
            dark: signal(settings.dark),
            name: signal(settings.device_name.clone()),
            peers: signal(Vec::new()),
            favorites: signal(favorites),
            unread: signal(0),
            flash: signal(false),
            pet: signal(settings.pet_enabled),
            accepting: signal(settings.accepting),
            skin: signal(skin),
            ring: signal(false),
            store,
            contacts,
            settings: RefCell::new(settings),
            dirty: Cell::new(migrated_dir),
            panel: RefCell::new(None),
            panel_at: Cell::new(None),
            shown_at: Cell::new(None),
            name_draft: RefCell::new(None),
            discovery,
            inbox,
            received: signal(Vec::new()),
            offers,
            pending: signal(Vec::new()),
            offer_window: RefCell::new(None),
            seen: Cell::new(0),
            _web: web,
            active: signal(None),
            lines: signal(Vec::new()),
            clear_tick: signal(0),
            history: RefCell::new(HashMap::new()),
            draft: RefCell::new(String::new()),
        }
    }

    /// 把发现表同步到界面信号；只在真变了的时候写，避免每轮重绘
    pub fn refresh_peers(&self) {
        let Some(discovery) = self.discovery.as_ref() else {
            return;
        };

        let peers: Vec<Device> = discovery.peers().into_iter().map(Device::from).collect();

        if !same_peers(&self.peers.get_untracked(), &peers) {
            self.peers.set(peers);
        }
    }

    /// 把收件箱同步到界面；新到一个就加未读数
    pub fn refresh_inbox(&self) {
        let Ok(items) = self.inbox.lock() else {
            return;
        };

        if items.len() == self.received.get_untracked().len() {
            return;
        }

        let snapshot = items.clone();
        let total = snapshot.len();
        let fresh = total.saturating_sub(self.received.get_untracked().len());

        drop(items);

        // 新来的按联系人记进会话记录（手机发的挂在 "phone" 下）
        for item in snapshot.iter().take(fresh) {
            let device_id = if item.from_id.is_empty() {
                "phone".to_owned()
            } else {
                item.from_id.clone()
            };

            self.push_line(
                &device_id,
                ChatLine {
                    outgoing: false,
                    text: item.text.clone(),
                    at: item.at,
                },
            );
        }

        self.received.set(snapshot);

        // 面板正开着就说明人在看：新到的消息直接算已读，别再冒泡闪托盘
        let visible = self
            .panel
            .borrow()
            .as_ref()
            .and_then(|panel| panel.state().map(|state| state.visible))
            .unwrap_or(false);

        if visible {
            self.seen.set(total);
        }

        self.unread.set(total.saturating_sub(self.seen.get()).min(99) as u32);
    }

    /// 把待确认的文件提议同步到界面；只在真变了的时候写
    pub fn refresh_offers(&self) {
        let snapshot = ls_core::transfer::pending(&self.offers);

        if same_offers(&self.pending.get_untracked(), &snapshot) {
            return;
        }

        self.pending.set(snapshot);
    }

    /// 点「接收」：发送方轮询到后开始上传
    pub fn accept_offer(&self, id: &str) {
        ls_core::transfer::decide(&self.offers, id, true);
        self.refresh_offers();
    }

    /// 点「拒绝」：发送方放弃本次上传
    pub fn reject_offer(&self, id: &str) {
        ls_core::transfer::decide(&self.offers, id, false);
        self.refresh_offers();
    }

    /// 打开和某个联系人的会话
    pub fn open_chat(&self, device_id: &str) {        self.active.set(Some(device_id.to_owned()));
        self.page.set(Page::Chat);
        self.draft.replace(String::new());
        self.show_lines(device_id);
        self.mark_inbox_seen();
    }

    pub fn close_chat(&self) {
        self.active.set(None);
        self.page.set(Page::People);
    }

    /// 当前会话的联系人；离线收藏和手机会话也要能打开历史消息。
    pub fn active_peer(&self) -> Option<Device> {
        let id = self.active.get_untracked()?;

        if let Some(peer) = self.peers.get_untracked().into_iter().find(|peer| peer.id == id) {
            return Some(peer);
        }

        let name = self.resolve_name(&id);

        Some(Device {
            id,
            name,
            platform: crate::model::Platform::Windows,
            ip: String::new(),
            port: 0,
            trusted: false,
            online: false,
            seen_secs: 0,
        })
    }

    pub fn draft_text(&self) -> String {
        self.draft.borrow().clone()
    }

    pub fn set_draft(&self, text: String) {
        self.draft.replace(text);
    }

    /// 发文字：先上屏、后台再发，网络失败只记日志（不卡界面）
    pub fn send_draft(&self) {
        let text = self.draft.borrow().trim().to_owned();

        if text.is_empty() {
            self.reset_draft();

            return;
        }

        if let Some(peer) = self.active_peer() {
            self.push_line(
                &peer.id,
                ChatLine {
                    outgoing: true,
                    text: text.clone(),
                    at: std::time::Instant::now(),
                },
            );
            self.transfer_to(&peer, &text, None);
        }

        self.reset_draft();
    }

    /// 清空输入框
    fn reset_draft(&self) {
        self.draft.replace(String::new());
        self.clear_tick
            .set(self.clear_tick.get_untracked().wrapping_add(1));
    }

    /// 选一个文件发过去
    pub fn send_file(&self) {
        let Some(peer) = self.active_peer() else {
            return;
        };

        // AppKit 的 NSOpenPanel 只能在主线程弹，macOS 上异步拿路径再回来发。
        #[cfg(target_os = "macos")]
        {
            let state = crate::state::state();
            nsh_core::element::spawn(async move {
                let picked =
                    nsh_core::element::run_on_main_thread(crate::platform::picker::pick_file).await;

                if let Ok(Some(path)) = picked {
                    state.send_picked_file(&peer, path);
                }
            });
            return;
        }

        #[cfg(not(target_os = "macos"))]
        {
            let Some(path) = crate::platform::picker::pick_file() else {
                return;
            };
            self.send_picked_file(&peer, path);
        }
    }

    fn send_picked_file(&self, peer: &Device, path: std::path::PathBuf) {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "文件".to_owned());

        self.push_line(
            &peer.id,
            ChatLine {
                outgoing: true,
                text: format!("[文件] {name}"),
                at: std::time::Instant::now(),
            },
        );
        self.transfer_to(peer, "", Some(path));
    }

    fn transfer_to(&self, peer: &Device, text: &str, file: Option<std::path::PathBuf>) {
        let port = if peer.port == 0 {
            ls_core::transfer::PORT
        } else {
            peer.port
        };
        let ip = peer.ip.clone();
        let from = self.name.get_untracked();
        let from_id = self.settings.borrow().device_id.clone();
        let text = text.to_owned();

        std::thread::spawn(move || {
            let result = match file {
                Some(path) => match ls_core::transfer::send_file(&ip, port, &from, &from_id, &path) {
                    Ok(ls_core::transfer::FileResult::Delivered) => Ok(()),
                    Ok(ls_core::transfer::FileResult::Declined) => {
                        log::info!("{ip}:{port} 拒收了文件");
                        Ok(())
                    }
                    Ok(ls_core::transfer::FileResult::Timeout) => {
                        log::warn!("{ip}:{port} 一直没点接收，放弃");
                        Ok(())
                    }
                    Err(err) => Err(err),
                },
                None => ls_core::transfer::send_text(&ip, port, &from, &from_id, &text),
            };

            if let Err(err) = result {
                log::warn!("发给 {ip}:{port} 失败：{err}");
            }
        });
    }

    fn show_lines(&self, device_id: &str) {
        let lines = self
            .history
            .borrow()
            .get(device_id)
            .cloned()
            .unwrap_or_default();

        self.lines.set(lines);
    }

    fn push_line(&self, device_id: &str, line: ChatLine) {
        let mut history = self.history.borrow_mut();
        let lines = history.entry(device_id.to_owned()).or_default();

        lines.push(line);

        if lines.len() > 200 {
            lines.remove(0);
        }

        let snapshot = lines.clone();

        drop(history);

        if self.active.get_untracked().as_deref() == Some(device_id) {
            self.lines.set(snapshot);
        }
    }

    /// 切语言：写进设置，下次启动还用这个
    pub fn set_lang(&self, lang: Lang) {
        self.lang.set(lang);
        self.settings.borrow_mut().lang_override = Some(lang.code().to_owned());
        self.dirty.set(true);
    }

    /// 面板打开时把未读清零；闪烁也跟着停
    pub fn mark_inbox_seen(&self) {
        self.seen.set(self.received.get_untracked().len());
        self.unread.set(0);
        self.flash.set(false);
    }

    /// 「收藏」按钮
    pub fn is_favorite(&self, peer_id: &str) -> bool {
        self.favorites
            .get()
            .iter()
            .any(|contact| contact.peer_id == peer_id)
    }

    /// 「收藏」按钮；`name` 存下来，离线时也能显示
    pub fn toggle_favorite(&self, peer_id: &str, name: &str) {
        let _ = self.contacts.toggle(peer_id, name);
        self.favorites.set(self.contacts.load());
    }

    /// 输入框逐字回调：只暂存，不 trim、不截断、不改写
    /// （边输边清洗会把空格吃掉、把拼音/候选打断）
    pub fn stage_name(&self, raw: &str) {
        *self.name_draft.borrow_mut() = Some(raw.to_string());
    }

    /// 输入框的初值：有未提交草稿用草稿，否则用已生效的昵称。
    /// 读的是 `get_untracked`，打字时不会触发重建输入框。
    pub fn name_text(&self) -> String {
        self.name_draft
            .borrow()
            .clone()
            .unwrap_or_else(|| self.name.get_untracked())
    }

    /// 提交昵称：去控制字符、trim、最多 24 字；留空回退到自动名
    pub fn commit_name(&self) {
        let Some(raw) = self.name_draft.borrow_mut().take() else {
            return;
        };

        let cleaned: String = raw
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .chars()
            .take(NAME_LIMIT)
            .collect();

        let name = if cleaned.is_empty() {
            self.auto_name()
        } else {
            cleaned
        };

        if name == self.settings.borrow().device_name {
            return;
        }

        self.name.set(name.clone());
        self.settings.borrow_mut().device_name = name.clone();
        self.dirty.set(true);

        // 改名立刻广播出去，别等重新打开
        if let Some(discovery) = self.discovery.as_ref() {
            discovery.set_name(&name);
        }
    }

    /// 按语言、设备号与本机 IP 生成的默认昵称
    pub fn auto_name(&self) -> String {
        let ip = ls_core::naming::local_ipv4().unwrap_or(std::net::Ipv4Addr::LOCALHOST);
        let device_id = self.settings.borrow().device_id.clone();

        ls_core::naming::generate(self.lang.get_untracked(), &device_id, ip)
    }

    pub fn set_dark(&self, dark: bool) {
        self.dark.set(dark);
        self.settings.borrow_mut().dark = dark;
        self.dirty.set(true);
    }

    pub fn set_pet(&self, enabled: bool) {
        log::info!("宠物开关 -> {enabled}");

        self.pet.set(enabled);
        self.settings.borrow_mut().pet_enabled = enabled;
        self.dirty.set(true);
    }

    pub fn set_skin(&self, skin: Skin) {
        self.skin.set(skin);
        self.settings.borrow_mut().pet_skin = skin.key().to_string();
        self.dirty.set(true);
    }

    pub fn set_accepting(&self, accepting: bool) {
        self.accepting.set(accepting);
        self.settings.borrow_mut().accepting = accepting;
        self.dirty.set(true);

        if let Some(discovery) = self.discovery.as_ref() {
            discovery.set_accepting(accepting);
        }
    }

    pub fn save(&self) {
        let settings = self.settings.borrow();
        if let Err(error) = self.store.save(&settings) {
            log::warn!("设置保存失败：{error}");
        }
        self.dirty.set(false);
    }

    /// 有改动才落盘：由 800ms 的定时器调用（顺带把输入框里的昵称提交掉）
    pub fn save_if_dirty(&self) {
        self.commit_name();

        if self.dirty.get() {
            self.save();
        }
    }
    /// 消息行显示用的联系人名；手机来源固定叫「手机」。
    pub fn resolve_name(&self, id: &str) -> String {
        if id == "phone" {
            return "手机".to_owned();
        }

        if let Some(peer) = self.peers.get_untracked().into_iter().find(|peer| peer.id == id) {
            return peer.name;
        }

        self.favorites
            .get_untracked()
            .into_iter()
            .find(|contact| contact.peer_id == id)
            .map(|contact| if contact.name.is_empty() { id.to_owned() } else { contact.name })
            .unwrap_or_else(|| id.to_owned())
    }

    /// 跨会话消息，按时间倒序，显示名在这里补齐。
    pub fn recent_rows(&self) -> Vec<MessageRow> {
        let history = self.history.borrow();

        recent_messages(&history)
            .into_iter()
            .map(|mut row| {
                row.name = self.resolve_name(&row.id);
                row
            })
            .collect()
    }

    /// 联系人视图：在线表 + 离线收藏，按控制栏条件过滤并排序。
    pub fn contact_devices(&self) -> Vec<Device> {
        let peers = self.peers.get_untracked();
        let favorites = self.favorites.get_untracked();
        let mut devices = peers.clone();

        for contact in &favorites {
            if devices.iter().any(|device| device.id == contact.peer_id) {
                continue;
            }

            devices.push(Device {
                id: contact.peer_id.clone(),
                name: if contact.name.is_empty() {
                    contact.peer_id.clone()
                } else {
                    contact.name.clone()
                },
                platform: crate::model::Platform::Windows,
                ip: String::new(),
                port: 0,
                trusted: true,
                online: false,
                seen_secs: 0,
            });
        }

        let filtered = filter_contacts(
            devices,
            &favorites,
            self.only_favorites.get_untracked(),
            &self.contact_filter.get_untracked(),
        );
        let history = self.history.borrow();

        sort_contacts(filtered, &favorites, &history)
    }
}

thread_local! {
    static STATE: OnceCell<Rc<State>> = const { OnceCell::new() };
}

/// 在根组件里初始化一次
pub fn init_state() -> Rc<State> {
    STATE.with(|cell| cell.get_or_init(|| Rc::new(State::new())).clone())
}

pub fn state() -> Rc<State> {
    STATE.with(|cell| cell.get().cloned().expect("状态尚未初始化"))
}

/// 发现表对比：名字/在线状态/IP 变了才值得重绘列表
fn same_peers(old: &[Device], new: &[Device]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            old.id == new.id
                && old.name == new.name
                && old.ip == new.ip
                && old.online == new.online
        })
}

/// 待确认列表对比：id/名字/大小/发送人变了才值得重绘
fn same_offers(old: &[ls_core::transfer::Offer], new: &[ls_core::transfer::Offer]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            old.id == new.id
                && old.name == new.name
                && old.size == new.size
                && old.from == new.from
                && old.state == new.state
        })
}

fn platform_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    }
}

/// 启动参数 `--lang=ko` > 设置里的 `lang_override` > 跟随系统
pub fn resolve_lang(settings: &Settings) -> Lang {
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

/// 消息列表的一行；`id` 用来点击后打开对应会话
#[derive(Debug, Clone, PartialEq)]
pub struct MessageRow {
    pub id: String,
    pub name: String,
    pub text: String,
    pub at: std::time::Instant,
    pub outgoing: bool,
}

/// 跨会话取全部消息，按时间倒序；`received` 已由 `refresh_inbox` 写入 history，
/// 这里只读 history，避免同一条收件出现两次。
pub(crate) fn recent_messages(history: &HashMap<String, Vec<ChatLine>>) -> Vec<MessageRow> {
    let mut rows: Vec<MessageRow> = history
        .iter()
        .flat_map(|(id, lines)| {
            lines.iter().map(move |line| MessageRow {
                id: id.clone(),
                name: id.clone(),
                text: line.text.clone(),
                at: line.at,
                outgoing: line.outgoing,
            })
        })
        .collect();

    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    rows
}

/// 某联系人最后一次消息时间；没有记录返回 `None`
pub(crate) fn last_contact_at(
    history: &HashMap<String, Vec<ChatLine>>,
    id: &str,
) -> Option<std::time::Instant> {
    history
        .get(id)
        .and_then(|lines| lines.last().map(|line| line.at))
}

fn is_favorite(favorites: &[ls_core::contacts::Contact], id: &str) -> bool {
    favorites.iter().any(|contact| contact.peer_id == id)
}

/// 在线 → 已收藏 → 聊过 → 最近联系 → 名字
pub(crate) fn sort_contacts(
    mut devices: Vec<Device>,
    favorites: &[ls_core::contacts::Contact],
    history: &HashMap<String, Vec<ChatLine>>,
) -> Vec<Device> {
    devices.sort_by(|a, b| {
        let key = |device: &Device| {
            let last = last_contact_at(history, &device.id);

            (
                !device.online,
                !is_favorite(favorites, &device.id),
                last.is_none(),
                std::cmp::Reverse(last),
                device.name.clone(),
            )
        };

        key(a).cmp(&key(b))
    });

    devices
}

/// 收藏勾选与本地打字过滤；过滤只看名字/id，不碰消息记录
pub(crate) fn filter_contacts(
    devices: Vec<Device>,
    favorites: &[ls_core::contacts::Contact],
    only_favorites: bool,
    filter: &str,
) -> Vec<Device> {
    let needle = filter.trim().to_lowercase();

    devices
        .into_iter()
        .filter(|device| !only_favorites || is_favorite(favorites, &device.id))
        .filter(|device| {
            needle.is_empty()
                || device.name.to_lowercase().contains(&needle)
                || device.id.to_lowercase().contains(&needle)
        })
        .collect()
}


#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::model::Platform;
    use super::*;

    fn device(id: &str, online: bool) -> Device {
        Device {
            id: id.to_owned(),
            name: id.to_owned(),
            platform: Platform::Windows,
            ip: String::new(),
            port: 0,
            trusted: false,
            online,
            seen_secs: 0,
        }
    }

    fn contact(id: &str) -> ls_core::contacts::Contact {
        ls_core::contacts::Contact {
            peer_id: id.to_owned(),
            name: id.to_owned(),
            favorited_at: 0,
        }
    }

    #[test]
    fn recent_messages_are_sorted_newest_first() {
        let now = Instant::now();
        let mut history = HashMap::new();

        history.insert(
            "a".to_owned(),
            vec![ChatLine {
                outgoing: false,
                text: "旧消息".to_owned(),
                at: now - Duration::from_secs(60),
            }],
        );
        history.insert(
            "b".to_owned(),
            vec![ChatLine {
                outgoing: true,
                text: "新消息".to_owned(),
                at: now - Duration::from_secs(2),
            }],
        );

        let rows = recent_messages(&history);

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text, "新消息");
        assert_eq!(rows[1].text, "旧消息");
    }

    #[test]
    fn contacts_sort_online_favorite_then_recent() {
        let now = Instant::now();
        let mut history = HashMap::new();

        history.insert(
            "recent-offline".to_owned(),
            vec![ChatLine {
                outgoing: false,
                text: "聊过".to_owned(),
                at: now - Duration::from_secs(10),
            }],
        );

        let devices = vec![
            device("never-offline", false),
            device("recent-offline", false),
            device("fav-offline", false),
            device("online", true),
        ];
        let favorites = vec![contact("fav-offline")];

        let sorted = sort_contacts(devices, &favorites, &history);
        let ids: Vec<&str> = sorted.iter().map(|d| d.id.as_str()).collect();

        assert_eq!(ids, vec!["online", "fav-offline", "recent-offline", "never-offline"]);
    }

    #[test]
    fn filter_contacts_honors_favorite_and_text() {
        let devices = vec![device("小王", true), device("小李", false)];
        let favorites = vec![contact("小王")];

        let all = filter_contacts(devices.clone(), &favorites, false, "");
        assert_eq!(all.len(), 2);

        let only_fav = filter_contacts(devices.clone(), &favorites, true, "");
        assert_eq!(only_fav.len(), 1);
        assert_eq!(only_fav[0].id, "小王");

        let filtered = filter_contacts(devices, &favorites, false, "李");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "小李");
    }
}
