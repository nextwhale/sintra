//! 分层窗口本体：独立线程 + `UpdateLayeredWindow` 逐像素 alpha。
//!
//! 思路：窗口用 `WS_EX_LAYERED` 建出来，每 16ms 由 `WM_TIMER` 触发一帧：
//! tiny-skia 把宠物画进 premultiplied BGRA 位图，`UpdateLayeredWindow` 交给 DWM
//! 与桌面壁纸合成。窗口本身没有背景色，所以四角是**真的透明**。
//!
//! 鼠标：光标落在透明像素上时给窗口加 `WS_EX_TRANSPARENT`，点击直接落到桌面；
//! 落在宠物身上则接住左键（点击=展开/收起环形，拖动=移动位置）与右键（弹面板）。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, OnceLock};

use tiny_skia::Pixmap;

use super::{Event, Scene, paint};

/* ---------- Win32 常量 ---------- */
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const GWL_EXSTYLE: i32 = -20;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const ULW_ALPHA: u32 = 0x0000_0002;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const DIB_RGB_COLORS: u32 = 0;
const BI_RGB: u32 = 0;
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const TIMER_ID: usize = 1;
const FRAME_MS: u32 = 16;
const IDC_ARROW: usize = 32512;

const WM_DESTROY: u32 = 0x0002;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const VK_LBUTTON: i32 = 0x01;
const VK_RBUTTON: i32 = 0x02;
const WM_TIMER: u32 = 0x0113;

/* ---------- OLE 拖放（IDropTarget）常量 ---------- */
const S_OK: i32 = 0;
const E_NOINTERFACE: i32 = -2_147_221_008; // 0x80004002
const CF_HDROP: u16 = 15;
const DVASPECT_CONTENT: u32 = 1;
const TYMED_HDROP: u32 = 1;
const DROPEFFECT_COPY: u32 = 1;

/* ---------- 与主线程共享的状态 ---------- */

struct Shared {
    scene: Scene,
    events: VecDeque<Event>,
    /// 窗口左上角（物理像素）
    pos: (i32, i32),
    /// 逻辑像素的起始位置，拿到真实 DPI 后换算
    pending: Option<(f32, f32)>,
    scale: f32,
    visible: bool,
    /// 窗口线程是否活着
    alive: bool,
    /// 上次尝试拉起线程的时间（失败后按秒退避，别每帧重试）
    last_try: Option<std::time::Instant>,
}

fn shared() -> MutexGuard<'static, Shared> {
    static STATE: OnceLock<Mutex<Shared>> = OnceLock::new();

    STATE
        .get_or_init(|| {
            Mutex::new(Shared {
                scene: Scene::default(),
                events: VecDeque::new(),
                pos: (200, 200),
                pending: None,
                scale: 1.0,
                visible: true,
                alive: false,
                last_try: None,
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 只在窗口线程上用：GDI 句柄、位图与拖动状态
struct Local {
    dc: isize,
    bitmap: isize,
    bits: *mut u8,
    width: i32,
    height: i32,
    alpha: Vec<u8>,
    alpha_width: u32,
    transparent: bool,
    hidden: bool,
    dragging: bool,
    drag_from: (i32, i32),
    drag_origin: (i32, i32),
    moved: bool,
    /// 上一帧左键是否按着（用来抓「刚按下」这一刻）
    lbutton: bool,
    /// 这次按下已经被判定成「点到别处」，抬起时别再当成点宠物
    dismissed: bool,
    /// 帧计数：每隔一阵检查一次窗口是不是被系统藏了
    frames: u32,
    /// 文件拖拽正悬停在第几个头像上（亮绿框线）
    drag_hover: Option<usize>,
    /// 有文件正在本窗口上方拖动：期间禁止透明穿透，
    /// 否则 WS_EX_TRANSPARENT 会让 OLE 拖放命中测试跳过窗口，drag_enter 根本不触发
    drop_active: bool,
    /// 当前窗口矩形边长（物理像素）：必须跟住分层表面，否则矩形外的像素点不到、
    /// OLE 拖放的命中测试也找不到窗口
    rect_side: i32,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            dc: 0,
            bitmap: 0,
            bits: null_mut(),
            width: 0,
            height: 0,
            alpha: Vec::new(),
            alpha_width: 0,
            transparent: false,
            hidden: false,
            dragging: false,
            drag_from: (0, 0),
            drag_origin: (0, 0),
            moved: false,
            lbutton: false,
            dismissed: false,
            frames: 0,
            drag_hover: None,
            drop_active: false,
            rect_side: 0,
        }
    }
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

/* ---------- 对 App 暴露的接口 ---------- */

pub fn start(scene: Scene, position: Option<(f32, f32)>) {
    {
        let mut state = shared();

        state.scene = scene;
        state.pending = position;
        state.visible = true;
    }

    ensure_thread();
}

pub fn update(scene: Scene) {
    {
        let mut state = shared();
        // 相位归窗口线程推进，这里不能被 App 每帧清零
        let phase = state.scene.phase;
        state.scene = scene;
        state.scene.phase = phase;
    }

    ensure_thread();
}

pub fn poll() -> Vec<Event> {
    let mut state = shared();

    state.events.drain(..).collect()
}

pub fn set_visible(visible: bool) {
    {
        let mut state = shared();
        state.visible = visible;
    }

    if visible {
        ensure_thread();
    }
}

/// 窗口线程没了（窗口被系统销毁、线程挂了）就重新拉起来。
///
/// 否则会出现「主进程还在、托盘也还在，但宠物静默消失」：线程结束等于
/// 窗口没了，而 `pump` 每帧只是往共享状态写场景，不会自己重建窗口。
fn ensure_thread() {
    const RETRY: std::time::Duration = std::time::Duration::from_secs(1);

    let spawn = {
        let mut state = shared();

        if state.alive {
            false
        } else if state.last_try.is_some_and(|last| last.elapsed() < RETRY) {
            false
        } else {
            state.alive = true;
            state.last_try = Some(std::time::Instant::now());
            true
        }
    };

    if spawn
        && std::thread::Builder::new()
            .name("ls-overlay".into())
            .spawn(run)
            .is_err()
    {
        shared().alive = false;
    }
}

/* ---------- 窗口线程 ---------- */

fn run() {
    run_window();

    // 不管怎么退出的，都标成「线程没了」，好让 `ensure_thread` 重新拉起
    let mut state = shared();
    state.alive = false;
}

fn run_window() {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("ls-overlay");
        let title = wide("轻传");

        let atom = RegisterClassExW(&WNDCLASSEXW {
            cb_size: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            wnd_proc: wnd_proc as *const () as usize,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: 0,
            cursor: LoadCursorW(0, IDC_ARROW as *const u16),
            background: 0,
            menu: null(),
            class_name: class.as_ptr(),
            icon_small: 0,
        });

        if atom == 0 {
            // 类已经注册过（重启线程时）也能继续建窗口，交给下面的 CreateWindowExW 判断
            log::warn!("RegisterClassExW 返回 0，尝试直接建窗口");
        }

        let (pos, side) = {
            let state = shared();
            let side = paint::PET.round() as i32;
            // 首次启动用设置里的逻辑坐标；线程重启时沿用当前物理坐标，宠物别跳位
            let pos = match state.pending {
                Some(pos) => ((pos.0.round() as i32), pos.1.round() as i32),
                None => state.pos,
            };
            (pos, side)
        };

        // TOOLWINDOW：任务栏与 Alt+Tab 都不显示宠物窗口（拖放靠上面的
        // RegisterDragDrop 接收，不受这个样式影响）
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            pos.0,
            pos.1,
            side,
            side,
            0,
            0,
            instance,
            null_mut(),
        );

        if hwnd == 0 {
            return;
        }

        // OLE 拖放：从资源管理器拖文件到宠物上直接发给联系人
        let ole = OleInitialize(null());
        log::info!("OleInitialize hr=0x{ole:08X}");
        let hr = RegisterDragDrop(hwnd, std::ptr::addr_of!(DROP_TARGET) as *mut c_void);
        log::info!("拖放注册结果 hr=0x{hr:08X}");

        SetTimer(hwnd, TIMER_ID, FRAME_MS, null());
        tick(hwnd);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        log::info!("桌宠窗口已创建 hwnd={hwnd}");

        let mut message = MSG::default();

        while GetMessageW(&mut message, 0, 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        RevokeDragDrop(hwnd);
        OleUninitialize();
        log::warn!("桌宠消息循环结束，窗口没了");
    }
}

extern "system" fn wnd_proc(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> isize {
    match message {
        WM_TIMER => tick(hwnd),
        WM_LBUTTONDOWN => {
            begin_drag(hwnd);
        }
        WM_MOUSEMOVE => {
            drag(hwnd);
        }
        WM_RBUTTONDOWN => {
            // 抓住鼠标，免得按下与抬起之间窗口变穿透导致右键丢失
            unsafe { SetCapture(hwnd) };
        }
        WM_LBUTTONUP => {
            end_drag(hwnd);
        }
        WM_RBUTTONUP => {
            unsafe { ReleaseCapture() };
            let cursor = cursor_pos();
            push(Event::RightClick {
                x: cursor.0 as f32,
                y: cursor.1 as f32,
            });
        }
        WM_DESTROY => unsafe {
            RevokeDragDrop(hwnd);
            PostQuitMessage(0);
        },
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }

    0
}

/// 一帧：算 DPI、渲染、呈现、按 alpha 决定鼠标穿透
fn tick(hwnd: isize) {
    let mut state = shared();
    let scale = dpi_scale(hwnd);

    state.scale = scale;

    if let Some((x, y)) = state.pending.take() {
        state.pos = ((x * scale).round() as i32, (y * scale).round() as i32);
    }

    if !state.visible {
        LOCAL.with(|cell| {
            let mut local = cell.borrow_mut();

            if !local.hidden {
                unsafe { ShowWindow(hwnd, SW_HIDE) };
                local.hidden = true;
                log::info!("桌宠已隐藏（宠物开关关掉了）");
            }
        });

        return;
    }

    state.scene.phase += FRAME_MS as f32 / 1000.0;

    // 展开/收起环形（或冒气泡）时窗口边长变了：把左上角反推回来，宠物本体中心别跳
    let expanded = state.scene.ring.is_some() || state.scene.bubble.is_some();
    let side = if expanded { paint::RING } else { paint::PET };
    let physical = (side * scale).round() as i32;
    let previous = LOCAL.with(|cell| cell.borrow().width);

    if previous > 0 && previous != physical {
        let delta = (physical - previous) / 2;

        state.pos = (state.pos.0 - delta, state.pos.1 - delta);
    }

    // 拖拽悬停高亮由窗口线程本地注入，App 侧不需要感知
    let hover = LOCAL.with(|cell| cell.borrow().drag_hover);
    let mut scene = state.scene.clone();

    if let Some(ring) = scene.ring.as_mut() {
        ring.hover = hover;
    }

    let pixmap = paint::render(&scene, scale);
    let pos = state.pos;
    let ring_shown = state.scene.ring.is_some();

    let dismiss = LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();

        if local.hidden {
            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            local.hidden = false;
            log::info!("桌宠重新显示");
        }

        present(hwnd, &mut local, &pixmap, pos);

        // 窗口矩形跟住分层表面尺寸：命中测试按窗口矩形算，矩形停在初始值的话，
        // 高 DPI 下宠物本体点不着，环形头像永远收不到点击，OLE 拖放也进不来
        if local.width > 0 && local.width != local.rect_side {
            local.rect_side = local.width;

            unsafe {
                SetWindowPos(
                    hwnd,
                    0,
                    pos.0,
                    pos.1,
                    local.width,
                    local.height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }

        // 锁屏、全屏切换之后系统可能把分层窗口藏起来；隔一阵查一次，自己亮回来
        local.frames = local.frames.wrapping_add(1);

        if local.frames % 60 == 0 && unsafe { IsWindowVisible(hwnd) } == 0 {
            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            log::warn!("桌宠窗口被系统隐藏过，已重新显示");
        }

        // 透明处放过点击：否则这块方窗会挡住整个桌面的鼠标；
        // 有键按着时不许改，否则按下与抬起会落到不同窗口
        let cursor = cursor_pos();
        let alpha = paint::alpha_at(
            &local.alpha,
            local.alpha_width,
            cursor.0 - pos.0,
            cursor.1 - pos.1,
        );
        let holding = unsafe { GetAsyncKeyState(VK_LBUTTON) | GetAsyncKeyState(VK_RBUTTON) } as u16
            & 0x8000
            != 0;
        // 文件拖放期间保持可命中：透明穿透会让 OLE 拖放命中测试跳过窗口
        let want = paint::pass_through(alpha) && !local.dragging && !holding && !local.drop_active;

        // 环形展开时，点在宠物与头像之外（桌面、别的窗口）就该收起。
        // 窗口是 NOACTIVATE 的，收不到「失焦」，只能看全局左键。
        let lbutton = unsafe { GetAsyncKeyState(VK_LBUTTON) } as u16 & 0x8000 != 0;
        let pressed = lbutton && !local.lbutton;
        local.lbutton = lbutton;

        let dismiss = pressed && ring_shown && !local.dragging && paint::pass_through(alpha);

        if dismiss {
            local.dismissed = true;
        }

        if want != local.transparent {
            let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            let style = if want {
                style | WS_EX_TRANSPARENT as isize
            } else {
                style & !(WS_EX_TRANSPARENT as isize)
            };

            unsafe {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
                // 改了扩展样式要刷新一次窗口，否则命中测试会沿用旧结果
                SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            local.transparent = want;
        }

        dismiss
    });

    if dismiss {
        state.events.push_back(Event::Dismiss);
    }
}

fn begin_drag(hwnd: isize) {
    let cursor = cursor_pos();
    let pos = shared().pos;

    unsafe { SetCapture(hwnd) };

    LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();

        local.dragging = true;
        local.dismissed = false;
        local.drag_from = cursor;
        local.drag_origin = pos;
        local.moved = false;
    });
}

fn drag(hwnd: isize) {
    let cursor = cursor_pos();
    let next = LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();

        if !local.dragging {
            return None;
        }

        if !local.moved
            && paint::is_click(
                (local.drag_from.0 as f32, local.drag_from.1 as f32),
                (cursor.0 as f32, cursor.1 as f32),
            )
        {
            return None;
        }

        local.moved = true;
        Some((
            local.drag_origin.0 + cursor.0 - local.drag_from.0,
            local.drag_origin.1 + cursor.1 - local.drag_from.1,
        ))
    });

    if let Some(next) = next {
        shared().pos = next;
        // 立刻把窗口挪过去。等 16ms 那一帧再挪的话，拖完马上右键的第一下
        // 会落在旧矩形外，被桌面吃掉。
        move_window(hwnd, next);
    }
}

fn end_drag(hwnd: isize) {
    unsafe {
        ReleaseCapture();
    }

    // 这次按下已经判给「点到别处」了，抬起不能再当成点宠物
    let dismissed = LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        let dismissed = local.dismissed;

        local.dismissed = false;
        dismissed
    });

    if dismissed {
        return;
    }

    let cursor = cursor_pos();
    let (pos, scale, ring, bubble) = {
        let state = shared();
        (
            state.pos,
            if state.scale > 0.0 { state.scale } else { 1.0 },
            state.scene.ring.clone(),
            state.scene.bubble.is_some(),
        )
    };

    // 极快的拖动可能一个 MOUSEMOVE 都没收到，这里按抬起点补算
    let (moved, from, origin) = LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        let moved = local.moved
            || !paint::is_click(
                (local.drag_from.0 as f32, local.drag_from.1 as f32),
                (cursor.0 as f32, cursor.1 as f32),
            );

        local.dragging = false;
        local.moved = moved;
        (moved, local.drag_from, local.drag_origin)
    });

    if moved {
        let pos = (origin.0 + cursor.0 - from.0, origin.1 + cursor.1 - from.1);

        shared().pos = pos;
        // 抬起位置就是最终位置，先落地再做命中测试
        move_window(hwnd, pos);
        push(Event::Moved {
            x: pos.0 as f32,
            y: pos.1 as f32,
        });

        return;
    }

    let local_x = (cursor.0 - pos.0) as f32 / scale;
    let local_y = (cursor.1 - pos.1) as f32 / scale;

    if let Some(ring) = ring {
        if let Some(index) = paint::avatar_hit(ring.peers.len(), local_x, local_y) {
            push(Event::PeerClicked(index));

            return;
        }
    }

    if bubble && paint::bubble_hit(local_x, local_y) {
        push(Event::BubbleClick);

        return;
    }

    push(Event::Click);
}

fn push(event: Event) {
    shared().events.push_back(event);
}

/// 只挪窗口、不重绘：分层窗口的位图内容会跟着窗口一起走。
///
/// 拖动时必须同步挪，不能等下一帧 `tick` 里的 `UpdateLayeredWindow`，
/// 否则窗口矩形会落后指标准，拖完立刻右键的那一下会落到窗口外。
fn move_window(hwnd: isize, pos: (i32, i32)) {
    unsafe {
        SetWindowPos(
            hwnd,
            0,
            pos.0,
            pos.1,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/* ---------- 呈现 ---------- */

fn present(hwnd: isize, local: &mut Local, pixmap: &Pixmap, pos: (i32, i32)) {
    let width = pixmap.width() as i32;
    let height = pixmap.height() as i32;

    if local.bits.is_null() || local.width != width || local.height != height {
        release_dib(local);
        create_dib(local, width, height);
    }

    if local.bits.is_null() {
        return;
    }

    let bgra = paint::to_bgra(pixmap);
    let bytes = (width * height * 4) as usize;

    unsafe {
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), local.bits, bytes.min(bgra.len()));
    }

    local.alpha.clear();
    local
        .alpha
        .extend(bgra.chunks_exact(4).map(|pixel| pixel[3]));
    local.alpha_width = width as u32;

    unsafe {
        let screen = GetDC(0);
        let blend = BLENDFUNCTION {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: AC_SRC_ALPHA,
        };
        let dst = POINT { x: pos.0, y: pos.1 };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let src = POINT { x: 0, y: 0 };

        UpdateLayeredWindow(
            hwnd, screen, &dst, &size, local.dc, &src, 0, &blend, ULW_ALPHA,
        );
        ReleaseDC(0, screen);
    }
}

fn create_dib(local: &mut Local, width: i32, height: i32) {
    unsafe {
        let screen = GetDC(0);
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(0, screen);

        if dc == 0 {
            return;
        }

        let info = BITMAPINFO {
            header: BITMAPINFOHEADER {
                size: size_of::<BITMAPINFOHEADER>() as u32,
                width,
                // 负高度 = 自上而下，位图行序与 pixmap 一致
                height: -height,
                planes: 1,
                bit_count: 32,
                compression: BI_RGB,
                size_image: 0,
                x_pels: 0,
                y_pels: 0,
                clr_used: 0,
                clr_important: 0,
            },
            colors: [0; 3],
        };

        let mut bits: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);

        if bitmap == 0 || bits.is_null() {
            DeleteDC(dc);
            return;
        }

        SelectObject(dc, bitmap);

        local.dc = dc;
        local.bitmap = bitmap;
        local.bits = bits as *mut u8;
        local.width = width;
        local.height = height;
    }
}

fn release_dib(local: &mut Local) {
    unsafe {
        if local.dc != 0 {
            DeleteDC(local.dc);
        }

        if local.bitmap != 0 {
            DeleteObject(local.bitmap);
        }
    }

    *local = Local::default();
}

fn dpi_scale(hwnd: isize) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };

    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn cursor_pos() -> (i32, i32) {
    let mut point = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut point) };

    (point.x, point.y)
}

/* ---------- OLE 拖放：IDropTarget ---------- */

#[repr(C)]
struct GUID {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct POINTL {
    x: i32,
    y: i32,
}

#[repr(C)]
struct FORMATETC {
    cf_format: u16,
    ptd: *mut c_void,
    dw_aspect: u32,
    lindex: i32,
    tymed: u32,
}

#[repr(C)]
#[derive(Default)]
struct STGMEDIUM {
    tymed: u32,
    /// TYMED_HDROP 时是 HGLOBAL
    u: usize,
    p_unk_for_release: *mut c_void,
}

#[repr(C)]
struct IDropTargetVtbl {
    query_interface: unsafe extern "system" fn(
        this: *mut c_void,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> i32,
    add_ref: unsafe extern "system" fn(this: *mut c_void) -> u32,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    drag_enter: unsafe extern "system" fn(
        this: *mut c_void,
        data_obj: *mut c_void,
        key_state: u32,
        pt: POINTL,
        effect: *mut u32,
    ) -> i32,
    drag_over: unsafe extern "system" fn(
        this: *mut c_void,
        key_state: u32,
        pt: POINTL,
        effect: *mut u32,
    ) -> i32,
    drag_leave: unsafe extern "system" fn(this: *mut c_void) -> i32,
    drop: unsafe extern "system" fn(
        this: *mut c_void,
        data_obj: *mut c_void,
        key_state: u32,
        pt: POINTL,
        effect: *mut u32,
    ) -> i32,
}

/// 静态目标：进程内只有一份，引用计数不用真的释放。
/// 虚表与原子计数都是跨线程安全的（回调只碰锁保护的全局状态）
#[repr(C)]
struct DropTarget {
    /// COM 布局首字段：调用方从对象指针直接取虚表，Rust 侧不读
    #[allow(dead_code)]
    vtable: *const IDropTargetVtbl,
    refcount: std::sync::atomic::AtomicU32,
}

unsafe impl Sync for DropTarget {}

static DROP_TARGET: DropTarget = DropTarget {
    vtable: &IDropTargetVtbl {
        query_interface: dt_query_interface,
        add_ref: dt_add_ref,
        release: dt_release,
        drag_enter: dt_drag_enter,
        drag_over: dt_drag_over,
        drag_leave: dt_drag_leave,
        drop: dt_drop,
    },
    refcount: std::sync::atomic::AtomicU32::new(1),
};

unsafe extern "system" fn dt_query_interface(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> i32 {
    // IUnknown(0x00000000) 与 IDropTarget(0x00000122) 都返回自身
    let ok = !riid.is_null() && matches!(unsafe { (*riid).data1 }, 0x0000_0000 | 0x0000_0122);
    log::info!(
        "DropTarget QueryInterface riid=0x{:08X} ok={ok}",
        if riid.is_null() { 0 } else { unsafe { (*riid).data1 } }
    );

    if ok {
        unsafe { *ppv = this };
        S_OK
    } else {
        unsafe { *ppv = null_mut() };
        E_NOINTERFACE
    }
}

unsafe extern "system" fn dt_add_ref(_: *mut c_void) -> u32 {
    DROP_TARGET
        .refcount
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn dt_release(_: *mut c_void) -> u32 {
    DROP_TARGET
        .refcount
        .fetch_sub(1, std::sync::atomic::Ordering::Relaxed)
        - 1
}

/// 拖拽点落在环形第几个头像上（屏幕物理坐标 → 逻辑坐标）
fn drop_hit(pt: POINTL) -> Option<usize> {
    let state = shared();
    let ring = state.scene.ring.as_ref()?;
    let scale = if state.scale > 0.0 { state.scale } else { 1.0 };

    paint::avatar_hit(
        ring.peers.len(),
        (pt.x - state.pos.0) as f32 / scale,
        (pt.y - state.pos.1) as f32 / scale,
    )
}

unsafe extern "system" fn dt_drag_enter(
    _: *mut c_void,
    data_obj: *mut c_void,
    _key_state: u32,
    pt: POINTL,
    effect: *mut u32,
) -> i32 {
    let paths = unsafe { extract_paths(data_obj) };

    log::info!("拖放进入宠物：{} 个文件", paths.len());

    // 拖文件进来就把窗口保持为可命中，防止透明穿透导致后续 drag_over/drop 收不到
    LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        local.drop_active = true;
        local.drag_hover = drop_hit(pt);
    });
    if !paths.is_empty() {
        push(Event::DragFiles(paths));
    }
    // 首帧环形还没展开，drop_hit 必为 None；这里无条件接受，让拖动继续
    unsafe { *effect = DROPEFFECT_COPY };

    S_OK
}

unsafe extern "system" fn dt_drag_over(
    _: *mut c_void,
    _key_state: u32,
    pt: POINTL,
    effect: *mut u32,
) -> i32 {
    let hover = drop_hit(pt);
    LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        local.drop_active = true;
        local.drag_hover = hover;
    });
    // 只要还在窗口上就接受拖动：鼠标在宠物中心而非头像上时 None 也返回 COPY，
    // 否则系统会取消拖放，用户没机会把文件挪到刚展开的头像上
    unsafe { *effect = DROPEFFECT_COPY };

    S_OK
}

unsafe extern "system" fn dt_drag_leave(_: *mut c_void) -> i32 {
    LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        local.drag_hover = None;
        local.drop_active = false;
    });
    push(Event::DragLeave);

    S_OK
}

unsafe extern "system" fn dt_drop(
    _: *mut c_void,
    _data_obj: *mut c_void,
    _key_state: u32,
    pt: POINTL,
    effect: *mut u32,
) -> i32 {
    let index = drop_hit(pt);
    log::info!("拖放松手：命中头像 {index:?}");
    LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        local.drag_hover = None;
        local.drop_active = false;
    });
    push(Event::FileDropped(index));
    unsafe { *effect = DROPEFFECT_COPY };

    S_OK
}

/// 从 IDataObject 里取 CF_HDROP 的文件路径列表
unsafe fn extract_paths(data_obj: *mut c_void) -> Vec<std::path::PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    if data_obj.is_null() {
        return Vec::new();
    }

    // IDataObject::GetData 在虚表第 4 槽（IUnknown 三槽之后）：
    // 先解引用对象指针拿到虚表地址，再取第 3 槽。
    // 不能写成 `**vtable.add(3)`——那样 `.add(3)` 加在对象指针上，
    // 会把对象内部字段当虚表解引用，OLE 一调 DragEnter 就 AV（0xc0000005）
    let vtable = unsafe { *(data_obj as *const *const usize) };
    let get_data: unsafe extern "system" fn(
        this: *mut c_void,
        format: *const FORMATETC,
        medium: *mut STGMEDIUM,
    ) -> i32 = unsafe { std::mem::transmute(*vtable.add(3)) };

    let etc = FORMATETC {
        cf_format: CF_HDROP,
        ptd: null_mut(),
        dw_aspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HDROP,
    };
    let mut medium = STGMEDIUM::default();

    if unsafe { get_data(data_obj, &etc, &mut medium) } != S_OK || medium.u == 0 {
        return Vec::new();
    }

    let mut paths = Vec::new();
    let base = unsafe { GlobalLock(medium.u) } as *mut u8;

    if !base.is_null() {
        // DROPFILES: pFiles(4) pt(8) fNC(4) fWide(4)，文件列表从 base+pFiles 开始
        let offset = unsafe { (base as *const u32).read_unaligned() } as usize;
        let wide = unsafe { (base.add(16) as *const i32).read_unaligned() } != 0;
        let list = unsafe { base.add(offset) };

        if wide {
            let mut cursor = list as *const u16;

            loop {
                let mut len = 0usize;
                while unsafe { *cursor.add(len) } != 0 {
                    len += 1;
                }

                if len == 0 {
                    break;
                }

                let slice = unsafe { std::slice::from_raw_parts(cursor, len) };
                paths.push(std::path::PathBuf::from(OsString::from_wide(slice)));
                cursor = unsafe { cursor.add(len + 1) };
            }
        } else {
            let mut cursor = list as *const u8;

            loop {
                let mut len = 0usize;
                while unsafe { *cursor.add(len) } != 0 {
                    len += 1;
                }

                if len == 0 {
                    break;
                }

                let bytes = unsafe { std::slice::from_raw_parts(cursor, len) };
                let mut wide_buf = [0u16; 1024];
                let written = unsafe {
                    MultiByteToWideChar(
                        0,
                        0,
                        bytes.as_ptr() as *const i8,
                        bytes.len() as i32,
                        wide_buf.as_mut_ptr(),
                        wide_buf.len() as i32,
                    )
                };

                if written > 0 {
                    paths.push(std::path::PathBuf::from(OsString::from_wide(
                        &wide_buf[..written as usize],
                    )));
                }

                cursor = unsafe { cursor.add(len + 1) };
            }
        }

        unsafe { GlobalUnlock(medium.u) };
    }

    unsafe { ReleaseStgMedium(&mut medium) };
    paths
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/* ---------- Win32 声明 ---------- */

#[repr(C)]
#[derive(Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Default)]
struct MSG {
    hwnd: isize,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct WNDCLASSEXW {
    cb_size: u32,
    style: u32,
    wnd_proc: usize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu: *const u16,
    class_name: *const u16,
    icon_small: isize,
}

#[repr(C)]
struct BLENDFUNCTION {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels: i32,
    y_pels: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BITMAPINFO {
    header: BITMAPINFOHEADER,
    colors: [u32; 3],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> isize;
    fn GlobalLock(handle: usize) -> *mut c_void;
    fn GlobalUnlock(handle: usize) -> i32;
    fn MultiByteToWideChar(
        code_page: u32,
        flags: u32,
        text: *const i8,
        text_len: i32,
        wide: *mut u16,
        wide_len: i32,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn OleInitialize(reserved: *const c_void) -> i32;
    fn OleUninitialize();
    fn RegisterDragDrop(hwnd: isize, target: *mut c_void) -> i32;
    fn RevokeDragDrop(hwnd: isize) -> i32;
    fn ReleaseStgMedium(medium: *mut STGMEDIUM);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: isize,
        menu: isize,
        instance: isize,
        param: *mut c_void,
    ) -> isize;
    fn DefWindowProcW(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> isize;
    fn SetTimer(hwnd: isize, id: usize, interval: u32, callback: *const c_void) -> usize;
    fn GetMessageW(message: *mut MSG, hwnd: isize, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const MSG) -> i32;
    fn DispatchMessageW(message: *const MSG) -> isize;
    fn PostQuitMessage(code: i32);
    fn ShowWindow(hwnd: isize, command: i32) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn SetCapture(hwnd: isize) -> isize;
    fn ReleaseCapture() -> i32;
    fn GetCursorPos(point: *mut POINT) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
    fn UpdateLayeredWindow(
        hwnd: isize,
        dst_dc: isize,
        dst: *const POINT,
        size: *const SIZE,
        src_dc: isize,
        src: *const POINT,
        color_key: u32,
        blend: *const BLENDFUNCTION,
        flags: u32,
    ) -> i32;
    fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    fn SetWindowPos(
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn GetDpiForWindow(hwnd: isize) -> u32;
    fn LoadCursorW(instance: isize, name: *const u16) -> isize;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn CreateDIBSection(
        dc: isize,
        info: *const BITMAPINFO,
        usage: u32,
        bits: *mut *mut c_void,
        section: isize,
        offset: u32,
    ) -> isize;
    fn SelectObject(dc: isize, object: isize) -> isize;
    fn DeleteObject(object: isize) -> i32;
    fn DeleteDC(dc: isize) -> i32;
}
