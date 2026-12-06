//! 环形头像上的首字符：用系统字体做软件光栅化。
//!
//! 透明浮窗里没有 NSH 的文字栈，昵称可能是中文，所以直接读系统字体
//! 再交给 swash 出 alpha 蒙版；读不到就只画空底盘。

use std::sync::LazyLock;

use swash::scale::{Render, ScaleContext, Source};
use swash::FontRef;
use tiny_skia::Pixmap;

#[cfg(target_os = "windows")]
const CANDIDATES: [&str; 4] = [
    "C:/Windows/Fonts/msyh.ttc",
    "C:/Windows/Fonts/simhei.ttf",
    "C:/Windows/Fonts/Deng.ttf",
    "C:/Windows/Fonts/segoeui.ttf",
];

#[cfg(target_os = "macos")]
const CANDIDATES: [&str; 5] = [
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/STHeiti Medium.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
];

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const CANDIDATES: [&str; 2] = [
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];

fn font_bytes() -> Option<&'static Vec<u8>> {
    static BYTES: LazyLock<Option<Vec<u8>>> =
        LazyLock::new(|| CANDIDATES.iter().find_map(|path| std::fs::read(path).ok()));

    BYTES.as_ref()
}

/// 把 `text` 的第一个字符画在 (cx, cy) 的**中心**（设备像素）
pub fn draw(pixmap: &mut Pixmap, text: &str, cx: f32, cy: f32, size: f32) {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Some(font) = FontRef::from_index(bytes, 0) else {
        return;
    };
    let Some(ch) = text.chars().next() else {
        return;
    };

    let glyph = font.charmap().map(ch);

    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(size).hint(true).build();

    let Some(image) = Render::new(&[Source::Outline]).render(&mut scaler, glyph) else {
        return;
    };

    let placement = image.placement;
    // 按墨迹包围盒居中：`placement` 相对基线，直接用它会把字顶推上去
    let left = cx - placement.width as f32 / 2.0;
    let top = cy - placement.height as f32 / 2.0;

    blend(
        pixmap,
        &image.data,
        placement.width,
        placement.height,
        left.round() as i32,
        top.round() as i32,
        (255, 255, 255),
    );
}

/// 画一行文字：`x` 是左边界、`y` 是垂直中心（设备像素）；超出 `max_width` 加省略号
pub fn line(
    pixmap: &mut Pixmap,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    max_width: f32,
    color: (u8, u8, u8),
) {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Some(font) = FontRef::from_index(bytes, 0) else {
        return;
    };

    if text.is_empty() {
        return;
    }

    let metrics = font.metrics(&[]).scale(size);
    // 让整行在 `y` 上垂直居中：基线 = 中心 + (ascent + descent) / 2
    let baseline = y + (metrics.ascent + metrics.descent) / 2.0;
    let glyphs = font.glyph_metrics(&[]).scale(size);

    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(size).hint(true).build();
    let render = Render::new(&[Source::Outline]);

    let limit = x + max_width;
    let mut cursor = x;

    fn paint(
        pixmap: &mut Pixmap,
        render: &Render,
        scaler: &mut swash::scale::Scaler<'_>,
        glyph: u16,
        cursor: f32,
        baseline: f32,
        color: (u8, u8, u8),
    ) -> bool {
        let Some(image) = render.render(scaler, glyph) else {
            return true;
        };

        if image.placement.width == 0 || image.placement.height == 0 {
            return true;
        }

        blend(
            pixmap,
            &image.data,
            image.placement.width,
            image.placement.height,
            (cursor + image.placement.left as f32).round() as i32,
            (baseline + image.placement.top as f32).round() as i32,
            color,
        );

        true
    }

    for ch in text.chars() {
        let glyph = font.charmap().map(ch);
        let advance = glyphs.advance_width(glyph);

        if cursor + advance > limit {
            // 放不下就补一个省略号
            let ellipsis = font.charmap().map('…');
            let width = glyphs.advance_width(ellipsis);

            if cursor + width <= limit {
                let _ = paint(pixmap, &render, &mut scaler, ellipsis, cursor, baseline, color);
            }

            return;
        }

        let _ = paint(pixmap, &render, &mut scaler, glyph, cursor, baseline, color);
        cursor += advance;
    }
}

/// 把 8 位覆盖率蒙版按指定颜色混进 premultiplied RGBA 位图
fn blend(
    pixmap: &mut Pixmap,
    mask: &[u8],
    width: u32,
    height: u32,
    x0: i32,
    y0: i32,
    color: (u8, u8, u8),
) {
    let stride = pixmap.width() as i32;
    let rows = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let source_rgb = [color.0 as f32, color.1 as f32, color.2 as f32];

    for row in 0..height as i32 {
        let y = y0 + row;

        if y < 0 || y >= rows {
            continue;
        }

        for column in 0..width as i32 {
            let x = x0 + column;

            if x < 0 || x >= stride {
                continue;
            }

            let coverage = mask[(row as u32 * width + column as u32) as usize] as f32 / 255.0;

            if coverage <= 0.0 {
                continue;
            }

            let index = ((y * stride + x) * 4) as usize;
            let rest = 1.0 - coverage;

            for (channel, base) in source_rgb.iter().enumerate() {
                let source = base * coverage;
                data[index + channel] =
                    (source + data[index + channel] as f32 * rest).round().min(255.0) as u8;
            }

            data[index + 3] = (255.0 * coverage + data[index + 3] as f32 * rest)
                .round()
                .min(255.0) as u8;
        }
    }
}
