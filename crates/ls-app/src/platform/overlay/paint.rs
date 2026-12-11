//! 分层窗口的软件绘制：把宠物与环形头像画成 premultiplied BGRA 位图。
//!
//! Windows 的 DXGI 交换链不向 DWM 透传 alpha（见 `platform::supports_window_alpha`），
//! iced 只能把窗口画成实心方块。桌宠因此改走 Win32 分层窗口（`super::win`），
//! 位图在这里用 tiny-skia 软件光栅化，逐像素 alpha 由 `UpdateLayeredWindow` 合成。
//!
//! 几何数据与 `windows::pet::art` 一一对应（同一份 96 单位 viewBox），
//! 只是这里直接产出像素，所以配色在本文件重贴一遍。

use std::f32::consts::TAU;

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, Pixmap, Point, Rect, Stroke, Transform};

use crate::pet::{Mood, Skin};

/// 宠物窗口边长（逻辑像素）
pub const PET: f32 = 96.0;
/// 环形展开后的窗口边长（逻辑像素）
pub const RING: f32 = 340.0;
/// 环形里头像的直径（逻辑像素）
pub const AVATAR: f32 = 44.0;
/// 头像圆心到环形中心的距离（逻辑像素）
pub const ORBIT: f32 = 80.0;
/// alpha 低于这个值的地方，鼠标点击要穿透到桌面
const PASS_THROUGH_ALPHA: u8 = 96;
/// 按下与抬起位移不超过这个值算点击（逻辑像素）
const CLICK_SLOP: f32 = 4.0;

#[derive(Debug, Clone)]
pub struct Scene {
    pub skin: Skin,
    pub mood: Mood,
    /// 动画相位（秒），由窗口线程推进
    pub phase: f32,
    /// 有未读时右上角画红点
    pub badge: bool,
    /// `Some` 时画环形展开
    pub ring: Option<Ring>,
    /// `Some` 时在头顶冒一个提示气泡
    pub bubble: Option<Bubble>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            skin: Skin::Kangaroo,
            mood: Mood::Idle,
            phase: 0.0,
            badge: false,
            ring: None,
            bubble: None,
        }
    }
}

/// 头顶气泡：发送人 + 内容，卡片里分两行显示。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bubble {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Default)]
pub struct Ring {
    pub peers: Vec<Peer>,
    /// 拖文件悬停高亮的头像下标（窗口线程本地注入，不来自 App）
    pub hover: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Peer {
    pub initial: String,
    pub online: bool,
}

/// 按场景光栅化一帧。`scale` 是设备像素比，位图边长 = 逻辑边长 × scale。
pub fn render(scene: &Scene, scale: f32) -> Pixmap {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    // 环形与气泡都要比宠物本身更大的画布
    let expanded = scene.ring.is_some() || scene.bubble.is_some();
    let logical = if expanded { RING } else { PET };
    let side = (logical * scale).round().max(1.0) as u32;

    let mut pixmap = Pixmap::new(side, side).expect("分层窗口位图尺寸必须为正");

    let pose = crate::pet::pose(scene.skin, scene.mood, scene.phase);

    let mut base = Transform::from_scale(scale, scale);

    if expanded {
        base = mul(base, Transform::from_translate((RING - PET) / 2.0, (RING - PET) / 2.0));
    }

    super::pet::draw(&mut pixmap, scene.skin, &pose, base);

    if let Some(ring) = &scene.ring {
        draw_ring(&mut pixmap, ring, scale);
    }

    if let Some(bubble) = &scene.bubble {
        draw_bubble(&mut pixmap, bubble, scale);
    }

    if scene.badge {
        super::pet::badge(&mut pixmap, base);
    }

    // 展开态（环形/气泡）：把透明像素垫到 alpha=1。
    // 分层窗口的命中测试会跳过 alpha=0 的像素——OLE 拖文件时鼠标经过
    // 宠物与头像之间的透明间隙就找不到本窗口，DragLeave 立刻把环收走；
    // alpha=1 不可见（1/255 不透明度）但可命中，拖动全程保持在窗口内。
    if expanded {
        for px in pixmap.data_mut().chunks_exact_mut(4) {
            if px[3] == 0 {
                px[3] = 1;
            }
        }
    }

    pixmap
}

/// tiny-skia 内部就是 premultiplied RGBA；分层窗口要 premultiplied BGRA。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn to_bgra(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());

    for pixel in pixmap.data().chunks_exact(4) {
        out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }

    out
}

/// 从 alpha 蒙版取一个像素（越界按透明算）
pub fn alpha_at(alpha: &[u8], width: u32, x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x as u32 >= width || (y as u32) >= alpha.len() as u32 / width.max(1) {
        return 0;
    }

    alpha[(y as usize) * width as usize + x as usize]
}

/// 透明处让点击落到桌面
pub fn pass_through(alpha: u8) -> bool {
    alpha < PASS_THROUGH_ALPHA
}

/// 环形里第 `index` 个头像的圆心（逻辑坐标）
pub fn avatar_center(index: usize, count: usize) -> (f32, f32) {
    let count = count.max(1) as f32;
    let angle = -std::f32::consts::FRAC_PI_2 + index as f32 * TAU / count;

    (
        RING / 2.0 + ORBIT * angle.cos(),
        RING / 2.0 + ORBIT * angle.sin(),
    )
}

/// 点在哪个头像上（逻辑坐标）
pub fn avatar_hit(count: usize, x: f32, y: f32) -> Option<usize> {
    for index in 0..count {
        let (cx, cy) = avatar_center(index, count);

        if (x - cx).powi(2) + (y - cy).powi(2) <= (AVATAR / 2.0).powi(2) {
            return Some(index);
        }
    }

    None
}

/// 按下与抬起的位移是否够不上拖动
pub fn is_click(from: (f32, f32), to: (f32, f32)) -> bool {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;

    (dx * dx + dy * dy).sqrt() <= CLICK_SLOP
}

/* ---------- 环形 ---------- */

fn draw_ring(pixmap: &mut Pixmap, ring: &Ring, scale: f32) {
    let count = ring.peers.len();
    let transform = Transform::from_scale(scale, scale);
    let radius = AVATAR / 2.0;

    for (index, peer) in ring.peers.iter().enumerate() {
        let (cx, cy) = avatar_center(index, count);

        // 深色玻璃底盘：桌面壁纸再花也不会吃掉首字符
        gfx::fill(pixmap, &gfx::circle(cx, cy, radius), (20, 23, 30, 236), transform);
        gfx::stroke(
            pixmap,
            &gfx::circle(cx, cy, radius - 0.8),
            1.6,
            (59, 130, 246, 168),
            transform,
        );

        super::text::draw(pixmap, &peer.initial, cx * scale, cy * scale, 18.0 * scale);

        // 拖文件悬停：亮绿色框线亮起
        if ring.hover == Some(index) {
            gfx::stroke(
                pixmap,
                &gfx::circle(cx, cy, radius + 2.2),
                2.6,
                (74, 222, 128, 255),
                transform,
            );
        }

        if peer.online {
            gfx::fill(
                pixmap,
                &gfx::circle(cx + 14.0, cy + 14.0, 5.0),
                (20, 23, 30, 255),
                transform,
            );
            gfx::fill(
                pixmap,
                &gfx::circle(cx + 14.0, cy + 14.0, 3.6),
                (34, 197, 94, 255),
                transform,
            );
        }
    }
}

/* ---------- 头顶气泡 ---------- */

/// 气泡卡片在 340 画布里的位置（逻辑坐标），水平居中于宠物头顶
const BUBBLE_LEFT: f32 = 85.0;
const BUBBLE_TOP: f32 = 4.0;
const BUBBLE_WIDTH: f32 = 170.0;
const BUBBLE_HEIGHT: f32 = 54.0;
const BUBBLE_RADIUS: f32 = 14.0;
/// 尾巴朝下指向宠物；点到尾巴也算点气泡
const BUBBLE_TAIL: f32 = 12.0;

/// 点是否落在气泡卡片上（逻辑坐标）
pub fn bubble_hit(x: f32, y: f32) -> bool {
    x >= BUBBLE_LEFT
        && x <= BUBBLE_LEFT + BUBBLE_WIDTH
        && y >= BUBBLE_TOP
        && y <= BUBBLE_TOP + BUBBLE_HEIGHT + BUBBLE_TAIL
}

fn draw_bubble(pixmap: &mut Pixmap, bubble: &Bubble, scale: f32) {
    let transform = Transform::from_scale(scale, scale);
    let card = (22, 25, 32, 240);
    let cx = BUBBLE_LEFT + BUBBLE_WIDTH / 2.0;

    // 底衬投影：让卡片从任意桌面壁纸上浮起来
    gfx::fill(
        pixmap,
        &gfx::round_rect(
            BUBBLE_LEFT - 1.0,
            BUBBLE_TOP + 3.0,
            BUBBLE_WIDTH + 2.0,
            BUBBLE_HEIGHT + 2.0,
            BUBBLE_RADIUS + 1.0,
        ),
        (0, 0, 0, 70),
        transform,
    );

    // 尾巴：朝下指着宠物头顶
    let mut builder = tiny_skia::PathBuilder::new();
    builder.move_to(cx - 9.0, BUBBLE_TOP + BUBBLE_HEIGHT - 6.0);
    builder.line_to(cx + 9.0, BUBBLE_TOP + BUBBLE_HEIGHT - 6.0);
    builder.line_to(cx, BUBBLE_TOP + BUBBLE_HEIGHT + BUBBLE_TAIL - 4.0);
    builder.close();
    if let Some(tail) = builder.finish() {
        gfx::fill(pixmap, &tail, card, transform);
    }

    // 卡片本体 + 高光描边
    gfx::fill(
        pixmap,
        &gfx::round_rect(BUBBLE_LEFT, BUBBLE_TOP, BUBBLE_WIDTH, BUBBLE_HEIGHT, BUBBLE_RADIUS),
        card,
        transform,
    );
    gfx::stroke(
        pixmap,
        &gfx::round_rect(
            BUBBLE_LEFT + 0.75,
            BUBBLE_TOP + 0.75,
            BUBBLE_WIDTH - 1.5,
            BUBBLE_HEIGHT - 1.5,
            BUBBLE_RADIUS - 0.75,
        ),
        1.5,
        (255, 255, 255, 46),
        transform,
    );

    // 两行：发送人（品牌蓝）+ 正文（亮白）
    let text_x = (BUBBLE_LEFT + 14.0) * scale;
    let text_w = (BUBBLE_WIDTH - 28.0) * scale;
    super::text::line(pixmap, &bubble.title, text_x, (BUBBLE_TOP + 15.0) * scale, 11.0 * scale, text_w, (122, 162, 255));
    super::text::line(pixmap, &bubble.body, text_x, (BUBBLE_TOP + 36.0) * scale, 13.0 * scale, text_w, (233, 237, 245));
}

/* ---------- 变换 ---------- */

/// 先应用 `inner`，再应用 `outer`
pub fn mul(outer: Transform, inner: Transform) -> Transform {
    Transform::from_row(
        outer.sx * inner.sx + outer.kx * inner.ky,
        outer.ky * inner.sx + outer.sy * inner.ky,
        outer.sx * inner.kx + outer.kx * inner.sy,
        outer.ky * inner.kx + outer.sy * inner.sy,
        outer.sx * inner.tx + outer.kx * inner.ty + outer.tx,
        outer.ky * inner.tx + outer.sy * inner.ty + outer.ty,
    )
}

/// 绕 (cx, cy) 旋转，弧度
pub fn rotate_about(cx: f32, cy: f32, radians: f32) -> Transform {
    let (sin, cos) = radians.sin_cos();

    Transform::from_row(
        cos,
        sin,
        -sin,
        cos,
        cx - cos * cx + sin * cy,
        cy - sin * cx - cos * cy,
    )
}

/// 画布级工具，`super::pet` 与环形共用
pub(crate) mod gfx {
    use super::*;

    pub type Rgba = (u8, u8, u8, u8);

    pub fn solid(color: Rgba) -> Paint<'static> {
        let mut paint = Paint::default();
        paint.set_color(tiny_skia::Color::from_rgba8(
            color.0, color.1, color.2, color.3,
        ));
        paint.anti_alias = true;
        paint
    }

    pub fn fill(pixmap: &mut Pixmap, path: &Path, color: Rgba, transform: Transform) {
        pixmap.fill_path(
            path,
            &solid(color),
            FillRule::Winding,
            transform,
            None,
        );
    }

    /// 线性渐变：端点跟着形状一起被 `transform` 映射
    pub fn fill_gradient(
        pixmap: &mut Pixmap,
        path: &Path,
        span: ((f32, f32), (f32, f32)),
        colors: (Rgba, Rgba),
        transform: Transform,
    ) {
        let stops = vec![
            tiny_skia::GradientStop::new(0.0, color_of(colors.0)),
            tiny_skia::GradientStop::new(1.0, color_of(colors.1)),
        ];

        let Some(shader) = tiny_skia::LinearGradient::new(
            Point::from_xy(span.0.0, span.0.1),
            Point::from_xy(span.1.0, span.1.1),
            stops,
            tiny_skia::SpreadMode::Pad,
            transform,
        ) else {
            return;
        };

        let mut paint = Paint::default();
        paint.shader = shader;
        paint.anti_alias = true;

        pixmap.fill_path(path, &paint, FillRule::Winding, transform, None);
    }

    fn color_of(color: Rgba) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(color.0, color.1, color.2, color.3)
    }

    pub fn stroke(pixmap: &mut Pixmap, path: &Path, width: f32, color: Rgba, transform: Transform) {
        let mut stroke = Stroke::default();
        stroke.width = width;
        stroke.line_cap = LineCap::Round;
        stroke.line_join = LineJoin::Round;

        pixmap.stroke_path(path, &solid(color), &stroke, transform, None);
    }

    pub fn circle(cx: f32, cy: f32, radius: f32) -> Path {
        let mut builder = tiny_skia::PathBuilder::new();
        builder.push_circle(cx, cy, radius);

        builder.finish().expect("圆的路径必须非空")
    }

    pub fn oval(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
        let mut builder = tiny_skia::PathBuilder::new();
        let rect = Rect::from_ltrb(cx - rx, cy - ry, cx + rx, cy + ry).expect("椭圆外框必须有效");
        builder.push_oval(rect);

        builder.finish().expect("椭圆的路径必须非空")
    }

    /// 圆角矩形
    pub fn round_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Path {
        const KAPPA: f32 = 0.552_284_8;

        let radius = radius.min(width / 2.0).min(height / 2.0);
        let curve = radius * KAPPA;
        let right = x + width;
        let bottom = y + height;

        let mut builder = tiny_skia::PathBuilder::new();

        builder.move_to(x + radius, y);
        builder.line_to(right - radius, y);
        builder.cubic_to(
            right - radius + curve,
            y,
            right,
            y + radius - curve,
            right,
            y + radius,
        );
        builder.line_to(right, bottom - radius);
        builder.cubic_to(
            right,
            bottom - radius + curve,
            right - radius + curve,
            bottom,
            right - radius,
            bottom,
        );
        builder.line_to(x + radius, bottom);
        builder.cubic_to(
            x + radius - curve,
            bottom,
            x,
            bottom - radius + curve,
            x,
            bottom - radius,
        );
        builder.line_to(x, y + radius);
        builder.cubic_to(x, y + radius - curve, x + radius - curve, y, x + radius, y);
        builder.close();

        builder.finish().expect("圆角矩形路径必须非空")
    }

    /// 从起点开始的一串三次贝塞尔
    pub fn curved(start: (f32, f32), curves: &[[f32; 6]]) -> Path {
        let mut builder = tiny_skia::PathBuilder::new();
        builder.move_to(start.0, start.1);

        for curve in curves {
            builder.cubic_to(curve[0], curve[1], curve[2], curve[3], curve[4], curve[5]);
        }

        builder.close();

        builder.finish().expect("曲线的路径必须非空")
    }

    pub fn line(from: (f32, f32), to: (f32, f32)) -> Path {
        let mut builder = tiny_skia::PathBuilder::new();
        builder.move_to(from.0, from.1);
        builder.line_to(to.0, to.1);

        builder.finish().expect("直线路径必须非空")
    }

    /// 以竖直方向压扁来表现眨眼
    pub fn squash(outer: Transform, cx: f32, cy: f32, sy: f32) -> Transform {
        mul(
            outer,
            mul(
                Transform::from_translate(cx, cy),
                mul(
                    Transform::from_scale(1.0, sy),
                    Transform::from_translate(-cx, -cy),
                ),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(skin: Skin) -> Scene {
        Scene {
            skin,
            ..Scene::default()
        }
    }

    #[test]
    fn pet_corners_are_transparent() {
        for skin in Skin::ALL {
            let pixmap = render(&scene(skin), 1.0);
            let width = pixmap.width();

            for (x, y) in [(0, 0), (width as i32 - 1, 0), (0, width as i32 - 1)] {
                let alpha = pixmap.pixel(x as u32, y as u32).unwrap().alpha();
                assert_eq!(alpha, 0, "{skin:?} 的 ({x},{y}) 应该是透明的");
            }
        }
    }

    #[test]
    fn pet_body_covers_the_center() {
        for skin in Skin::ALL {
            let pixmap = render(&scene(skin), 1.0);
            let alpha = pixmap.pixel(48, 48).unwrap().alpha();
            assert!(alpha > 200, "{skin:?} 中心应当不透明，实际 alpha={alpha}");
        }
    }

    #[test]
    fn pixels_are_premultiplied() {
        let bytes = to_bgra(&render(&scene(Skin::Kangaroo), 1.0));

        for pixel in bytes.chunks_exact(4) {
            let alpha = pixel[3];
            assert!(pixel[0] <= alpha, "B 通道没有预乘：{pixel:?}");
            assert!(pixel[1] <= alpha, "G 通道没有预乘：{pixel:?}");
            assert!(pixel[2] <= alpha, "R 通道没有预乘：{pixel:?}");
        }
    }

    #[test]
    fn high_dpi_scale_changes_bitmap_size() {
        let pixmap = render(&scene(Skin::Whale), 1.5);
        assert_eq!(pixmap.width(), 144);
    }

    #[test]
    fn ring_corners_are_transparent() {
        let scene = Scene {
            ring: Some(Ring {
                peers: (0..4)
                    .map(|index| Peer {
                        initial: format!("{index}"),
                        online: true,
                    })
                    .collect(),
                hover: None,
            }),
            ..Scene::default()
        };

        let pixmap = render(&scene, 1.0);
        assert_eq!(pixmap.width(), RING as u32);
        // 展开态会把 alpha=0 垫成 1 以便命中（肉眼不可见）
        assert!(
            pixmap.pixel(0, 0).unwrap().alpha() <= 1,
            "环形四角必须透明"
        );
        assert!(
            pixmap.pixel(170, 170).unwrap().alpha() > 200,
            "环形中心应当是宠物本体"
        );
    }

    #[test]
    fn bubble_card_is_opaque_inside_and_clear_outside() {
        let scene = Scene {
            bubble: Some(Bubble {
                title: "小王".into(),
                body: "这是一段很长很长的消息用来验证超宽时会不会省略后面的内容".into(),
            }),
            ..Scene::default()
        };

        let pixmap = render(&scene, 1.0);

        assert!(
            pixmap.pixel(170, 30).unwrap().alpha() > 200,
            "卡片中心应当不透明"
        );
        // 展开态会把 alpha=0 垫成 1 以便命中（肉眼不可见）
        assert!(
            pixmap.pixel(0, 0).unwrap().alpha() <= 1,
            "画布四角必须透明"
        );
        assert!(
            pixmap.pixel(60, 30).unwrap().alpha() <= 1,
            "卡片左侧外应透明"
        );
    }

    #[test]
    fn bubble_hit_matches_card_bounds() {
        assert!(bubble_hit(170.0, 30.0), "卡片中心应可点击");
        assert!(bubble_hit(170.0, 60.0), "尾巴应可点击");
        assert!(!bubble_hit(70.0, 30.0), "卡片左侧外不应命中");
        assert!(!bubble_hit(170.0, 80.0), "尾巴下方外不应命中");
    }

    #[test]
    fn ring_draws_avatar_discs() {
        let scene = Scene {
            ring: Some(Ring {
                peers: vec![Peer {
                    initial: "很".into(),
                    online: true,
                }],
                hover: None,
            }),
            ..Scene::default()
        };

        let pixmap = render(&scene, 1.0);
        let (cx, cy) = avatar_center(0, 1);
        let alpha = pixmap.pixel(cx as u32, cy as u32).unwrap().alpha();

        assert!(alpha > 200, "头像底盘应当可见，实际 alpha={alpha}");
    }

    #[test]
    fn transparent_pixels_pass_clicks_through() {
        assert!(pass_through(0), "全透明处必须放过点击");
        assert!(!pass_through(255), "不透明处必须接住点击");
    }

    #[test]
    fn drop_hit_maps_screen_point_to_avatar() {
        // 与 win.rs 的 drop_hit 同一套公式（屏幕物理点 → 逻辑点）；state 是私有的，测试放这里
        struct State {
            pos: (f32, f32),
            scale: f32,
        }

        fn drop_hit(state: &State, count: usize, screen: (f32, f32)) -> Option<usize> {
            avatar_hit(
                count,
                (screen.0 - state.pos.0) / state.scale,
                (screen.1 - state.pos.1) / state.scale,
            )
        }

        let state = State {
            pos: (100.0, 100.0),
            scale: 2.0,
        };
        let (x, y) = avatar_center(2, 4);
        let hit = drop_hit(&state, 4, (100.0 + x * 2.0, 100.0 + y * 2.0));
        assert_eq!(hit, Some(2), "屏幕坐标换算后应命中第三个头像");
        assert_eq!(drop_hit(&state, 4, (100.0, 100.0)), None, "左上角不是头像");
    }

    #[test]
    fn avatar_hit_test_matches_layout() {
        let (x, y) = avatar_center(1, 4);
        assert_eq!(avatar_hit(4, x, y), Some(1), "点中第二个头像");
        assert_eq!(avatar_hit(4, 170.0, 170.0), None, "中心是宠物，不是头像");
    }

    #[test]
    fn tiny_moves_are_still_clicks() {
        assert!(is_click((10.0, 10.0), (12.0, 11.0)));
        assert!(!is_click((10.0, 10.0), (30.0, 10.0)));
    }

    #[test]
    fn transform_composition_applies_inner_first() {
        let outer = Transform::from_scale(2.0, 2.0);
        let inner = Transform::from_translate(1.0, 1.0);
        let mut point = Point::from_xy(0.0, 0.0);
        mul(outer, inner).map_point(&mut point);

        assert_eq!((point.x, point.y), (2.0, 2.0));
    }

    #[test]
    fn rotate_about_keeps_the_pivot_fixed() {
        let mut point = Point::from_xy(10.0, 20.0);
        rotate_about(10.0, 20.0, 0.7).map_point(&mut point);

        assert!((point.x - 10.0).abs() < 0.001 && (point.y - 20.0).abs() < 0.001);
    }
}
