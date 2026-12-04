//! 环形头像上的首字符：用系统字体做软件光栅化。
//!
//! 分层窗口里没有 iced 的文字栈，昵称可能是中文，所以直接读系统字体
//! （优先微软雅黑）再交给 swash 出 alpha 蒙版；读不到就只画空底盘。

use std::sync::OnceLock;

use swash::scale::{Render, ScaleContext, Source};
use swash::FontRef;
use tiny_skia::Pixmap;

const CANDIDATES: [&str; 4] = [
    "C:/Windows/Fonts/msyh.ttc",
    "C:/Windows/Fonts/simhei.ttf",
    "C:/Windows/Fonts/Deng.ttf",
    "C:/Windows/Fonts/segoeui.ttf",
];

fn font_bytes() -> Option<&'static Vec<u8>> {
    static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();

    BYTES
        .get_or_init(|| CANDIDATES.iter().find_map(|path| std::fs::read(path).ok()))
        .as_ref()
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
    let left = cx - (placement.left as f32 + placement.width as f32 / 2.0);
    let top = cy - (placement.top as f32 + placement.height as f32 / 2.0);

    blend(
        pixmap,
        &image.data,
        placement.width,
        placement.height,
        left.round() as i32,
        top.round() as i32,
    );
}

/// 把 8 位覆盖率蒙版按白色混进 premultiplied RGBA 位图
fn blend(pixmap: &mut Pixmap, mask: &[u8], width: u32, height: u32, x0: i32, y0: i32) {
    let stride = pixmap.width() as i32;
    let rows = pixmap.height() as i32;
    let data = pixmap.data_mut();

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

            for channel in 0..3 {
                let source = 255.0 * coverage;
                data[index + channel] =
                    (source + data[index + channel] as f32 * rest).round().min(255.0) as u8;
            }

            data[index + 3] = (255.0 * coverage + data[index + 3] as f32 * rest)
                .round()
                .min(255.0) as u8;
        }
    }
}
