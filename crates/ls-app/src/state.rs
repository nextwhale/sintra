//! 全局界面状态：响应式信号 + 持久化存储。
//!
//! NSH 的信号在主线程上创建，窗口内容闭包与托盘回调共享同一份；
//! 非响应式的东西（设置、联系人、窗口句柄）放在 `RefCell` 里。

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ls_core::chatdb::{ChatDb, StoredMessage};
use ls_core::contacts::ChatContact;
use ls_core::i18n::Lang;
use ls_core::maindb::MainDb;
use ls_core::settings::Settings;
use ls_core::transfer::{MirrorPeer, PeerMirror};
use ls_core::webpeers::WebHub;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use crate::model::{Device, Platform};
use crate::pet::Skin;

/// 昵称上限（按字符算）
pub const NAME_LIMIT: usize = 24;

/// 从拖放对象数组里提取文件路径（macOS 拖放与单测共用）
#[cfg(target_os = "macos")]
pub fn drop_paths(
    objects: &nsh_platform_macos::objc2_foundation::NSArray<
        nsh_platform_macos::objc2::runtime::AnyObject,
    >,
) -> Vec<std::path::PathBuf> {
    use nsh_platform_macos::objc2_foundation::NSURL;

    objects
        .to_vec()
        .into_iter()
        .filter_map(|object| object.downcast::<NSURL>().ok())
        .filter(|url| url.isFileURL())
        .filter_map(|url| {
            let path = url.path()?;
            Some(std::path::PathBuf::from(path.to_string()))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    People,
    Qr,
    Setup,
    /// 我的名片：头像、在线状态、昵称、IPv4/IPv6
    Profile,
    /// 和某个联系人的会话（发送文字/文件）
    Chat,
    /// 语言选择（设置页里点语言行进来）
    Lang,
    /// 阅后即焚时效选择（聊天页右上角时钟点进来）
    Ttl,
    /// 连接网段多选（设置页里点网段行进来）
    Subnets,
}

/// 出站消息的发送状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStatus {
    /// 已上屏，后台还在发（文件在等对方接收）
    Sending,
    /// 对方已收到 / 文件已传完
    Sent,
    /// 网络失败、被拒收或超时
    Failed,
}

/// 一条消息的引用回复：目标行号 + 引用时截下的缩略文字
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyRef {
    pub id: u64,
    pub text: String,
}

/// 会话里的一条记录
#[derive(Debug, Clone, PartialEq)]
pub struct ChatLine {
    pub outgoing: bool,
    pub text: String,
    pub at: std::time::Instant,
    /// 出站行的编号：后台线程靠它把结果对回这一行
    pub id: u64,
    pub status: LineStatus,
    /// 发给网页设备的消息 id（本机设备 id + 行号），接收端按它去重
    pub mid: String,
    /// Some 即文件消息：(文件名, 本地路径)，重试补发要用路径
    pub file: Option<(String, std::path::PathBuf)>,
    /// 引用回复的是哪条消息
    pub reply: Option<ReplyRef>,
    /// 被查看的 Unix 毫秒时刻；0 = 还没看过，阅后即焚从这里起算
    pub viewed_at: i64,
}

/// 等网页设备取走的出站消息：后台线程轮询宿主 `/api/acked` 判断送达
#[derive(Debug, Clone)]
struct PendingAck {
    ip: String,
    port: u16,
    web_id: String,
    seq: u64,
    mid: String,
    from: String,
    text: String,
    /// 已自动重试的次数
    attempts: u8,
    /// 本轮计时起点
    since: std::time::Instant,
}

/// 送达确认轮询间隔与单轮超时
const ACK_POLL: std::time::Duration = std::time::Duration::from_secs(2);
const ACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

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
    /// 我的内置头像编号（0 = 昵称首字符）
    pub avatar: Signal<u8>,
    pub peers: Signal<Vec<Device>>,
    pub favorites: Signal<Vec<ls_core::contacts::Contact>>,
    /// 发过消息的联系人（持久化）：离线时也要出现在列表里，压灰显示
    pub chat_contacts: Signal<Vec<ChatContact>>,
    /// 每个联系人的阅后即焚时效（分钟）：0 = 关闭
    pub ttls: Signal<HashMap<String, u64>>,
    /// 连接网段：探测出的候选（设置页展示与勾选）
    pub subnet_candidates: Signal<Vec<String>>,
    /// 候选网段探测进行中
    pub subnets_probing: Signal<bool>,
    /// 探测线程的结果通道；500ms 轮询回填 signal
    subnet_rx: RefCell<Option<std::sync::mpsc::Receiver<Vec<String>>>>,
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
    /// 主数据库（设置、收藏、聊天联系人）；打不开就只在本进程里
    main_db: Option<MainDb>,
    /// 聊天记录 SQLite（只放消息）；打不开就只在内存里
    chats_db: Option<ChatDb>,
    /// 网页设备接入：/api/hello 注册进来，发现线程捎带广播、/api/push 暂存消息
    web_hub: WebHub,
    /// 发现表的镜像：H5 的 /api/peers 列表与 /api/relay 代转发靠它
    peer_mirror: PeerMirror,
    /// 设置改动待落盘（输入框逐字改时不立刻写盘）
    pub dirty: Cell<bool>,
    /// 面板窗口句柄；打开后常驻，托盘点击只做定位与显示/隐藏
    pub panel: RefCell<Option<WindowRef>>,
    /// 面板最近一次的左上角（屏幕坐标，points）
    pub panel_at: Cell<Option<(f32, f32)>>,
    /// 最近一次托盘点击拿到的图标位置（x, y, w, h，points）；
    /// 非托盘入口打开面板时靠它把面板贴回托盘处
    pub tray_anchor: Cell<Option<(f32, f32, f32, f32)>>,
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
    /// 会话里最近一次选中的文字：右键「复制」时优先用它
    selection: RefCell<String>,
    /// 当前的回复状态（输入框顶部那条引用）
    pub reply: Signal<Option<ReplyRef>>,
    /// 每行消息的引用锚点：点引用块时滚动回原消息
    line_refs: RefCell<HashMap<u64, nsh_core::element::ElementRef>>,
    /// 会话滚动容器的锚点：新消息进来时滚到底
    chat_scroll: RefCell<Option<nsh_core::element::ElementRef>>,
    /// 上次渲染时的行数
    chat_len: Cell<usize>,
    /// 每次清空草稿 +1：输入框靠它的奇偶换嵌套结构强制重挂载
    /// （NSH 的 default_value 只在节点首挂载时生效，复用节点不会刷新文本）
    pub rebuild_key: Cell<u64>,
    /// 下一条出站消息的编号
    line_seq: Cell<u64>,
    /// 后台发送线程回填的结果：行 id → 状态，界面轮询消费
    send_results: Arc<std::sync::Mutex<HashMap<u64, LineStatus>>>,
    /// 发往网页设备、还没确认送达的消息：行 id → 上下文
    pending_acks: Arc<std::sync::Mutex<HashMap<u64, PendingAck>>>,
    /// 文件拖到宠物上：暂存路径，等松手时判定目标联系人
    drag_files: RefCell<Option<Vec<std::path::PathBuf>>>,
    /// 拖拽时环形展示的联系人（下标与头像一一对应，松手按它取目标）
    drag_peers: RefCell<Vec<Device>>,
}

impl State {
    fn new() -> Self {
        let main_db = MainDb::open(&MainDb::default_path())
            .map_err(|err| log::warn!("主数据库没打开（{err}），设置与联系人不落盘"))
            .ok();

        // 旧版 JSON 数据一次性导入（表里有数据就跳过）
        if let Some(db) = main_db.as_ref() {
            db.import_legacy_json(&ls_core::settings::app_dir());
        }

        let mut settings = main_db
            .as_ref()
            .and_then(MainDb::load_settings)
            .unwrap_or_default();

        // 端到端加密密钥对：首次启动生成，之后一直用同一对
        if settings.crypto_sk.is_empty() || settings.crypto_pk.is_empty() {
            let (sk, pk) = ls_core::crypto::keypair();
            settings.crypto_sk = sk;
            settings.crypto_pk = pk;

            if let Some(db) = main_db.as_ref() {
                let _ = db.save_settings(&settings);
            }
        }

        // 收件目录标准化：~/Downloads/LightSend/received（两平台一致）。
        // 旧版默认是 下载目录/轻传 或 下载目录/LightSend（无 received 子目录），
        // 设置迁到新目录，旧目录里的散文件也搬过去；用户自定义过的目录不动
        let std_dir = ls_core::settings::default_download_dir();
        let legacy_dirs = ls_core::settings::legacy_download_dirs();
        let named_legacy = settings
            .download_dir
            .file_name()
            .and_then(|name| name.to_str())
            == Some("轻传");
        let mut migrated = false;

        if settings.download_dir != std_dir && (named_legacy || legacy_dirs.contains(&settings.download_dir)) {
            migrated = true;
            let _ = std::fs::create_dir_all(&std_dir);

            // 迁移来源：配置指向的旧目录 + 两个已知旧默认目录（去重）
            let mut sources = legacy_dirs.clone();

            if named_legacy && !sources.contains(&settings.download_dir) {
                sources.push(settings.download_dir.clone());
            }

            for source in &sources {
                let Ok(entries) = std::fs::read_dir(source) else {
                    continue;
                };

                for entry in entries.flatten() {
                    let path = entry.path();

                    if !path.is_file() {
                        continue;
                    }

                    let Some(name) = path.file_name() else {
                        continue;
                    };

                    // 同名不覆盖：名字后面追加序号
                    let stem = path.file_stem().unwrap_or_default().to_os_string();
                    let ext = path.extension().map(|value| value.to_os_string());
                    let mut target = std_dir.join(name);
                    let mut seq = 1;

                    while target.exists() {
                        let mut renamed = stem.clone();
                        renamed.push(format!(" ({seq})"));

                        if let Some(ext) = &ext {
                            renamed.push(".");
                            renamed.push(ext);
                        }

                        target = std_dir.join(renamed);
                        seq += 1;
                    }

                    if std::fs::rename(&path, &target).is_ok() {
                        log::info!("旧收件文件迁移：{} -> {}", path.display(), target.display());
                    }
                }
            }

            settings.download_dir = std_dir;

            if let Some(db) = main_db.as_ref() {
                let _ = db.save_settings(&settings);
            }
        }

        let favorites = main_db
            .as_ref()
            .map(MainDb::load_contacts)
            .unwrap_or_default();
        let chat_contacts = main_db
            .as_ref()
            .map(MainDb::load_chats)
            .unwrap_or_default();
        let ttls: HashMap<String, u64> = main_db
            .as_ref()
            .map(|db| {
                db.load_ttls()
                    .into_iter()
                    .map(|(id, minutes)| (id, minutes.max(0) as u64))
                    .collect()
            })
            .unwrap_or_default();
        let web_hub = WebHub::new();

        let skin = std::env::args()
            .find_map(|arg| arg.strip_prefix("--skin=").map(Skin::from_key))
            .unwrap_or_else(|| Skin::from_key(&settings.pet_skin));

        let discovery = ls_core::discovery::Discovery::start(
            &settings.device_id,
            &settings.device_name,
            platform_key(),
            ls_core::transfer::PORT,
            settings.accepting,
            &settings.crypto_pk,
            settings.avatar_id,
            settings.subnets.clone(),
        )
        .map_err(|err| log::warn!("局域网发现没起来（{err}），联系人列表会是空的"))
        .ok();

        // 手机扫码就是打这个端口，没起来等于二维码点开是空白
        let inbox = ls_core::transfer::inbox();
        let offers = ls_core::transfer::offers();
        let peer_mirror = ls_core::transfer::mirror();
        let web = ls_core::transfer::serve(
            Arc::clone(&inbox),
            Arc::clone(&offers),
            web_hub.clone(),
            peer_mirror.clone(),
            settings.download_dir.clone(),
            ls_core::transfer::PORT,
            // 本机密钥对：桌面 E2E 解密 + 网页设备加密下发共用
            (!settings.crypto_sk.is_empty()).then(|| ls_core::transfer::CryptoKeys {
                sk: settings.crypto_sk.clone(),
                pk: settings.crypto_pk.clone(),
            }),
        )
        .map_err(|err| log::warn!("传输服务没起来（{err}），手机扫码会连不上"))
        .ok();

        if let Some(ip) = ls_core::naming::local_ipv4() {
            log::info!("手机端入口：http://{ip}:{}/m", ls_core::transfer::PORT);
        }

        let send_results: Arc<std::sync::Mutex<HashMap<u64, LineStatus>>> =
            Arc::new(std::sync::Mutex::new(HashMap::new()));
        let pending_acks: Arc<std::sync::Mutex<HashMap<u64, PendingAck>>> =
            Arc::new(std::sync::Mutex::new(HashMap::new()));

        // 送达确认：网页设备的消息靠手机轮询取走，这里替发送端盯着宿主的 acked 游标
        {
            let pending = Arc::clone(&pending_acks);
            let results = Arc::clone(&send_results);

            std::thread::Builder::new()
                .name("ls-ack".into())
                .spawn(move || loop {
                    std::thread::sleep(ACK_POLL);

                    let entries: Vec<(u64, PendingAck)> = match pending.lock() {
                        Ok(map) => map.iter().map(|(k, v)| (*k, v.clone())).collect(),
                        Err(_) => continue,
                    };

                    for (line_id, mut ack) in entries {
                        if ls_core::transfer::query_acked(&ack.ip, ack.port, &ack.web_id, ack.seq)
                        {
                            if let Ok(mut map) = results.lock() {
                                map.insert(line_id, LineStatus::Sent);
                            }
                            if let Ok(mut map) = pending.lock() {
                                map.remove(&line_id);
                            }
                            continue;
                        }

                        if ack.since.elapsed() < ACK_TIMEOUT {
                            continue;
                        }

                        if ack.attempts == 0 {
                            // 超时未达：同 id 补发一次，手机侧按 id 去重不会重复上屏
                            match ls_core::transfer::send_text_web(
                                &ack.ip,
                                ack.port,
                                &ack.web_id,
                                &ack.mid,
                                &ack.from,
                                &ack.text,
                            ) {
                                Ok(seq) => {
                                    log::info!("{}/{} 未确认送达，补发一次", ack.web_id, ack.mid);
                                    ack.seq = seq;
                                    ack.attempts = 1;
                                    ack.since = std::time::Instant::now();

                                    if let Ok(mut map) = pending.lock() {
                                        map.insert(line_id, ack);
                                    }
                                }
                                Err(err) => {
                                    log::warn!("补发失败：{err}");
                                    if let Ok(mut map) = results.lock() {
                                        map.insert(line_id, LineStatus::Failed);
                                    }
                                    if let Ok(mut map) = pending.lock() {
                                        map.remove(&line_id);
                                    }
                                }
                            }
                        } else {
                            // 补发也没确认：置失败，界面上出重试按钮
                            if let Ok(mut map) = results.lock() {
                                map.insert(line_id, LineStatus::Failed);
                            }
                            if let Ok(mut map) = pending.lock() {
                                map.remove(&line_id);
                            }
                        }
                    }
                })
                .ok();
        }

        let chats_db = ChatDb::open(&ChatDb::default_path())
            .map_err(|err| log::warn!("聊天记录库没打开（{err}），本次记录只在内存里"))
            .ok();

        let (history, line_seq) = match chats_db.as_ref().map(ChatDb::load) {
            Some(Ok(rows)) => load_history(rows),
            Some(Err(err)) => {
                log::warn!("聊天记录读取失败：{err}");
                (HashMap::new(), 1)
            }
            None => (HashMap::new(), 1),
        };

        Self {
            lang: signal(resolve_lang(&settings)),
            page: signal(Page::People),
            tab: signal(Tab::Messages),
            contact_layout: signal(ContactLayout::Grid),
            only_favorites: signal(false),
            contact_filter: signal(String::new()),
            dark: signal(settings.dark),
            name: signal(settings.device_name.clone()),
            avatar: signal(settings.avatar_id),
            peers: signal(Vec::new()),
            favorites: signal(favorites),
            chat_contacts: signal(chat_contacts),
            ttls: signal(ttls),
            subnet_candidates: signal(Vec::new()),
            subnets_probing: signal(false),
            subnet_rx: RefCell::new(None),
            unread: signal(0),
            flash: signal(false),
            pet: signal(settings.pet_enabled),
            accepting: signal(settings.accepting),
            skin: signal(skin),
            ring: signal(false),
            main_db,
            chats_db,
            web_hub,
            peer_mirror,
            settings: RefCell::new(settings),
            dirty: Cell::new(migrated),
            panel: RefCell::new(None),
            panel_at: Cell::new(None),
            tray_anchor: Cell::new(None),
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
            history: RefCell::new(history),
            draft: RefCell::new(String::new()),
            selection: RefCell::new(String::new()),
            reply: signal(None),
            line_refs: RefCell::new(HashMap::new()),
            chat_scroll: RefCell::new(None),
            chat_len: Cell::new(0),
            rebuild_key: Cell::new(0),
            line_seq: Cell::new(line_seq),
            send_results,
            pending_acks,
            drag_files: RefCell::new(None),
            drag_peers: RefCell::new(Vec::new()),
        }
    }

    /// 把发现表同步到界面信号；只在真变了的时候写，避免每轮重绘
    pub fn refresh_peers(&self) {
        let Some(discovery) = self.discovery.as_ref() else {
            return;
        };

        // 本机扫码接入的网页设备要捎带进广播，全网才看得到
        discovery.set_web_peers(self.web_hub.active());

        let peers: Vec<Device> = discovery.peers().into_iter().map(Device::from).collect();

        // 同步镜像给 H5：/api/peers 列表 + /api/relay 代转发查地址
        let mut mirror_list: Vec<MirrorPeer> = peers
            .iter()
            .map(|p| MirrorPeer {
                id: p.id.clone(),
                name: p.name.clone(),
                platform: p.platform.key().to_owned(),
                ip: p.ip.clone(),
                port: p.port,
                online: p.online,
            })
            .collect();

        // 桌面端会把离线聊天联系人压灰显示，H5 拿同一份：补进镜像
        {
            let known: std::collections::HashSet<String> =
                mirror_list.iter().map(|m| m.id.clone()).collect();

            for c in self.chat_contacts.get_untracked() {
                if !known.contains(&c.peer_id) {
                    mirror_list.push(MirrorPeer {
                        id: c.peer_id.clone(),
                        name: c.name.clone(),
                        platform: c.platform.clone(),
                        ip: String::new(),
                        port: 0,
                        online: false,
                    });
                }
            }
        }
        // 宿主自己也进镜像：手机能把「被扫码的电脑」当联系人聊天，
        // relay 发回本机 /api/text，消息落本机收件箱
        {
            let settings = self.settings.borrow();
            let platform = if cfg!(target_os = "macos") {
                "mac"
            } else if cfg!(target_os = "linux") {
                "linux"
            } else {
                "windows"
            };

            mirror_list.insert(
                0,
                MirrorPeer {
                    id: settings.device_id.clone(),
                    name: settings.device_name.clone(),
                    platform: platform.to_owned(),
                    ip: ls_core::naming::local_ipv4()
                        .map(|ip| ip.to_string())
                        .unwrap_or_default(),
                    port: ls_core::transfer::PORT,
                    online: true,
                },
            );
        }
        ls_core::transfer::set_mirror(&self.peer_mirror, mirror_list);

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
                    file: match item.kind {
                        ls_core::transfer::Kind::File => Some((
                            item.text.clone(),
                            item.path.clone().unwrap_or_default(),
                        )),
                        _ => None,
                    },
                    text: item.text.clone(),
                    at: item.at,
                    id: self.next_line_id(),
                    status: LineStatus::Sent,
                    mid: String::new(),
                    reply: None,
                    viewed_at: 0,
                },
            );

            // 有设备号的记成聊天联系人；平台查在线表，查不到留空（不覆盖旧记录）
            if !item.from_id.is_empty() {
                let platform = self
                    .peers
                    .get_untracked()
                    .into_iter()
                    .find(|peer| peer.id == item.from_id)
                    .map(|peer| peer.platform.key())
                    .unwrap_or_default();

                self.record_chat(&item.from_id, &item.from, platform);
            }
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

        self.unread
            .set(total.saturating_sub(self.seen.get()).min(99) as u32);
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

    /// 记录/刷新聊天联系人（发过或收到过消息都要记，离线时灰色展示）
    fn record_chat(&self, id: &str, name: &str, platform: &str) {
        if id.is_empty() || id == "phone" {
            return;
        }

        let Some(db) = self.main_db.as_ref() else {
            return;
        };

        if let Err(err) = db.upsert_chat(id, name, platform) {
            log::warn!("聊天联系人落盘失败：{err}");
        }

        self.chat_contacts.set(db.load_chats());
    }

    /// 打开和某个联系人的会话
    pub fn open_chat(&self, device_id: &str) {
        self.active.set(Some(device_id.to_owned()));
        self.page.set(Page::Chat);
        self.draft.replace(String::new());
        self.reply.set(None);
        self.chat_len.set(0);
        self.show_lines(device_id);
        self.mark_viewed(device_id);
        self.mark_inbox_seen();
    }

    pub fn close_chat(&self) {
        self.active.set(None);
        self.page.set(Page::People);
        self.reply.set(None);
        self.chat_len.set(0);
    }

    /// 当前会话的联系人；离线收藏和手机会话也要能打开历史消息。
    pub fn active_peer(&self) -> Option<Device> {
        let id = self.active.get_untracked()?;

        self.peer_by_id(&id)
    }

    /// 按 id 找联系人：在线表优先，查不到退到聊天联系人
    fn peer_by_id(&self, id: &str) -> Option<Device> {
        if let Some(peer) = self
            .peers
            .get_untracked()
            .into_iter()
            .find(|peer| peer.id == id)
        {
            return Some(peer);
        }

        let chat = self
            .chat_contacts
            .get_untracked()
            .into_iter()
            .find(|contact| contact.peer_id == id);
        let name = match chat.as_ref().map(|contact| contact.name.clone()) {
            Some(name) if !name.is_empty() => name,
            _ => self.resolve_name(id),
        };
        let platform = chat
            .map(|contact| Platform::from_key(&contact.platform))
            .unwrap_or(Platform::Windows);

        Some(Device {
            id: id.to_owned(),
            name,
            platform,
            ip: String::new(),
            port: 0,
            pk: String::new(),
            avatar: 0,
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

    /// 记录会话里选中的文字（右键「复制」用）
    pub fn set_selection(&self, text: String) {
        self.selection.replace(text);
    }

    /// 右键「复制」：优先复制选中的片段，没选中就复制整条
    pub fn copy_text(&self, whole: &str) {
        let selected = self.selection.borrow().trim().to_owned();
        let text = if selected.is_empty() {
            whole.to_owned()
        } else {
            selected
        };

        drop(nsh_core::element::set_clipboard(text));
    }

    /// 右键「回复」：记下要引用的消息
    pub fn set_reply(&self, line: &ChatLine) {
        let text: String = line.text.chars().take(80).collect();

        self.reply.set(Some(ReplyRef { id: line.id, text }));
    }

    pub fn clear_reply(&self) {
        self.reply.set(None);
    }

    /// 消息列表重建时登记每行的锚点，供引用块跳转
    pub fn register_line_ref(&self, id: u64, element: nsh_core::element::ElementRef) {
        self.line_refs.borrow_mut().insert(id, element);
    }

    /* ---------- 阅后即焚 ---------- */

    /// 某个联系人的时效（分钟）；0 = 关闭
    pub fn ttl_minutes(&self, peer_id: &str) -> u64 {
        self.ttls
            .get_untracked()
            .get(peer_id)
            .copied()
            .unwrap_or(0)
    }

    /// 设置时效：落盘 + 更新界面；选了时效立即结算一次（已看过的到点就删）
    pub fn set_ttl(&self, peer_id: &str, minutes: u64) {
        if peer_id.is_empty() {
            return;
        }

        if let Some(db) = self.main_db.as_ref() {
            if let Err(err) = db.set_ttl(peer_id, minutes) {
                log::warn!("阅后即焚时效落盘失败：{err}");
            }
        }

        let mut map = self.ttls.get_untracked();
        map.insert(peer_id.to_owned(), minutes);
        self.ttls.set(map);

        if minutes > 0 {
            self.sweep_burn();
        }
    }

    /// 标记某联系人的消息「已被查看」：阅后即焚的计时起点
    fn mark_viewed(&self, device_id: &str) {
        let now = epoch_ms(std::time::Instant::now());
        let mut ids = Vec::new();

        {
            let mut history = self.history.borrow_mut();

            if let Some(lines) = history.get_mut(device_id) {
                for line in lines.iter_mut() {
                    if line.viewed_at == 0 {
                        line.viewed_at = now;
                        ids.push(line.id as i64);
                    }
                }
            }
        }

        if !ids.is_empty() {
            if let Some(db) = self.chats_db.as_ref() {
                db.set_viewed(&ids, now);
            }
        }
    }

    /// 到点的销毁：把所有「已查看且超过时效」的消息从内存和库里删掉
    pub fn sweep_burn(&self) {
        let ttls = self.ttls.get_untracked();

        if ttls.is_empty() {
            return;
        }

        let now = epoch_ms(std::time::Instant::now());
        let mut removed: Vec<i64> = Vec::new();
        let mut changed: Vec<String> = Vec::new();

        {
            let mut history = self.history.borrow_mut();

            for (peer, lines) in history.iter_mut() {
                let Some(&ttl) = ttls.get(peer) else {
                    continue;
                };

                if ttl == 0 {
                    continue;
                }

                let cutoff = (ttl as i64).saturating_mul(60_000);
                let mut kept = Vec::with_capacity(lines.len());
                let before = removed.len();

                for line in lines.drain(..) {
                    if line.viewed_at > 0 && now >= line.viewed_at.saturating_add(cutoff) {
                        removed.push(line.id as i64);
                    } else {
                        kept.push(line);
                    }
                }

                // 这个联系人发生过删除才值得刷新界面
                if removed.len() != before {
                    changed.push(peer.clone());
                }

                *lines = kept;
            }
        }

        if !removed.is_empty() {
            if let Some(db) = self.chats_db.as_ref() {
                db.delete(&removed);
            }
        }

        if let Some(id) = self.active.get_untracked() {
            if changed.iter().any(|peer| *peer == id) {
                self.show_lines(&id);
            }
        }
    }

    /// 500ms 定时器入口：会话开着且面板可见 → 新消息也算「看过」；然后扫一遍销毁
    pub fn burn_tick(&self) {
        let Some(id) = self.active.get_untracked() else {
            return;
        };

        let visible = self
            .panel
            .borrow()
            .as_ref()
            .and_then(|panel| panel.state().map(|state| state.visible))
            .unwrap_or(false);

        if visible {
            self.mark_viewed(&id);
        }

        self.sweep_burn();
    }

    /* ---------- 连接网段 ---------- */

    /// 本机网段：只读必选，广播+组播已覆盖，不进扫描名单
    pub fn own_subnets(&self) -> Vec<String> {
        ls_core::netscan::own_segments()
    }

    /// 已勾选的其他网段
    pub fn selected_subnets(&self) -> Vec<String> {
        self.settings.borrow().subnets.clone()
    }

    /// 探测候选网段（路由表 + 网关探测），结果经 500ms 轮询回填
    pub fn probe_subnets(&self) {
        if self.subnets_probing.get_untracked() {
            return;
        }

        self.subnets_probing.set(true);

        let (tx, rx) = std::sync::mpsc::channel();
        *self.subnet_rx.borrow_mut() = Some(rx);

        std::thread::Builder::new()
            .name("ls-probe".into())
            .spawn(move || {
                let own = ls_core::netscan::own_segments();
                let _ = tx.send(ls_core::netscan::probe_segments(&own));
            })
            .ok();
    }

    /// 500ms 定时器里收探测结果
    pub fn poll_subnets(&self) {
        let Some(rx) = self.subnet_rx.borrow_mut().take() else {
            return;
        };

        match rx.try_recv() {
            Ok(list) => {
                self.subnet_candidates.set(list);
                self.subnets_probing.set(false);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                // 探测还没完，通道放回去下一轮再收
                *self.subnet_rx.borrow_mut() = Some(rx);
            }
            Err(_) => {
                // 线程挂了也别卡住界面
                self.subnets_probing.set(false);
            }
        }
    }

    /// 勾选/取消一个网段：落盘 + 扫描线程立即生效
    pub fn toggle_subnet(&self, segment: &str) {
        if ls_core::netscan::parse_subnet(segment).is_none() {
            return;
        }

        let mut subnets = self.settings.borrow().subnets.clone();

        if let Some(pos) = subnets.iter().position(|net| net == segment) {
            subnets.remove(pos);
        } else {
            subnets.push(segment.to_owned());
        }

        self.settings.borrow_mut().subnets = subnets.clone();
        self.dirty.set(true);

        if let Some(discovery) = self.discovery.as_ref() {
            discovery.set_extra_subnets(subnets);
        }
    }

    /// 会话滚动容器的锚点：新消息进来时滚到底
    pub fn register_chat_scroll(&self, element: nsh_core::element::ElementRef) {
        self.chat_scroll.replace(Some(element));
    }

    /// 行数变了才滚到底：回看历史时不被状态刷新打断
    pub fn sync_chat_scroll(&self, count: usize) {
        if self.chat_len.get() == count {
            return;
        }

        self.chat_len.set(count);

        if let Some(scroll) = self.chat_scroll.borrow().as_ref() {
            scroll.scroll_to_end(false);
        }
    }

    /// 列表重建前清掉旧锚点
    pub fn clear_line_refs(&self) {
        self.line_refs.borrow_mut().clear();
    }

    /// 点引用块：滚回原消息
    pub fn reveal_line(&self, id: u64) {
        let reference = self.line_refs.borrow().get(&id).cloned();

        if let Some(reference) = reference {
            reference.reveal(
                nsh_core::RevealOptions::default()
                    .vertical(nsh_core::ScrollAlignment::Center),
            );
        }
    }

    /// 造一条出站消息：领编号、初始状态「发送中」；`file` 非空即文件消息
    fn outgoing_line(&self, text: String, file: Option<(String, std::path::PathBuf)>) -> ChatLine {
        let id = self.next_line_id();
        let mid = format!("{}-{id}", self.settings.borrow().device_id);

        ChatLine {
            outgoing: true,
            text,
            at: std::time::Instant::now(),
            id,
            status: LineStatus::Sending,
            mid,
            file,
            reply: None,
            viewed_at: 0,
        }
    }

    /// 发文字：先上屏、后台再发，结果回填到该行的状态徽标
    pub fn send_draft(&self) {
        let text = self.draft.borrow().trim().to_owned();

        if text.is_empty() {
            self.reset_draft();

            return;
        }

        if let Some(peer) = self.active_peer() {
            let mut line = self.outgoing_line(text.clone(), None);
            line.reply = self.reply.get_untracked();
            let mid = line.mid.clone();
            let line_id = line.id;
            self.push_line(&peer.id, line);
            self.record_chat(&peer.id, &peer.name, peer.platform.key());
            self.transfer_to(&peer, &text, None, line_id, &mid);
        }

        self.reply.set(None);
        self.reset_draft();
    }

    /// 清空输入框
    fn reset_draft(&self) {
        self.draft.replace(String::new());
        self.rebuild_key.set(self.rebuild_key.get() + 1);
        self.clear_tick
            .set(self.clear_tick.get_untracked().wrapping_add(1));
    }

    /// 选一个文件发过去
    pub fn send_file(&self) {
        let Some(peer) = self.active_peer() else {
            return;
        };

        // AppKit 的 NSOpenPanel 只能在主线程弹，macOS 上异步拿路径再回来发；
        // Linux 的 GTK 对话框同样只能主线程弹（嵌套主循环内等响应）。
        #[cfg(any(target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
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

        #[cfg(not(any(target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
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

        let line = self.outgoing_line(name.clone(), Some((name, path.clone())));
        let mid = line.mid.clone();
        let line_id = line.id;
        self.push_line(&peer.id, line);
        self.record_chat(&peer.id, &peer.name, peer.platform.key());
        self.transfer_to(peer, "", Some(path), line_id, &mid);
    }

    /// 手动补发一条失败的出站消息：行状态回「发送中」，同 id 重发
    pub fn retry_line(&self, line_id: u64) {
        let found = {
            let history = self.history.borrow();

            history.iter().find_map(|(id, lines)| {
                lines
                    .iter()
                    .find(|line| line.id == line_id && line.outgoing)
                    .map(|line| (id.clone(), line.clone()))
            })
        };

        let Some((device_id, line)) = found else {
            return;
        };
        let Some(peer) = self.peer_by_id(&device_id) else {
            return;
        };

        {
            let mut history = self.history.borrow_mut();

            if let Some(lines) = history.get_mut(&device_id) {
                if let Some(target) = lines.iter_mut().find(|l| l.id == line_id) {
                    target.status = LineStatus::Sending;
                }
            }
        }

        if let Some(db) = self.chats_db.as_ref() {
            db.update_status(line_id as i64, status_code(LineStatus::Sending));
        }

        if self.active.get_untracked().as_deref() == Some(device_id.as_str()) {
            self.show_lines(&device_id);
        }

        let file = match &line.file {
            Some((_, path)) if path.exists() => Some(path.clone()),
            _ => None,
        };

        if line.file.is_some() && file.is_none() {
            // 原文件已不在，没法补发
            if let Ok(mut map) = self.send_results.lock() {
                map.insert(line_id, LineStatus::Failed);
            }

            return;
        }

        self.transfer_to(&peer, &line.text, file, line_id, &line.mid);
    }

    fn transfer_to(
        &self,
        peer: &Device,
        text: &str,
        file: Option<std::path::PathBuf>,
        line_id: u64,
        mid: &str,
    ) {
        let port = if peer.port == 0 {
            ls_core::transfer::PORT
        } else {
            peer.port
        };
        let ip = peer.ip.clone();
        let web = peer.platform.is_web();
        let web_id = peer.id.clone();
        let peer_pk = peer.pk.clone();
        let from = self.name.get_untracked();
        let from_id = self.settings.borrow().device_id.clone();
        let text = text.to_owned();
        let mid = mid.to_owned();

        // 端到端加密在主线程算好（thread 里不能借 self）：
        // 桌面对桌面且对方有公钥 → 封 LSE1: 密文；网页设备/老版本保持明文
        let payload = {
            let sk = self.settings.borrow().crypto_sk.clone();

            if file.is_none() && !web && !peer_pk.is_empty() && !sk.is_empty() {
                ls_core::crypto::shared_key(&sk, &peer_pk)
                    .and_then(|key| ls_core::crypto::seal(&key, &text))
                    .unwrap_or_else(|| text.clone())
            } else {
                text.clone()
            }
        };

        let results = self.send_results.clone();
        let pending = self.pending_acks.clone();

        log::info!("后台发送线程启动：file={} text={}", file.is_some(), !text.is_empty());

        std::thread::spawn(move || {
            let done = |status: LineStatus| {
                if let Ok(mut map) = results.lock() {
                    map.insert(line_id, status);
                }
            };

            match file {
                // 网页设备只能收文字：文件没有落盘通道，直接判失败
                Some(_) if web => {
                    log::info!("{web_id} 是网页设备，收不了文件");
                    done(LineStatus::Failed);
                }
                Some(path) => {
                    let status = match ls_core::transfer::send_file(&ip, port, &from, &from_id, &path)
                    {
                        Ok(ls_core::transfer::FileResult::Delivered) => LineStatus::Sent,
                        Ok(ls_core::transfer::FileResult::Declined) => {
                            log::info!("{ip}:{port} 拒收了文件");
                            LineStatus::Failed
                        }
                        Ok(ls_core::transfer::FileResult::Timeout) => {
                            log::warn!("{ip}:{port} 一直没点接收，放弃");
                            LineStatus::Failed
                        }
                        Err(err) => {
                            log::warn!("发给 {ip}:{port} 失败：{err}");
                            LineStatus::Failed
                        }
                    };
                    done(status);
                }
                None => {
                    if web {
                        // 进了宿主的暂存箱还不算送达，交给 ack 线程盯 acked 游标
                        match ls_core::transfer::send_text_web(
                            &ip, port, &web_id, &mid, &from, &text,
                        ) {
                            Ok(seq) => {
                                if let Ok(mut map) = pending.lock() {
                                    map.insert(
                                        line_id,
                                        PendingAck {
                                            ip,
                                            port,
                                            web_id,
                                            seq,
                                            mid,
                                            from,
                                            text,
                                            attempts: 0,
                                            since: std::time::Instant::now(),
                                        },
                                    );
                                }
                            }
                            Err(err) => {
                                log::warn!("发给 {web_id} 失败：{err}");
                                done(LineStatus::Failed);
                            }
                        }

                        return;
                    }

                    let status = {
                        match ls_core::transfer::send_text(&ip, port, &from, &from_id, &payload, &peer_pk)
                        {
                            Ok(()) => LineStatus::Sent,
                            Err(err) => {
                                log::warn!("发给 {ip}:{port} 失败：{err}");
                                LineStatus::Failed
                            }
                        }
                    };
                    done(status);
                }
            }
        });
    }

    /// 把后台发送结果并回会话记录（界面 500ms 轮询一次）
    pub fn sync_send_results(&self) {
        let drained: Vec<(u64, LineStatus)> = {
            let Ok(mut map) = self.send_results.lock() else {
                return;
            };

            if map.is_empty() {
                return;
            }

            map.drain().collect()
        };

        {
            let mut history = self.history.borrow_mut();

            for lines in history.values_mut() {
                for line in lines.iter_mut() {
                    if let Some(&(_, status)) = drained.iter().find(|(id, _)| *id == line.id) {
                        line.status = status;

                        if let Some(db) = self.chats_db.as_ref() {
                            db.update_status(line.id as i64, status_code(status));
                        }
                    }
                }
            }
        }

        // 会话正开着：重推 lines 触发重绘
        if let Some(id) = self.active.get_untracked() {
            self.show_lines(&id);
        }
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
        self.persist_line(device_id, &line);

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

    /// 领一个行号：重启后从库里最大 id 继续
    fn next_line_id(&self) -> u64 {
        let id = self.line_seq.get();
        self.line_seq.set(id + 1);
        id
    }

    /// 落库；失败只记日志，不影响界面
    fn persist_line(&self, device_id: &str, line: &ChatLine) {
        let Some(db) = self.chats_db.as_ref() else {
            return;
        };

        let stored = StoredMessage {
            id: line.id as i64,
            peer_id: device_id.to_owned(),
            outgoing: line.outgoing,
            text: line.text.clone(),
            at_ms: epoch_ms(line.at),
            status: status_code(line.status),
            mid: line.mid.clone(),
            file_name: line.file.as_ref().map(|(name, _)| name.clone()),
            file_path: line
                .file
                .as_ref()
                .map(|(_, path)| path.to_string_lossy().to_string()),
            reply_id: line.reply.as_ref().map(|reply| reply.id as i64),
            reply_text: line.reply.as_ref().map(|reply| reply.text.clone()),
            viewed_at: line.viewed_at,
        };

        if let Err(err) = db.insert(&stored) {
            log::warn!("聊天记录落库失败：{err}");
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

    /// 宠物环形正处于文件拖拽模式
    pub fn is_dragging(&self) -> bool {
        self.drag_files.borrow().is_some()
    }

    /// 拖拽环形的联系人列表（下标与头像一一对应）
    pub fn drag_ring(&self) -> Vec<Device> {
        self.drag_peers.borrow().clone()
    }

    /// 「在线设备 + 最近聊过的联系人」组合，最多 8 个。
    /// 单击宠物展开的环形与拖文件时的环形共用这一份列表，
    /// 让用户点开就是最近可能要联系的人，而不是只显示当前广播到的设备。
    pub fn ring_devices(&self) -> Vec<Device> {
        let mut devices: Vec<Device> = self
            .peers
            .get_untracked()
            .into_iter()
            .filter(|device| device.online)
            .collect();
        let mut recent = self.chat_contacts.get_untracked();
        recent.sort_by_key(|chat| std::cmp::Reverse(chat.chat_at));

        // 在线不够八个时补最近聊过的（离线也要能选，发送方不拦）
        for chat in recent {
            if devices.len() >= 8 {
                break;
            }

            if devices.iter().any(|device| device.id == chat.peer_id) {
                continue;
            }

            let name = if chat.name.is_empty() {
                chat.peer_id.clone()
            } else {
                chat.name.clone()
            };

            devices.push(Device {
                id: chat.peer_id,
                name,
                platform: Platform::from_key(&chat.platform),
                ip: String::new(),
                port: 0,
                pk: String::new(),
                avatar: 0,
                trusted: false,
                online: false,
                seen_secs: 0,
            });
        }

        devices.truncate(8);
        devices
    }

    /// 文件拖入宠物窗口：暂存路径，展开「在线 + 最近联系」环形
    pub fn begin_file_drag(&self, paths: Vec<std::path::PathBuf>) {
        self.drag_peers.replace(self.ring_devices());
        self.drag_files.replace(Some(paths));
        self.ring.set(true);
    }

    /// 拖拽离开了宠物窗口：收起环形
    pub fn end_file_drag(&self) {
        if self.drag_files.borrow_mut().take().is_some() {
            self.ring.set(false);
        }
    }

    /// 松手：落在某个头像上就直接把文件发过去（发送方免确认，接收方仍弹确认卡片）
    /// `paths` 可注入：macOS 从 AppKit 回调里取，Windows 从 `drag_files` 暂存里取
    pub fn file_dropped_with(&self, index: Option<usize>, paths: Option<Vec<std::path::PathBuf>>) {
        log::info!(
            "松手处理：index={index:?} 有暂存文件={} 环内设备数={}",
            self.drag_files.borrow().is_some(),
            self.drag_peers.borrow().len()
        );
        let paths = paths.or_else(|| self.drag_files.borrow_mut().take());
        let peers = self.drag_peers.borrow().clone();
        self.ring.set(false);

        let (Some(paths), Some(index)) = (paths, index) else {
            return;
        };
        let Some(peer) = peers.get(index) else {
            return;
        };

        log::info!(
            "目标设备：{} ip={} port={} platform={:?} online={}",
            peer.name,
            peer.ip,
            peer.port,
            peer.platform.key(),
            peer.online
        );

        if peer.platform.is_web() {
            log::info!("{} 是网页设备，收不了文件", peer.name);
        }

        if !peer.online {
            log::info!("{} 已离线，这次发送大概率失败", peer.name);
        }

        for path in paths {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| "文件".to_owned());
            let line = self.outgoing_line(name.clone(), Some((name, path.clone())));
            let mid = line.mid.clone();
            let line_id = line.id;
            self.push_line(&peer.id, line);
            self.record_chat(&peer.id, &peer.name, peer.platform.key());
            self.transfer_to(peer, "", Some(path), line_id, &mid);
        }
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
        let Some(db) = self.main_db.as_ref() else {
            return;
        };

        if let Err(err) = db.toggle_favorite(peer_id, name) {
            log::warn!("收藏落盘失败：{err}");
        }

        self.favorites.set(db.load_contacts());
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

    /// 换头像：编号随下一轮广播出去，0 = 回到首字符头像
    pub fn set_avatar(&self, id: u8) {
        let id = id.min(crate::avatar::COUNT);

        self.avatar.set(id);
        self.settings.borrow_mut().avatar_id = id;
        self.dirty.set(true);

        if let Some(discovery) = self.discovery.as_ref() {
            discovery.set_avatar(id);
        }
    }

    /// 某个联系人的头像编号；查不到（手机/网页设备）按首字符兜底
    pub fn avatar_of(&self, peer_id: &str) -> u8 {
        if peer_id == "phone" {
            return 0;
        }

        self.peers
            .get_untracked()
            .iter()
            .find(|peer| peer.id == peer_id)
            .map(|peer| peer.avatar)
            .unwrap_or(0)
    }

    /// 本机局域网 IPv4；取不到就空串（资料页显示「—」）
    pub fn my_ipv4(&self) -> String {
        ls_core::naming::local_ipv4().map(|ip| ip.to_string()).unwrap_or_default()
    }

    /// 本机 IPv6；取不到就空串
    pub fn my_ipv6(&self) -> String {
        ls_core::naming::local_ipv6().map(|ip| ip.to_string()).unwrap_or_default()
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

        if let Some(db) = self.main_db.as_ref() {
            if let Err(error) = db.save_settings(&settings) {
                log::warn!("设置保存失败：{error}");
            }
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

        if let Some(peer) = self
            .peers
            .get_untracked()
            .into_iter()
            .find(|peer| peer.id == id)
        {
            return peer.name;
        }

        if let Some(name) = self
            .chat_contacts
            .get_untracked()
            .into_iter()
            .find(|chat| chat.peer_id == id)
            .map(|chat| chat.name)
            .filter(|name| !name.is_empty())
        {
            return name;
        }

        self.favorites
            .get_untracked()
            .into_iter()
            .find(|contact| contact.peer_id == id)
            .map(|contact| {
                if contact.name.is_empty() {
                    id.to_owned()
                } else {
                    contact.name
                }
            })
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

    /// 联系人视图：在线表 + 离线收藏 + 离线聊天联系人，按控制栏条件过滤并排序。
    /// 只在响应式上下文里调用：过滤条件与数据源都用跟踪读，改一个就重绘列表。
    pub fn contact_devices(&self) -> Vec<Device> {
        let peers = self.peers.get();
        let favorites = self.favorites.get();
        let chats = self.chat_contacts.get();
        let mut devices = peers.clone();

        // 离线收藏：平台优先取聊天记录，查不到按 Windows 兜底
        for contact in &favorites {
            if devices.iter().any(|device| device.id == contact.peer_id) {
                continue;
            }

            let platform = chats
                .iter()
                .find(|chat| chat.peer_id == contact.peer_id)
                .map(|chat| Platform::from_key(&chat.platform))
                .unwrap_or(Platform::Windows);

            devices.push(Device {
                id: contact.peer_id.clone(),
                name: if contact.name.is_empty() {
                    contact.peer_id.clone()
                } else {
                    contact.name.clone()
                },
                platform,
                ip: String::new(),
                port: 0,
                pk: String::new(),
                avatar: 0,
                trusted: true,
                online: false,
                seen_secs: 0,
            });
        }

        // 发过消息但离线的联系人：灰色、不可信
        for chat in &chats {
            if devices.iter().any(|device| device.id == chat.peer_id) {
                continue;
            }

            devices.push(Device {
                id: chat.peer_id.clone(),
                name: if chat.name.is_empty() {
                    chat.peer_id.clone()
                } else {
                    chat.name.clone()
                },
                platform: Platform::from_key(&chat.platform),
                ip: String::new(),
                port: 0,
                pk: String::new(),
                avatar: 0,
                trusted: false,
                online: false,
                seen_secs: 0,
            });
        }

        let filtered = filter_contacts(
            devices,
            &favorites,
            self.only_favorites.get(),
            &self.contact_filter.get(),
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
                && old.pk == new.pk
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
    if let Some(tag) =
        std::env::args().find_map(|arg| arg.strip_prefix("--lang=").map(String::from))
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
                text: match &line.file {
                    Some(_) => format!("[文件] {}", line.text),
                    None => line.text.clone(),
                },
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

/// 行状态 ↔ 库里的整数编码
fn status_code(status: LineStatus) -> i32 {
    match status {
        LineStatus::Sending => 0,
        LineStatus::Sent => 1,
        LineStatus::Failed => 2,
    }
}

/// Instant 落成 Unix 毫秒：以「现在」为锚点反推
fn epoch_ms(at: std::time::Instant) -> i64 {
    let now = std::time::Instant::now();
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_millis() as i64)
        .unwrap_or(0);

    if at >= now {
        wall
    } else {
        wall - now.duration_since(at).as_millis() as i64
    }
}

/// 反过来：把库里的时间戳换成本次进程的 Instant（早于进程启动的按现在算）
fn instant_from_ms(ms: i64) -> std::time::Instant {
    let now = std::time::Instant::now();
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_millis() as i64)
        .unwrap_or(0);
    let delta = (wall - ms).max(0) as u64;

    now.checked_sub(std::time::Duration::from_millis(delta))
        .unwrap_or(now)
}

/// 启动时把库里的记录摊回「联系人 → 消息列表」，并给出下一个可用行号。
///
/// 上次退出时还停在「发送中」的行已经不可能再送达，恢复成失败态，
/// 让界面给出重试按钮。
fn load_history(rows: Vec<StoredMessage>) -> (HashMap<String, Vec<ChatLine>>, u64) {
    let mut history: HashMap<String, Vec<ChatLine>> = HashMap::new();
    let mut max_id = 0u64;

    for row in rows {
        let id = row.id.max(0) as u64;
        max_id = max_id.max(id);

        let status = match row.status {
            1 => LineStatus::Sent,
            2 => LineStatus::Failed,
            _ => LineStatus::Failed,
        };

        let file = row
            .file_name
            .map(|name| (name, row.file_path.map(std::path::PathBuf::from).unwrap_or_default()));

        history
            .entry(row.peer_id)
            .or_default()
            .push(ChatLine {
                outgoing: row.outgoing,
                text: row.text,
                at: instant_from_ms(row.at_ms),
                id,
                status,
                mid: row.mid,
                file,
                reply: match (row.reply_id, row.reply_text) {
                    (Some(id), Some(text)) => Some(ReplyRef {
                        id: id.max(0) as u64,
                        text,
                    }),
                    _ => None,
                },
                viewed_at: row.viewed_at,
            });
    }

    (history, max_id + 1)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::model::Platform;

    fn device(id: &str, online: bool) -> Device {
        Device {
            id: id.to_owned(),
            name: id.to_owned(),
            platform: Platform::Windows,
            ip: String::new(),
            port: 0,
            pk: String::new(),
            avatar: 0,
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
                id: 0,
                status: LineStatus::Sent,
                mid: String::new(),
                file: None,
                reply: None,
                viewed_at: 0,
            }],
        );
        history.insert(
            "b".to_owned(),
            vec![ChatLine {
                outgoing: true,
                text: "新消息".to_owned(),
                at: now - Duration::from_secs(2),
                id: 1,
                status: LineStatus::Sent,
                mid: String::new(),
                file: None,
                reply: None,
                viewed_at: 0,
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
                id: 0,
                status: LineStatus::Sent,
                mid: String::new(),
                file: None,
                reply: None,
                viewed_at: 0,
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

        assert_eq!(
            ids,
            vec!["online", "fav-offline", "recent-offline", "never-offline"]
        );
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

    #[test]
    #[cfg(target_os = "macos")]
    fn drop_paths_reads_file_urls_only() {
        use nsh_platform_macos::objc2::rc::Retained;
        use nsh_platform_macos::objc2::runtime::AnyObject;
        use nsh_platform_macos::objc2_foundation::{NSArray, NSString, NSURL};

        let file_url = NSURL::fileURLWithPath(&NSString::from_str("/tmp/a.txt"));
        // 第二个用普通 URL（不是 file scheme），验证 isFileURL 过滤
        let web_url = NSURL::URLWithString(&NSString::from_str("https://example.com/x"))
            .expect("https URL should parse");

        // 读端拿的是 NSArray<AnyObject>，这里先包一层只读转发数组
        let objects: Vec<&AnyObject> = [&file_url, &web_url]
            .iter()
            .map(|u| unsafe { std::mem::transmute::<&NSURL, &AnyObject>((*u).as_ref()) })
            .collect();
        let array = NSArray::from_slice(&objects);

        let paths = drop_paths(&array);
        assert_eq!(paths, vec![std::path::PathBuf::from("/tmp/a.txt")]);
    }
}
