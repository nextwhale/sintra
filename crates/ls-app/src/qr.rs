//! 扫码页的二维码：把手机访问地址编码成位图。
//!
//! 手机端 H5 还没开始做（计划里的阶段 7），所以二维码先指向约定的
//! `http://<局域网 IP>:<端口>/m`；页面接上以后扫码即可直接打开。

use ls_core::naming;
use nsh_core::element::desktop::displays;
use nsh_core::element::ImageSrc;
use nsh_core::geometry::{px, size};

/// 界面上的二维码边长（逻辑点）
pub const SIZE: f32 = 180.0;
/// 手机端页面的端口（与设计文档一致）
pub const PORT: u16 = 39281;
/// 二维码四周留白（模块数）；规范要求 4，这里留 3 省一点面积
const QUIET: u32 = 3;

/// 手机浏览器要打开的地址
pub fn pair_url() -> String {
    let ip = naming::local_ipv4().unwrap_or(std::net::Ipv4Addr::LOCALHOST);

    format!("http://{ip}:{PORT}/m")
}

/// 二维码位图；`side` 是界面边长（逻辑点），`dpr` 用来算每模块几个像素
pub fn bitmap(url: &str, side: f32, dpr: f32) -> Option<(u32, Vec<u8>)> {
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    let modules = code.width();
    let colors = code.to_colors();

    let total = modules as f32 + (QUIET * 2) as f32;
    let module = ((side * dpr) / total).floor().max(1.0) as u32;
    let pixels_side = total as u32 * module;

    // 白底黑块：二维码要求浅底深码，面板的深色玻璃不参与
    let mut pixels = vec![0xffu8; (pixels_side * pixels_side * 4) as usize];

    for row in 0..modules {
        for column in 0..modules {
            if colors[row * modules + column] != qrcode::Color::Dark {
                continue;
            }

            let x0 = (column as u32 + QUIET) * module;
            let y0 = (row as u32 + QUIET) * module;

            for y in y0..y0 + module {
                for x in x0..x0 + module {
                    let index = ((y * pixels_side + x) * 4) as usize;

                    pixels[index] = 0x10;
                    pixels[index + 1] = 0x14;
                    pixels[index + 2] = 0x18;
                }
            }
        }
    }

    Some((pixels_side, pixels))
}

/// 给 [`image`](nsh_core::element::image) 用的源：按屏幕 DPI 出一份不糊的位图
pub fn image_source(url: &str, side: f32) -> Option<ImageSrc> {
    let dpr = displays()
        .first()
        .map(|display| display.scale_factor)
        .filter(|scale| *scale > 0.0)
        .unwrap_or(1.0);

    let (pixels_side, pixels) = bitmap(url, side, dpr)?;

    Some(ImageSrc::rgba(pixels_side, pixels_side, pixels).size(size(px(side), px(side))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_points_at_the_local_page() {
        let url = pair_url();

        assert!(url.starts_with("http://"), "{url}");
        assert!(url.ends_with("/m"), "{url}");
        assert!(url.contains(&PORT.to_string()), "{url}");
    }

    #[test]
    fn bitmap_is_rgba_and_has_dark_modules() {
        let (side, pixels) = bitmap("http://192.168.1.7:39281/m", 180.0, 1.0).unwrap();

        assert!(side > 40, "位图边长 {side} 太小");
        assert_eq!(pixels.len() as u32, side * side * 4);

        let dark = pixels.chunks_exact(4).filter(|pixel| pixel[0] < 0x80).count();

        assert!(dark > 100, "深色模块只有 {dark} 个");
        // 四角是白底（静区）
        assert_eq!(&pixels[..4], &[0xff, 0xff, 0xff, 0xff]);
    }

    #[test]
    fn longer_urls_still_encode() {
        for url in [
            "http://10.0.0.2:39281/m",
            "http://172.31.255.254:39281/m",
            "http://192.168.100.200:39281/m",
        ] {
            assert!(bitmap(url, 180.0, 1.0).is_some(), "{url} 编不出来");
        }
    }
}
