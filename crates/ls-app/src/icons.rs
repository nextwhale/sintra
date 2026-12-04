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
use std::sync::{Arc, OnceLock};

use nsh_core::color::Rgba;
use nsh_core::element::desktop::displays;
use nsh_core::element::{ImageSrc, image};
use nsh_core::geometry::{px, size};
use nsh_core::prelude::*;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

/// 二维码图案的坐标系边长
const VIEW: f32 = 24.0;
/// 超采样倍数：位图先按双倍尺寸画，显示时再缩，边缘才不毛
const SUPERSAMPLE: f32 = 2.0;

/// 系统图标字体（Win10/11 都自带）
const ICON_FONTS: [&str; 2] = [
    "C:/Windows/Fonts/segmdl2.ttf",
    "C:/Windows/Fonts/SegoeIcons.ttf",
];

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
    /// 最近（时钟）
    Clock,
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
            Icon::Settings => Some('\u{E713}'),
            Icon::Clock => Some('\u{E823}'),
            Icon::Qr => None,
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
    static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();

    BYTES
        .get_or_init(|| ICON_FONTS.iter().find_map(|path| std::fs::read(path).ok()))
        .as_ref()
}

/* ---------- 栅格化 ---------- */

fn raster(kind: Icon, side: u32, color: Rgba) -> Vec<u8> {
    match kind.glyph() {
        Some(glyph) => from_font(glyph, side, color),
        None => from_vector(kind, side, color),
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

/// 二维码：MDL2 没有，用 tiny-skia 画（三个定位角 + 数据点）
fn from_vector(_kind: Icon, side: u32, color: Rgba) -> Vec<u8> {
    let mut pixmap = Pixmap::new(side, side).expect("图标位图边长必须为正");
    let scale = side as f32 / VIEW;

    let [r, g, b, a] = bytes_of(color);
    let mut paint = Paint::default();
    paint.set_color(tiny_skia::Color::from_rgba8(r, g, b, a));
    paint.anti_alias = true;

    let t = Transform::from_scale(scale, scale);

    // 三个定位角用「外方套内方」挖空成细框，线宽和 MDL2 的笔画对齐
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

    straight(&pixmap)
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

    const ALL: [Icon; 8] = [
        Icon::Send,
        Icon::File,
        Icon::Star,
        Icon::StarOn,
        Icon::Back,
        Icon::Qr,
        Icon::Settings,
        Icon::Clock,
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
