//! 品牌标识栅格化：三叉汇聚箭头 → RGBA 位图（托盘图标 / 窗口图标）。
//!
//! 64 视图里的单支箭头（底边朝下、箭头尖朝中心）：
//! `M32 38 L41 50 L36 50 L36 62 L28 62 L28 50 L23 50 Z`，
//! 绕 (32,32) 各转 0°/120°/240° 叠加，中心自然留出半径 6 的负空间。

use iced::Color;

/// 单支箭头的顶点（64 视图坐标）
const ARROW: [(f32, f32); 7] = [
    (32.0, 38.0),
    (41.0, 50.0),
    (36.0, 50.0),
    (36.0, 62.0),
    (28.0, 62.0),
    (28.0, 50.0),
    (23.0, 50.0),
];

const CENTER: f32 = 32.0;
const VIEW: f32 = 64.0;
/// 未读红点：中心与半径（64 视图）
const BADGE_CENTER: (f32, f32) = (48.0, 16.0);
const BADGE_RADIUS: f32 = 7.0;
const BADGE_RING: f32 = 9.0;

const RED: (f32, f32, f32) = (0.937, 0.267, 0.267);
const DARK: (f32, f32, f32) = (0.039, 0.051, 0.075);

/// 把标识栅格化成 RGBA8，`size` 为像素边长（16 / 32 / 48）
pub fn raster(size: u32, color: Color, alert: bool) -> Vec<u8> {
    const SAMPLES: u32 = 4;

    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let step = 1.0 / SAMPLES as f32;

    for y in 0..size {
        for x in 0..size {
            let mut acc = [0.0f32; 4];

            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = (x as f32 + (sx as f32 + 0.5) * step) / size as f32 * VIEW;
                    let py = (y as f32 + (sy as f32 + 0.5) * step) / size as f32 * VIEW;

                    if let Some(rgb) = layer(px, py, color, alert) {
                        acc[0] += rgb.0;
                        acc[1] += rgb.1;
                        acc[2] += rgb.2;
                        acc[3] += 1.0;
                    }
                }
            }

            let total = (SAMPLES * SAMPLES) as f32;
            let index = ((y * size + x) * 4) as usize;

            if acc[3] > 0.0 {
                pixels[index] = ((acc[0] / acc[3]) * 255.0).round() as u8;
                pixels[index + 1] = ((acc[1] / acc[3]) * 255.0).round() as u8;
                pixels[index + 2] = ((acc[2] / acc[3]) * 255.0).round() as u8;
                pixels[index + 3] = ((acc[3] / total) * 255.0).round() as u8;
            }
        }
    }

    pixels
}

/// 某点（64 视图）最上层的颜色；没被覆盖返回 None
fn layer(x: f32, y: f32, color: Color, alert: bool) -> Option<(f32, f32, f32)> {
    if alert {
        let dx = x - BADGE_CENTER.0;
        let dy = y - BADGE_CENTER.1;
        let distance = (dx * dx + dy * dy).sqrt();

        if distance <= BADGE_RADIUS {
            return Some(RED);
        }
        if distance <= BADGE_RING {
            return Some(DARK);
        }
    }

    if covers_arrow(x, y) {
        return Some((color.r, color.g, color.b));
    }

    None
}

fn covers_arrow(x: f32, y: f32) -> bool {
    [0.0f32, 120.0, 240.0].into_iter().any(|angle| {
        let (rx, ry) = rotate(x, y, -angle.to_radians());
        in_polygon(rx, ry, &ARROW)
    })
}

fn rotate(x: f32, y: f32, angle: f32) -> (f32, f32) {
    let dx = x - CENTER;
    let dy = y - CENTER;
    let (sin, cos) = angle.sin_cos();
    (CENTER + dx * cos - dy * sin, CENTER + dx * sin + dy * cos)
}

/// 射线法点内判定
fn in_polygon(x: f32, y: f32, points: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = points.len() - 1;

    for i in 0..points.len() {
        let (xi, yi) = points[i];
        let (xj, yj) = points[j];

        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }

        j = i;
    }

    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(pixels: &[u8], size: u32, x: u32, y: u32) -> u8 {
        pixels[((y * size + x) * 4 + 3) as usize]
    }

    #[test]
    fn icon_has_transparent_corners_and_center_gap() {
        let size = 32;
        let px = raster(size, Color::WHITE, false);

        assert_eq!(alpha(&px, size, 0, 0), 0, "左上角应透明");
        // 中心 (32,32) 是三支箭头围出来的负空间
        assert_eq!(alpha(&px, size, 16, 16), 0, "中心应留空");
        // 竖直箭杆中段必被覆盖
        assert_eq!(alpha(&px, size, 16, 27), 255, "箭杆应完全不透明");
    }

    #[test]
    fn alert_adds_red_pixel_on_top_right() {
        let size = 32;
        let px = raster(size, Color::WHITE, true);
        let index = ((8 * size + 24) * 4) as usize;

        assert!(px[index] > 200, "红点应以红色为主：{:?}", &px[index..index + 3]);
        assert_eq!(alpha(&px, size, 24, 8), 255);
    }
}
