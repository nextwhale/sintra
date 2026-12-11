//! 内置头像：20 枚简单脸谱（4 组底色 × 5 种脸型），随广播分发编号。
//!
//! 0 不在这里——0 表示「未设置」，按昵称首字符画头像（见 widgets::avatar）。
//! 与 icons.rs 同一套工艺：tiny-skia 栅格化成直通 RGBA，双倍超采样防毛边；
//! 代码即资产，不往安装包里塞图片文件。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use nsh_core::element::desktop::displays;
use nsh_core::element::{ImageSrc, image};
use nsh_core::geometry::{px, size};
use nsh_core::prelude::*;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// 内置头像总数（编号 1..=COUNT）
pub const COUNT: u8 = 20;

/// 超采样倍数：与 icons.rs 一致，位图先画大再缩，边缘才不毛
const SUPERSAMPLE: f32 = 2.0;

/// 4 组底色，从 0 号调色板轮转
const PALETTES: [[f32; 3]; 4] = [
    [0.976, 0.451, 0.086], // #F97316 橙
    [0.231, 0.510, 0.965], // #3B82F6 蓝
    [0.133, 0.773, 0.373], // #22C55E 绿
    [0.659, 0.337, 0.969], // #A855F7 紫
];

/// 编号 `id`（1..=COUNT）的头像，`side` 是界面上的边长（逻辑点）
pub fn element(id: u8, side: f32) -> impl IntoElement {
    let dpr = displays()
        .first()
        .map(|display| display.scale_factor)
        .filter(|scale| *scale > 0.0)
        .unwrap_or(1.0);

    let pixels = (side * dpr * SUPERSAMPLE).round().max(1.0) as u32;
    let rgba = bitmap(id, pixels);

    image(ImageSrc::rgba(pixels, pixels, rgba).size(size(px(side), px(side))))
        .w(px(side))
        .h(px(side))
}

thread_local! {
    /// 同一编号、同一尺寸只栅格化一次
    static CACHE: RefCell<HashMap<(u8, u32), Arc<[u8]>>> = RefCell::new(HashMap::new());
}

fn bitmap(id: u8, pixels: u32) -> Arc<[u8]> {
    CACHE.with(|cache| {
        cache
            .borrow_mut()
            .entry((id, pixels))
            .or_insert_with(|| Arc::from(raster(id, pixels)))
            .clone()
    })
}

fn raster(id: u8, side: u32) -> Vec<u8> {
    let Some(mut pixmap) = Pixmap::new(side, side) else {
        return Vec::new();
    };

    let c = side as f32 / 2.0;
    let r = c;
    let palette = PALETTES[((id.max(1) - 1) % 4) as usize];
    let style = (id.max(1) - 1) % 5;
    let bg = paint(palette, 1.0);
    let ink = paint([1.0, 1.0, 1.0], 1.0);
    let cut = paint(palette, 1.0); // 与底色同色，用来在白色图形上抠细节

    // 底：整圆铺满画布（四角透明）
    let mut circle = PathBuilder::new();
    circle.push_circle(c, c, r);
    let _ = pixmap.fill_path(
        &circle.finish().unwrap(),
        &bg,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // 脸型：ears 先画（与底同色、压出圆外轮廓），再画白色五官
    match style {
        0 => smile(&mut pixmap, c, r, &ink, &cut),
        1 => cat(&mut pixmap, c, r, &bg, &ink, &cut),
        2 => bear(&mut pixmap, c, r, &bg, &ink, &cut),
        3 => robot(&mut pixmap, c, r, &ink, &cut),
        _ => heart(&mut pixmap, c, r, &ink, &cut),
    }

    pixmap.data().to_vec()
}

/* ---------- 五种脸型 ---------- */

/// 圆点眼 + 弧线嘴
fn smile(pixmap: &mut Pixmap, c: f32, r: f32, ink: &Paint, cut: &Paint) {
    dot(pixmap, c - 0.24 * r, c - 0.20 * r, 0.10 * r, ink);
    dot(pixmap, c + 0.24 * r, c - 0.20 * r, 0.10 * r, ink);
    stroke_curve(pixmap, c - 0.30 * r, c + 0.18 * r, c + 0.30 * r, c + 0.18 * r, c, c + 0.42 * r, 0.09 * r, ink, cut);
}

/// 三角耳 + 圆点眼 + 小三角鼻 + 弧线嘴
fn cat(pixmap: &mut Pixmap, c: f32, r: f32, bg: &Paint, ink: &Paint, cut: &Paint) {
    let mut left = PathBuilder::new();
    left.move_to(c - 0.78 * r, c - 0.34 * r);
    left.line_to(c - 0.44 * r, c - 0.94 * r);
    left.line_to(c - 0.12 * r, c - 0.56 * r);
    left.close();
    fill(pixmap, &left.finish().unwrap(), bg);

    let mut right = PathBuilder::new();
    right.move_to(c + 0.78 * r, c - 0.34 * r);
    right.line_to(c + 0.44 * r, c - 0.94 * r);
    right.line_to(c + 0.12 * r, c - 0.56 * r);
    right.close();
    fill(pixmap, &right.finish().unwrap(), bg);

    dot(pixmap, c - 0.24 * r, c - 0.12 * r, 0.09 * r, ink);
    dot(pixmap, c + 0.24 * r, c - 0.12 * r, 0.09 * r, ink);

    let mut nose = PathBuilder::new();
    nose.move_to(c, c + 0.10 * r);
    nose.line_to(c - 0.09 * r, c + 0.24 * r);
    nose.line_to(c + 0.09 * r, c + 0.24 * r);
    nose.close();
    fill(pixmap, &nose.finish().unwrap(), ink);

    stroke_curve(pixmap, c, c + 0.24 * r, c - 0.22 * r, c + 0.40 * r, c - 0.10 * r, c + 0.44 * r, 0.06 * r, ink, cut);
    stroke_curve(pixmap, c, c + 0.24 * r, c + 0.22 * r, c + 0.40 * r, c + 0.10 * r, c + 0.44 * r, 0.06 * r, ink, cut);
}

/// 圆耳（带白芯）+ 圆点眼 + 椭圆鼻
fn bear(pixmap: &mut Pixmap, c: f32, r: f32, bg: &Paint, ink: &Paint, cut: &Paint) {
    let mut left = PathBuilder::new();
    left.push_circle(c - 0.56 * r, c - 0.62 * r, 0.24 * r);
    fill(pixmap, &left.finish().unwrap(), bg);
    dot(pixmap, c - 0.56 * r, c - 0.62 * r, 0.11 * r, ink);

    let mut right = PathBuilder::new();
    right.push_circle(c + 0.56 * r, c - 0.62 * r, 0.24 * r);
    fill(pixmap, &right.finish().unwrap(), bg);
    dot(pixmap, c + 0.56 * r, c - 0.62 * r, 0.11 * r, ink);

    dot(pixmap, c - 0.24 * r, c - 0.16 * r, 0.09 * r, ink);
    dot(pixmap, c + 0.24 * r, c - 0.16 * r, 0.09 * r, ink);
    dot(pixmap, c, c + 0.20 * r, 0.12 * r, ink);
    dot(pixmap, c, c + 0.20 * r, 0.05 * r, cut);
}

/// 天线 + 圆点眼 + 直线嘴
fn robot(pixmap: &mut Pixmap, c: f32, r: f32, ink: &Paint, cut: &Paint) {
    stroke_curve(pixmap, c, c - 0.50 * r, c, c - 0.86 * r, c, c - 0.68 * r, 0.06 * r, ink, cut);
    dot(pixmap, c, c - 0.86 * r, 0.10 * r, ink);
    dot(pixmap, c - 0.26 * r, c - 0.10 * r, 0.11 * r, ink);
    dot(pixmap, c + 0.26 * r, c - 0.10 * r, 0.11 * r, ink);
    stroke_curve(pixmap, c - 0.26 * r, c + 0.30 * r, c + 0.26 * r, c + 0.30 * r, c + 0.26 * r, c + 0.30 * r, 0.07 * r, ink, cut);
}

/// 白色爱心 + 抠出来的两只眼睛
fn heart(pixmap: &mut Pixmap, c: f32, r: f32, ink: &Paint, cut: &Paint) {
    let mut body = PathBuilder::new();
    body.move_to(c, c + 0.62 * r);
    body.line_to(c - 0.62 * r, c - 0.02 * r);
    body.line_to(c - 0.62 * r, c - 0.34 * r);
    body.quad_to(c - 0.62 * r, c - 0.72 * r, c - 0.28 * r, c - 0.72 * r);
    body.quad_to(c - 0.04 * r, c - 0.72 * r, c, c - 0.44 * r);
    body.quad_to(c + 0.04 * r, c - 0.72 * r, c + 0.28 * r, c - 0.72 * r);
    body.quad_to(c + 0.62 * r, c - 0.72 * r, c + 0.62 * r, c - 0.34 * r);
    body.line_to(c + 0.62 * r, c - 0.02 * r);
    body.close();
    fill(pixmap, &body.finish().unwrap(), ink);

    dot(pixmap, c - 0.22 * r, c - 0.24 * r, 0.09 * r, cut);
    dot(pixmap, c + 0.22 * r, c - 0.24 * r, 0.09 * r, cut);
}

/* ---------- 绘制原语 ---------- */

fn paint(rgb: [f32; 3], alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        (rgb[0] * 255.0).round() as u8,
        (rgb[1] * 255.0).round() as u8,
        (rgb[2] * 255.0).round() as u8,
        (alpha * 255.0).round() as u8,
    );
    paint.anti_alias = true;
    paint
}

fn fill(pixmap: &mut Pixmap, path: &tiny_skia::Path, paint: &Paint) {
    let _ = pixmap.fill_path(path, paint, FillRule::Winding, Transform::identity(), None);
}

fn dot(pixmap: &mut Pixmap, x: f32, y: f32, radius: f32, paint: &Paint) {
    let mut builder = PathBuilder::new();
    builder.push_circle(x, y, radius);
    fill(pixmap, &builder.finish().unwrap(), paint);
}

/// 两段二次贝塞尔拼出的曲线描边；`cut` 不参与形状，仅占位统一签名
fn stroke_curve(
    pixmap: &mut Pixmap,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    cx: f32,
    cy: f32,
    width: f32,
    ink: &Paint,
    _cut: &Paint,
) {
    let mut builder = PathBuilder::new();
    builder.move_to(x0, y0);
    builder.quad_to(cx, cy, x1, y1);
    let Some(path) = builder.finish() else {
        return;
    };

    let mut stroke = Stroke::default();
    stroke.width = width;
    stroke.line_cap = tiny_skia::LineCap::Round;
    let _ = pixmap.stroke_path(&path, ink, &stroke, Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_avatars_rasterize_with_distinct_ink() {
        let mut first: Option<Vec<u8>> = None;

        for id in 1..=COUNT {
            let data = raster(id, 96);

            assert_eq!(data.len(), 96 * 96 * 4);
            assert!(
                data.chunks_exact(4).any(|px| px[3] > 0),
                "头像 {id} 全透明"
            );

            if let Some(prev) = &first {
                assert_ne!(prev, &data, "头像 1 与 {id} 图案重复");
            } else {
                first = Some(data);
            }
        }
    }
}
