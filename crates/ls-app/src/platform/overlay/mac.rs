//! macOS 桌宠：无边框、非激活、逐像素 alpha 的 AppKit 窗口。
//!
//! 与 Windows 分层窗口共用 `paint` 的软件渲染和 `Event` 协议；差别只在呈现：
//! tiny-skia 的预乘 RGBA 做成 CGImage，由自定义 NSView 画进非不透明窗口。
//! 透明处的点击靠 `setIgnoresMouseEvents` 放过，跟 Windows 的
//! `WS_EX_TRANSPARENT` 是同一个策略。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{copy_nonoverlapping, null_mut};
use std::sync::{LazyLock, Mutex, MutexGuard};

use nsh_core::element::run_on_main_thread;
use nsh_platform_macos::objc2::{
    ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, ProtocolObject},
    sel,
};
use nsh_platform_macos::objc2_app_kit::{
    NSBackingStoreType, NSColor, NSDragOperation, NSDraggingDestination, NSDraggingInfo, NSEvent,
    NSFloatingWindowLevel, NSGraphicsContext, NSPasteboard, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use nsh_platform_macos::objc2_foundation::{
    NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBitmapContextGetBytesPerRow,
    CGBitmapContextGetData, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use tiny_skia::Pixmap;

use super::{Event, Scene, paint};

const FRAME_SECONDS: f64 = 0.016;

/* ---------- 与主线程共享的状态 ---------- */

struct Shared {
    scene: Scene,
    events: VecDeque<Event>,
    /// 窗口左上角（逻辑点、左上原点）
    pos: (f32, f32),
    /// 设置里读出来的初始位置（逻辑点）
    pending: Option<(f32, f32)>,
    scale: f32,
    visible: bool,
}

fn shared() -> MutexGuard<'static, Shared> {
    static STATE: LazyLock<Mutex<Shared>> = LazyLock::new(|| {
        Mutex::new(Shared {
            scene: Scene::default(),
            events: VecDeque::new(),
            pos: (200.0, 200.0),
            pending: None,
            scale: 1.0,
            visible: true,
        })
    });

    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// 只在主线程用：窗口、当前位图与拖动状态
thread_local! {
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    static IMAGE: RefCell<Option<CFRetained<CGImage>>> = const { RefCell::new(None) };
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

#[derive(Default)]
struct Local {
    hidden: bool,
    ignoring: bool,
    dragging: bool,
    moved: bool,
    drag_from: (f32, f32),
    drag_origin: (f32, f32),
    /// 当前窗口边长（逻辑点），扩展/收起时用来保持中心不动
    side: f32,
    lbutton: bool,
    /// 有文件正在窗口上方拖动：期间禁止穿透，保证拖放命中测试能落到窗口
    drop_active: bool,
    /// 文件拖拽正悬停在第几个头像上（高亮用）
    drag_hover: Option<usize>,
}

/* ---------- AppKit 视图与定时器 ---------- */

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LSPetView"]
    struct PetView;

    unsafe impl NSObjectProtocol for PetView {}

    // SAFETY: AppKit 在主线程调用这些拖放回调，类型与 NSDraggingDestination 一致。
    unsafe impl NSDraggingDestination for PetView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            let paths = paths_from_drag(sender);
            if !paths.is_empty() {
                // 拖文件进来：暂存路径、展开「在线 + 最近联系」环形。
                // 拖放期间禁止穿透，保证后续 updated / perform 能命中这个窗口。
                LOCAL.with(|cell| cell.borrow_mut().drop_active = true);
                shared().events.push_back(Event::DragFiles(paths));
            }
            // 首帧环形还没展开也要接受，让用户能把文件挪到头像上
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            LOCAL.with(|cell| cell.borrow_mut().drop_active = true);
            // 高亮当前悬停的头像；鼠标在宠物中心（非头像）时也不取消拖动
            let hover = drag_hit(sender);
            LOCAL.with(|cell| cell.borrow_mut().drag_hover = hover);
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            LOCAL.with(|cell| {
                let mut local = cell.borrow_mut();
                local.drag_hover = None;
                local.drop_active = false;
            });
            shared().events.push_back(Event::DragLeave);
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_for_drag(&self, _sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            true
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let index = drag_hit(sender);
            log::info!("拖放松手：命中头像 {index:?}");
            LOCAL.with(|cell| {
                let mut local = cell.borrow_mut();
                local.drag_hover = None;
                local.drop_active = false;
            });
            shared().events.push_back(Event::FileDropped(index));
            true
        }

        #[unsafe(method(draggingEnded:))]
        fn dragging_ended(&self, _sender: &ProtocolObject<dyn NSDraggingInfo>) {
            LOCAL.with(|cell| {
                cell.borrow_mut().drag_hover = None;
                cell.borrow_mut().drop_active = false;
            });
        }
    }

    impl PetView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(image) = IMAGE.with(|cell| cell.borrow().clone()) else {
                return;
            };
            let Some(context) = NSGraphicsContext::currentContext() else {
                return;
            };
            let bounds = self.bounds();
            let cg = context.CGContext();
            CGContext::draw_image(
                Some(&cg),
                CGRect::new(
                    CGPoint::ZERO,
                    CGSize::new(bounds.size.width, bounds.size.height),
                ),
                Some(&image),
            );
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            begin_drag();
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            drag();
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            end_drag();
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {
            // 窗口平时是穿透的（setIgnoresMouseEvents(true)），靠 tick 采样光标下的
            // alpha 临时取消穿透。快速右键或点在半透明边缘时，事件可能在本帧才切穿透
            // 之前就到了 view；这里先强制接住事件，再上报，避免右键被吞掉。
            if let Some(window) = window() {
                window.setIgnoresMouseEvents(false);
            }
            LOCAL.with(|cell| cell.borrow_mut().ignoring = false);

            let (x, y) = cursor_top_left();
            let scale = shared().scale.max(1.0);
            shared().events.push_back(Event::RightClick {
                x: x * scale,
                y: y * scale,
            });
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LSPetTimerTarget"]
    struct TimerTarget;

    unsafe impl NSObjectProtocol for TimerTarget {}

    impl TimerTarget {
        #[unsafe(method(tick))]
        fn tick(&self) {
            tick_main();
        }
    }
);

/* ---------- 对 App 暴露的接口 ---------- */

pub fn start(scene: Scene, position: Option<(f32, f32)>) {
    {
        let mut state = shared();
        state.scene = scene;
        state.pending = position;
        state.visible = true;
    }

    // AppKit 只能在主线程建窗口；`run_on_main_thread` 的任务即使不 await 也会执行。
    let _ = run_on_main_thread(init_window);
}

pub fn update(scene: Scene) {
    let mut state = shared();
    // 相位由窗口的 16ms 定时器推进，别被 App 每帧清零
    let phase = state.scene.phase;
    state.scene = scene;
    state.scene.phase = phase;
}

pub fn poll() -> Vec<Event> {
    shared().events.drain(..).collect()
}

pub fn set_visible(visible: bool) {
    shared().visible = visible;
}

fn init_window() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    if WINDOW.with(|cell| cell.borrow().is_some()) {
        return;
    }

    let (pos, side) = {
        let state = shared();
        (state.pending.unwrap_or(state.pos), paint::PET)
    };

    let bounds = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(side as f64, side as f64),
    );

    // SAFETY: NSView / NSWindow 的指定构造器，均在主线程调用。
    unsafe {
        let this = PetView::alloc(mtm);
        let view: Retained<PetView> = msg_send![this, initWithFrame: bounds];

        let window: Retained<NSWindow> = msg_send![
            NSWindow::alloc(mtm),
            initWithContentRect: frame_of(pos, side, mtm),
            styleMask: NSWindowStyleMask::empty(),
            backing: NSBackingStoreType::Buffered,
            defer: false
        ];

        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setExcludedFromWindowsMenu(true);
        window.setAcceptsMouseMovedEvents(true);
        window.setIgnoresMouseEvents(true);

        // 注册文件拖放：让这个视图成为 NSDraggingDestination，
        // 从 Finder 拖文件到宠物上时才能收到 draggingEntered/performDragOperation。
        let kind = NSString::from_str("public.file-url");
        let kinds = vec![&*kind];
        view.registerForDraggedTypes(&NSArray::from_slice(&kinds));

        window.setContentView(Some(&view.into_super()));
        window.orderFrontRegardless();

        WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
        LOCAL.with(|cell| {
            cell.borrow_mut().side = side;
            cell.borrow_mut().ignoring = true;
        });

        let target: Retained<TimerTarget> = msg_send![TimerTarget::alloc(mtm), init];
        let none: Option<&AnyObject> = None;
        let _: Retained<NSTimer> = msg_send![
            NSTimer::class(),
            scheduledTimerWithTimeInterval: FRAME_SECONDS,
            target: &*target,
            selector: sel!(tick),
            userInfo: none,
            repeats: true
        ];
    }

    log::info!("桌宠窗口已创建（AppKit 透明窗）");
}

/* ---------- 每帧 ---------- */

fn tick_main() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window) = WINDOW.with(|cell| cell.borrow().clone()) else {
        return;
    };

    let scale = screen_scale(mtm);
    let _screen_h = screen_height(mtm);

    let mut state = shared();
    state.scale = scale;
    if let Some(pos) = state.pending.take() {
        state.pos = pos;
    }

    if !state.visible {
        LOCAL.with(|cell| {
            let mut local = cell.borrow_mut();
            if !local.hidden {
                window.orderOut(None);
                local.hidden = true;
                log::info!("桌宠已隐藏（宠物开关关掉了）");
            }
        });
        return;
    }

    state.scene.phase += FRAME_SECONDS as f32;

    let expanded = state.scene.ring.is_some() || state.scene.bubble.is_some();
    let side = if expanded { paint::RING } else { paint::PET };
    let previous = LOCAL.with(|cell| cell.borrow().side);
    if previous > 0.0 && previous != side {
        let delta = (side - previous) / 2.0;
        state.pos = (state.pos.0 - delta, state.pos.1 - delta);
    }

    let pos = state.pos;
    let ring_shown = state.scene.ring.is_some();
    // 拖文件悬停高亮：窗口线程本地注入，App 侧不需要感知
    let hover = LOCAL.with(|cell| cell.borrow().drag_hover);
    let mut scene = state.scene.clone();
    if let Some(ring) = scene.ring.as_mut() {
        ring.hover = hover;
    }
    let pixmap = paint::render(&scene, scale);
    let alpha: Vec<u8> = pixmap.data().chunks_exact(4).map(|p| p[3]).collect();
    let alpha_width = pixmap.width();

    if let Some(image) = cg_image(&pixmap) {
        IMAGE.with(|cell| *cell.borrow_mut() = Some(image));
    }
    if let Some(view) = window.contentView() {
        view.setNeedsDisplay(true);
    }

    LOCAL
        .with(|cell| {
            let mut local = cell.borrow_mut();

            if local.hidden {
                window.orderFrontRegardless();
                local.hidden = false;
                log::info!("桌宠重新显示");
            }

            local.side = side;
            let frame = frame_of(pos, side, mtm);
            if frame != window.frame() {
                window.setFrame_display(frame, false);
            }

            let cursor = cursor_top_left();
            let local_x = (cursor.0 - pos.0) * scale;
            let local_y = (cursor.1 - pos.1) * scale;
            let a = paint::alpha_at(
                &alpha,
                alpha_width,
                local_x.round() as i32,
                local_y.round() as i32,
            );

            // 有键按着时不改穿透，否则按下与抬起会落到不同窗口。
            // 左键 bit=1，右键 bit=2；右键按住期间保持可命中，避免右键菜单/事件丢失。
            let buttons = NSEvent::pressedMouseButtons();
            let holding = buttons != 0;
            let want = paint::pass_through(a) && !local.dragging && !holding && !local.drop_active;

            let pressed = buttons & 1 != 0 && !local.lbutton;
            local.lbutton = buttons & 1 != 0;

            let dismiss = pressed && ring_shown && !local.dragging && paint::pass_through(a);

            if want != local.ignoring {
                window.setIgnoresMouseEvents(want);
                local.ignoring = want;
            }

            dismiss
        })
        .then(|| shared().events.push_back(Event::Dismiss));
}

/* ---------- 鼠标 ---------- */

fn begin_drag() {
    let pos = shared().pos;
    LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        local.dragging = true;
        local.moved = false;
        local.drag_from = cursor_top_left();
        local.drag_origin = pos;
    });
}

fn drag() {
    let cursor = cursor_top_left();
    let next = LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        if !local.dragging {
            return None;
        }
        if !local.moved && paint::is_click(local.drag_from, cursor) {
            return None;
        }
        local.moved = true;
        Some((
            local.drag_origin.0 + cursor.0 - local.drag_from.0,
            local.drag_origin.1 + cursor.1 - local.drag_from.1,
        ))
    });

    if let Some(pos) = next {
        shared().pos = pos;
        if let (Some(mtm), Some(window)) = (MainThreadMarker::new(), window()) {
            let side = LOCAL.with(|cell| cell.borrow().side);
            window.setFrame_display(frame_of(pos, side, mtm), false);
        }
    }
}

fn end_drag() {
    let (cursor, pos, scale, ring, bubble) = {
        let state = shared();
        (
            cursor_top_left(),
            state.pos,
            state.scale.max(1.0),
            state.scene.ring.clone(),
            state.scene.bubble.is_some(),
        )
    };

    let (dragging, moved, from, origin) = LOCAL.with(|cell| {
        let mut local = cell.borrow_mut();
        let dragging = local.dragging;
        let moved = local.moved || !paint::is_click(local.drag_from, cursor);
        local.dragging = false;
        local.moved = moved;
        (dragging, moved, local.drag_from, local.drag_origin)
    });

    if !dragging {
        return;
    }

    if moved {
        let next = (origin.0 + cursor.0 - from.0, origin.1 + cursor.1 - from.1);
        shared().pos = next;
        if let (Some(mtm), Some(window)) = (MainThreadMarker::new(), window()) {
            let side = LOCAL.with(|cell| cell.borrow().side);
            window.setFrame_display(frame_of(next, side, mtm), false);
        }
        shared().events.push_back(Event::Moved {
            x: next.0,
            y: next.1,
        });
        return;
    }

    let local_x = cursor.0 - pos.0;
    let local_y = cursor.1 - pos.1;

    if let Some(ring) = ring {
        if let Some(index) = paint::avatar_hit(ring.peers.len(), local_x, local_y) {
            shared().events.push_back(Event::PeerClicked(index));
            return;
        }
    }
    if bubble && paint::bubble_hit(local_x, local_y) {
        shared().events.push_back(Event::BubbleClick);
        return;
    }

    let _ = scale;
    shared().events.push_back(Event::Click);
}

/* ---------- 文件拖放 ---------- */

/// 从拖放的 pasteboard 读出本地文件路径（Finder / 截图缩略图等 file-url）。
fn paths_from_drag(sender: &ProtocolObject<dyn NSDraggingInfo>) -> Vec<std::path::PathBuf> {
    let board = sender.draggingPasteboard();
    let classes = NSArray::from_slice(&[NSURL::class()]);
    // SAFETY: 传入 NSURL 类数组、无 options，符合 AppKit 约定。
    let Some(objects) = (unsafe { board.readObjectsForClasses_options(&classes, None) }) else {
        return Vec::new();
    };

    objects
        .iter()
        .filter_map(|object| object.downcast::<NSURL>().ok())
        .filter_map(|url| url.path().map(|p| p.to_string()))
        .map(std::path::PathBuf::from)
        .collect()
}

/// 拖放点落在环形第几个头像上。draggingLocation 是窗口坐标（左下原点、逻辑点），
/// paint 的命中测试用左上原点的窗口内坐标，这里做一次换算。
fn drag_hit(sender: &ProtocolObject<dyn NSDraggingInfo>) -> Option<usize> {
    let state = shared();
    let ring = state.scene.ring.as_ref()?;
    let location = sender.draggingLocation();

    // self.isFlipped()=true，draggingLocation 已是窗口左上原点的**逻辑点**；
    // 环形布局（avatar_center）同样是逻辑点，不能再除 scale，否则 Retina 上命中全偏
    let _ = state.scale;
    paint::avatar_hit(ring.peers.len(), location.x as f32, location.y as f32)
}

/* ---------- 工具 ---------- */

fn window() -> Option<Retained<NSWindow>> {
    WINDOW.with(|cell| cell.borrow().clone())
}

/// 全局光标，换成「左上原点」的逻辑点
fn cursor_top_left() -> (f32, f32) {
    let Some(mtm) = MainThreadMarker::new() else {
        return (0.0, 0.0);
    };
    let point = NSEvent::mouseLocation();
    (point.x as f32, (screen_height(mtm) - point.y) as f32)
}

fn screen_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::mainScreen(mtm)
        .map(|screen| screen.frame().size.height)
        .unwrap_or(900.0)
}

fn screen_scale(mtm: MainThreadMarker) -> f32 {
    NSScreen::mainScreen(mtm)
        .map(|screen| screen.backingScaleFactor() as f32)
        .filter(|scale| *scale > 0.0)
        .unwrap_or(1.0)
}

/// AppKit 的 frame 原点在左下角；`pos` 用左上角的逻辑点。
fn frame_of(pos: (f32, f32), side: f32, mtm: MainThreadMarker) -> NSRect {
    NSRect::new(
        NSPoint::new(
            pos.0 as f64,
            screen_height(mtm) - pos.1 as f64 - side as f64,
        ),
        NSSize::new(side as f64, side as f64),
    )
}

/// tiny-skia 是预乘 RGBA，直接拷进同格式的 CGBitmapContext。
fn cg_image(pixmap: &Pixmap) -> Option<CFRetained<CGImage>> {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    // SAFETY: CoreGraphics 常量。
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;

    // SAFETY: CoreGraphics 分配 width×height×4 字节，拷贝期间 context 存活。
    unsafe {
        let context = CGBitmapContextCreate(
            null_mut::<c_void>(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            info,
        )?;
        let data = CGBitmapContextGetData(Some(&context)).cast::<u8>();
        if data.is_null() {
            return None;
        }
        let stride = CGBitmapContextGetBytesPerRow(Some(&context));
        let row_bytes = width * 4;
        for (row, src) in pixmap.data().chunks_exact(row_bytes).enumerate() {
            // CGBitmapContext 的第 0 行在底部，tiny-skia 的第 0 行在顶部。
            copy_nonoverlapping(
                src.as_ptr(),
                data.add((height - 1 - row) * stride),
                width * 4,
            );
        }
        CGBitmapContextCreateImage(Some(&context))
    }
}
