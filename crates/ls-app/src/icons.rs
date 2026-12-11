//! 按钮前的图标：走系统自带的 **Segoe MDL2 Assets** 图标字体，用 swash 栅格化成 RGBA。
//!
//! 手绘折线在 10px 上下必然糊，图标字体则是按 UI 网格设计的，任意尺寸都干净；
//! 而且它随 Windows 自带，不引入任何依赖（swash 桌宠本来就在用）。
//! 只有二维码这枚 MDL2 没有，继续用 tiny-skia 画。
//!
//! NSH 的 `image(ImageSrc::rgba(..))` 收直通 RGBA，所以颜色直接给 rgb，
//! 覆盖度给 alpha。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use nsh_core::color::Rgba;
use nsh_core::element::desktop::displays;
use nsh_core::element::{ImageSrc, image};
use nsh_core::geometry::{px, size};
use nsh_core::prelude::*;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// 二维码图案的坐标系边长
const VIEW: f32 = 24.0;
/// 超采样倍数：位图先按双倍尺寸画，显示时再缩，边缘才不毛
const SUPERSAMPLE: f32 = 2.0;

/// 系统图标字体（Win10/11 都自带；其他平台走下面的矢量回退）
#[cfg(target_os = "windows")]
const ICON_FONTS: [&str; 2] = [
    "C:/Windows/Fonts/segmdl2.ttf",
    "C:/Windows/Fonts/SegoeIcons.ttf",
];

#[cfg(not(target_os = "windows"))]
const ICON_FONTS: [&str; 0] = [];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    /// 发送（纸飞机）
    Send,
    /// 发送文件（文档）
    File,
    /// 收藏（空心星）
    Star,
    /// 已收藏（实心星）
    StarOn,
    /// 返回（左箭头）
    Back,
    /// 二维码（MDL2 没有，自己画）
    Qr,
    /// 设置（齿轮）
    Settings,
    /// 消息（对话气泡）
    Chat,
    /// 联系人（两个人）
    Contacts,
    /// 关闭（叉号）
    Close,
    /// 最近（时钟）
    Clock,
    /// 列表视图（自绘）
    List,
    /// 发送成功（彩色圆底 + 白色勾，双色不走字体）
    Sent,
    /// 发送失败/被拒（彩色圆底 + 白色叉，双色不走字体）
    Failed,
    /// 头像徽标：电脑（自绘，小尺寸字体字形会糊）
    Pc,
    /// 头像徽标：手机
    Phone,
    /// 头像徽标：平板
    Pad,
    /// 发送文件（托盘 + 向上箭头，自绘）
    SendFile,
    /// 手动重试补发（带缺口的旋转圆环 + 箭头，自绘）
    Retry,
}

impl Icon {
    /// 在 Segoe MDL2 Assets 里的码位；二维码没有码位
    fn glyph(self) -> Option<char> {
        match self {
            Icon::Send => Some('\u{E724}'),
            Icon::File => Some('\u{E7C3}'),
            Icon::Star => Some('\u{E734}'),
            Icon::StarOn => Some('\u{E735}'),
            Icon::Back => Some('\u{E72B}'),
            // 设置改用自绘齿盘：Windows 的 MDL2 齿轮与 macOS 矢量版外形差太多
            Icon::Settings
            | Icon::Chat
            | Icon::Contacts
            | Icon::Close => None,
            Icon::Clock => Some('\u{E823}'),
            // 双色徽标必须自绘；设备徽标太小，字体字形在这个尺寸会糊
            Icon::Qr
            | Icon::List
            | Icon::Sent
            | Icon::Failed
            | Icon::Pc
            | Icon::Phone
            | Icon::Pad
            | Icon::SendFile
            | Icon::Retry => None,
        }
    }
}

/// 一枚图标，`side` 是界面上的边长（逻辑点）
pub fn icon(kind: Icon, side: f32, color: Rgba) -> impl IntoElement {
    let dpr = displays()
        .first()
        .map(|display| display.scale_factor)
        .filter(|scale| *scale > 0.0)
        .unwrap_or(1.0);

    let pixels = (side * dpr * SUPERSAMPLE).round().max(1.0) as u32;
    let rgba = bitmap(kind, pixels, color);

    image(ImageSrc::rgba(pixels, pixels, rgba).size(size(px(side), px(side))))
        .w(px(side))
        .h(px(side))
}

thread_local! {
    /// 同一枚图标、同一尺寸、同一颜色只栅格化一次
    static CACHE: RefCell<HashMap<(Icon, u32, [u8; 4]), Arc<[u8]>>> = RefCell::new(HashMap::new());
}

fn bitmap(kind: Icon, pixels: u32, color: Rgba) -> Arc<[u8]> {
    let key = (kind, pixels, bytes_of(color));

    CACHE.with(|cache| {
        cache
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| Arc::from(raster(kind, pixels, color)))
            .clone()
    })
}

fn bytes_of(color: Rgba) -> [u8; 4] {
    [
        channel(color.r),
        channel(color.g),
        channel(color.b),
        channel(color.a),
    ]
}

fn channel(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn font_bytes() -> Option<&'static Vec<u8>> {
    static BYTES: LazyLock<Option<Vec<u8>>> =
        LazyLock::new(|| ICON_FONTS.iter().find_map(|path| std::fs::read(path).ok()));

    BYTES.as_ref()
}

/* ---------- 栅格化 ---------- */

fn raster(kind: Icon, side: u32, color: Rgba) -> Vec<u8> {
    if let (Some(glyph), Some(_)) = (kind.glyph(), font_bytes()) {
        from_font(glyph, side, color)
    } else {
        from_vector(kind, side, color)
    }
}

/// 用图标字体出图：字形按墨迹居中到正方形里
fn from_font(glyph: char, side: u32, color: Rgba) -> Vec<u8> {
    let mut pixels = vec![0u8; (side * side * 4) as usize];
    let Some(bytes) = font_bytes() else {
        return pixels;
    };
    let Some(font) = FontRef::from_index(bytes, 0) else {
        return pixels;
    };

    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(side as f32).build();

    let Some(image) =
        Render::new(&[Source::Outline]).render(&mut scaler, font.charmap().map(glyph))
    else {
        return pixels;
    };

    let width = image.placement.width;
    let height = image.placement.height;
    let x0 = (side as i32 - width as i32) / 2;
    let y0 = (side as i32 - height as i32) / 2;
    let [r, g, b, a] = bytes_of(color);

    for row in 0..height as i32 {
        let y = y0 + row;

        if y < 0 || y >= side as i32 {
            continue;
        }

        for column in 0..width as i32 {
            let x = x0 + column;

            if x < 0 || x >= side as i32 {
                continue;
            }

            let coverage = image.data[(row as u32 * width + column as u32) as usize];

            if coverage == 0 {
                continue;
            }

            let index = ((y as u32 * side + x as u32) * 4) as usize;
            let alpha = (u32::from(coverage) * u32::from(a) / 255) as u8;

            pixels[index] = r;
            pixels[index + 1] = g;
            pixels[index + 2] = b;
            pixels[index + 3] = alpha;
        }
    }

    pixels
}

/// 矢量回退：macOS 没有 Segoe MDL2，图标全部用 tiny-skia 画。
fn from_vector(kind: Icon, side: u32, color: Rgba) -> Vec<u8> {
    let mut pixmap = Pixmap::new(side, side).expect("图标位图边长必须为正");
    let scale = side as f32 / VIEW;

    let [r, g, b, a] = bytes_of(color);
    let mut paint = Paint::default();
    paint.set_color(tiny_skia::Color::from_rgba8(r, g, b, a));
    paint.anti_alias = true;

    let t = Transform::from_scale(scale, scale);
    let stroke = Stroke {
        width: 2.0,
        ..Stroke::default()
    };

    match kind {
        Icon::Qr => {
            for (x, y) in [(3.3, 3.3), (14.3, 3.3), (3.3, 14.3)] {
                if let Some(path) = frame(x, y, 6.4, 3.6) {
                    pixmap.fill_path(&path, &paint, FillRule::EvenOdd, t, None);
                }
            }
            for (x, y) in [(14.2, 14.2), (18.4, 14.2), (14.2, 18.4)] {
                if let Some(path) = rect(x, y, 2.0) {
                    pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
                }
            }
        }
        Icon::Send => {
            let mut builder = PathBuilder::new();
            builder.move_to(3.0, 11.0);
            builder.line_to(21.0, 3.0);
            builder.line_to(13.0, 21.0);
            builder.line_to(11.0, 13.0);
            builder.close();
            if let Some(path) = builder.finish() {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }
        }
        Icon::File => {
            let mut builder = PathBuilder::new();
            builder.move_to(5.0, 2.5);
            builder.line_to(15.0, 2.5);
            builder.line_to(19.0, 6.5);
            builder.line_to(19.0, 21.5);
            builder.line_to(5.0, 21.5);
            builder.close();
            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
            if let Some(path) = line(15.0, 2.5, 15.0, 6.5) {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Star | Icon::StarOn => {
            let Some(path) = star() else {
                return straight(&pixmap);
            };
            if kind == Icon::StarOn {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            } else {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Back => {
            for path in [
                line(21.0, 12.0, 4.0, 12.0),
                line(11.0, 5.0, 4.0, 12.0),
                line(11.0, 19.0, 4.0, 12.0),
            ]
            .into_iter()
            .flatten()
            {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Settings => {
            // 八齿齿盘 + 中心孔，用 EvenOdd 一次挖空
            let mut builder = PathBuilder::new();
            const TEETH: usize = 8;

            for i in 0..TEETH * 2 {
                let angle = -std::f32::consts::FRAC_PI_2
                    + i as f32 * std::f32::consts::PI / TEETH as f32;
                let radius = if i % 2 == 0 { 10.5 } else { 8.2 };
                let x = 12.0 + radius * angle.cos();
                let y = 12.0 + radius * angle.sin();

                if i == 0 {
                    builder.move_to(x, y);
                } else {
                    builder.line_to(x, y);
                }
            }
            builder.close();
            builder.push_circle(12.0, 12.0, 3.4);

            if let Some(path) = builder.finish() {
                pixmap.fill_path(&path, &paint, FillRule::EvenOdd, t, None);
            }
        }
        Icon::Chat => {
            // 圆角对话气泡 + 左下小尾巴
            let mut builder = PathBuilder::new();
            builder.move_to(5.0, 4.0);
            builder.quad_to(3.0, 4.0, 3.0, 6.0);
            builder.line_to(3.0, 15.0);
            builder.quad_to(3.0, 17.0, 5.0, 17.0);
            builder.line_to(6.5, 17.0);
            builder.line_to(6.5, 21.0);
            builder.line_to(11.0, 17.0);
            builder.line_to(19.0, 17.0);
            builder.quad_to(21.0, 17.0, 21.0, 15.0);
            builder.line_to(21.0, 6.0);
            builder.quad_to(21.0, 4.0, 19.0, 4.0);
            builder.close();

            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Contacts => {
            // 两个人：后面的人压淡一档做出前后层次，实心轮廓小尺寸也认得清
            let mut faint = Paint::default();
            faint.set_color(tiny_skia::Color::from_rgba8(r, g, b, (a as f32 * 0.55) as u8));
            faint.anti_alias = true;

            let mut head2 = PathBuilder::new();
            head2.push_circle(16.6, 8.6, 2.7);
            if let Some(path) = head2.finish() {
                pixmap.fill_path(&path, &faint, FillRule::Winding, t, None);
            }

            let mut body2 = PathBuilder::new();
            body2.move_to(16.0, 19.8);
            body2.cubic_to(16.0, 15.6, 18.0, 13.8, 19.8, 14.1);
            body2.cubic_to(21.6, 14.4, 22.4, 16.6, 22.4, 19.8);
            body2.close();
            if let Some(path) = body2.finish() {
                pixmap.fill_path(&path, &faint, FillRule::Winding, t, None);
            }

            // 前面的人：头 + 肩
            let mut head = PathBuilder::new();
            head.push_circle(9.0, 8.2, 3.6);
            if let Some(path) = head.finish() {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }

            let mut body = PathBuilder::new();
            body.move_to(2.6, 19.8);
            body.cubic_to(2.6, 15.0, 5.4, 13.2, 9.0, 13.2);
            body.cubic_to(12.6, 13.2, 15.4, 15.0, 15.4, 19.8);
            body.close();
            if let Some(path) = body.finish() {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }
        }
        Icon::Close => {
            for path in [line(6.5, 6.5, 17.5, 17.5), line(17.5, 6.5, 6.5, 17.5)]
                .into_iter()
                .flatten()
            {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Clock => {
            let mut builder = PathBuilder::new();
            builder.push_circle(12.0, 12.0, 9.0);
            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
            if let Some(path) = line(12.0, 12.0, 12.0, 6.5) {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
            if let Some(path) = line(12.0, 12.0, 16.5, 14.0) {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::List => {
            for y in [6.5, 12.0, 17.5] {
                if let Some(path) = line(7.0, y, 17.0, y) {
                    pixmap.stroke_path(&path, &paint, &stroke, t, None);
                }
            }
        }
        // 发送文件：托盘 + 向上箭头（传递/上传的通用语义）
        Icon::SendFile => {
            for path in [
                line(4.0, 14.0, 4.0, 19.5),
                line(4.0, 19.5, 20.0, 19.5),
                line(20.0, 19.5, 20.0, 14.0),
                line(12.0, 16.5, 12.0, 4.0),
                line(12.0, 4.0, 7.5, 8.5),
                line(12.0, 4.0, 16.5, 8.5),
            ]
            .into_iter()
            .flatten()
            {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Pc => {
            let mut builder = PathBuilder::new();
            builder.move_to(4.0, 5.0);
            builder.line_to(20.0, 5.0);
            builder.line_to(20.0, 16.0);
            builder.line_to(4.0, 16.0);
            builder.close();
            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
            for path in [line(12.0, 16.0, 12.0, 19.5), line(7.5, 19.5, 16.5, 19.5)]
                .into_iter()
                .flatten()
            {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Phone => {
            let mut builder = PathBuilder::new();
            if let Some(rect) = tiny_skia::Rect::from_ltrb(8.0, 2.5, 16.0, 21.5) {
                builder.push_rect(rect);
            }
            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
            if let Some(path) = line(10.5, 18.5, 13.5, 18.5) {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
        }
        Icon::Pad => {
            let mut builder = PathBuilder::new();
            if let Some(rect) = tiny_skia::Rect::from_ltrb(2.5, 5.0, 21.5, 19.0) {
                builder.push_rect(rect);
            }
            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, t, None);
            }
            if let Some(path) = circle(12.0, 16.2, 0.9) {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }
        }
        // 重试：缺口圆环 + 切向箭头，「转一圈再发」
        Icon::Retry => {
            let (cx, cy, r) = (12.0f32, 12.0f32, 8.5f32);
            let start = 0.7f32;
            let end = std::f32::consts::TAU - 0.45;
            let mut builder = PathBuilder::new();

            for i in 0..=40 {
                let a = start + (end - start) * i as f32 / 40.0;
                let x = cx + r * a.cos();
                let y = cy + r * a.sin();

                if i == 0 {
                    builder.move_to(x, y);
                } else {
                    builder.line_to(x, y);
                }
            }

            let ring_stroke = Stroke {
                width: 2.2,
                line_cap: tiny_skia::LineCap::Round,
                ..Stroke::default()
            };

            if let Some(path) = builder.finish() {
                pixmap.stroke_path(&path, &paint, &ring_stroke, t, None);
            }

            // 箭头在圆环起点，指向角度增大的切线方向
            let px = cx + r * start.cos();
            let py = cy + r * start.sin();
            let (tx, ty) = (-start.sin(), start.cos());
            let mut head = PathBuilder::new();
            head.move_to(px + tx * 3.6, py + ty * 3.6);
            head.line_to(px + ty * 2.3 - tx * 1.2, py - tx * 2.3 - ty * 1.2);
            head.line_to(px - ty * 2.3 - tx * 1.2, py + tx * 2.3 - ty * 1.2);
            head.close();

            if let Some(path) = head.finish() {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }
        }
        // 徽标：color 当圆底色，符号固定白色
        Icon::Sent | Icon::Failed => {
            if let Some(path) = circle(12.0, 12.0, 11.0) {
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }

            let mut white = Paint::default();
            white.set_color(tiny_skia::Color::WHITE);
            white.anti_alias = true;

            let tick = Stroke {
                width: 2.6,
                line_cap: tiny_skia::LineCap::Round,
                ..Stroke::default()
            };

            let strokes: [Option<tiny_skia::Path>; 2] = if kind == Icon::Sent {
                [line(7.0, 12.6, 10.6, 16.0), line(10.6, 16.0, 17.2, 8.6)]
            } else {
                [line(8.4, 8.4, 15.6, 15.6), line(15.6, 8.4, 8.4, 15.6)]
            };

            for path in strokes.into_iter().flatten() {
                pixmap.stroke_path(&path, &white, &tick, t, None);
            }
        }
    }

    straight(&pixmap)
}

fn line(x1: f32, y1: f32, x2: f32, y2: f32) -> Option<tiny_skia::Path> {
    let mut builder = PathBuilder::new();
    builder.move_to(x1, y1);
    builder.line_to(x2, y2);
    builder.finish()
}

fn circle(cx: f32, cy: f32, radius: f32) -> Option<tiny_skia::Path> {
    let mut builder = PathBuilder::new();
    builder.push_circle(cx, cy, radius);
    builder.finish()
}

fn star() -> Option<tiny_skia::Path> {
    let mut builder = PathBuilder::new();
    for i in 0..10 {
        let radius = if i % 2 == 0 { 10.0 } else { 4.5 };
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let x = 12.0 + radius * angle.cos();
        let y = 12.0 + radius * angle.sin();
        if i == 0 {
            builder.move_to(x, y);
        } else {
            builder.line_to(x, y);
        }
    }
    builder.close();
    builder.finish()
}

fn rect(x: f32, y: f32, side: f32) -> Option<tiny_skia::Path> {
    let mut builder = PathBuilder::new();
    push_rect(&mut builder, x, y, side);
    builder.finish()
}

/// 方框：外方套内方，奇偶规则挖空中间
fn frame(x: f32, y: f32, outer: f32, inner: f32) -> Option<tiny_skia::Path> {
    let inset = (outer - inner) / 2.0;
    let mut builder = PathBuilder::new();

    push_rect(&mut builder, x, y, outer);
    push_rect(&mut builder, x + inset, y + inset, inner);

    builder.finish()
}

fn push_rect(builder: &mut PathBuilder, x: f32, y: f32, side: f32) {
    builder.move_to(x, y);
    builder.line_to(x + side, y);
    builder.line_to(x + side, y + side);
    builder.line_to(x, y + side);
    builder.close();
}

/// tiny-skia 内部是预乘 RGBA，NSH 的 `ImageSrc::rgba` 要直通
fn straight(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());

    for pixel in pixmap.data().chunks_exact(4) {
        let alpha = pixel[3];

        if alpha == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);

            continue;
        }

        out.extend_from_slice(&[
            unpremultiply(pixel[0], alpha),
            unpremultiply(pixel[1], alpha),
            unpremultiply(pixel[2], alpha),
            alpha,
        ]);
    }

    out
}

fn unpremultiply(value: u8, alpha: u8) -> u8 {
    let straight = (u32::from(value) * 255 + u32::from(alpha) / 2) / u32::from(alpha);

    straight.min(255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 15] = [
        Icon::Send,
        Icon::File,
        Icon::Star,
        Icon::StarOn,
        Icon::Back,
        Icon::Qr,
        Icon::Settings,
        Icon::Clock,
        Icon::Sent,
        Icon::Failed,
        Icon::Pc,
        Icon::Phone,
        Icon::Pad,
        Icon::SendFile,
        Icon::Retry,
    ];

    fn white() -> Rgba {
        nsh_core::color::rgb(0xffffff)
    }

    #[test]
    fn every_icon_draws_inside_its_box() {
        let side = 32;

        for icon in ALL {
            let pixels = raster(icon, side, white());

            assert_eq!(
                pixels.len() as u32,
                side * side * 4,
                "{icon:?} 位图长度不对"
            );

            let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];

            for (x, y) in [(0, 0), (side - 1, 0), (0, side - 1)] {
                assert_eq!(alpha(x, y), 0, "{icon:?} 的 ({x},{y}) 应该是透明的");
            }

            let covered = pixels.chunks_exact(4).filter(|pixel| pixel[3] > 0).count();

            assert!(
                covered > (side * side) as usize / 40,
                "{icon:?} 只画出了 {covered} 个像素，太小"
            );
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn settings_icon_is_a_filled_gear_with_hollow_center() {
        let side = 32;
        let pixels = raster(Icon::Settings, side, white());
        let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
        let covered = pixels.chunks_exact(4).filter(|pixel| pixel[3] > 0).count();
        assert!(
            covered > (side * side) as usize / 3,
            "齿轮应是实心齿盘，当前只有 {covered} 像素"
        );
        assert_eq!(alpha(16, 16), 0, "齿轮中心应镂空");
    }

    #[test]
    fn colors_come_out_straight() {
        // 实心星的最深处必须仍是纯色，反预乘/合成不能把颜色压暗
        let pixels = raster(Icon::StarOn, 32, white());
        let mut brightest = 0;

        for pixel in pixels.chunks_exact(4) {
            if pixel[3] == 255 {
                brightest = brightest.max(pixel[0]);
            }
        }

        assert_eq!(brightest, 255);
    }

    #[test]
    fn bitmaps_are_cached() {
        let first = bitmap(Icon::Send, 24, white());
        let second = bitmap(Icon::Send, 24, white());
        let bigger = bitmap(Icon::Send, 48, white());

        assert!(Arc::ptr_eq(&first, &second), "同尺寸同颜色应命中缓存");
        assert!(!Arc::ptr_eq(&first, &bigger), "不同尺寸应是另一份");
    }
}
