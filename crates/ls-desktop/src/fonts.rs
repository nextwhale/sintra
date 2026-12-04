//! 字体加载：Iced 不做跨平台回退，找不到字形会显示方块。
//!
//! 按界面语言挑字体族，并尽量把字体字节注入渲染器；找不到就用 Iced 默认字体。

use ls_core::i18n::Lang;

/// 该语言优先使用的字体族名（配合 `default_font`）
pub fn family_for(lang: Lang) -> &'static str {
    #[cfg(target_os = "windows")]
    {
        match lang {
            Lang::ZhHans | Lang::ZhHant => "Microsoft YaHei",
            Lang::Ja => "Yu Gothic UI",
            Lang::Ko => "Malgun Gothic",
            Lang::Ar => "Segoe UI",
            Lang::Hi => "Nirmala UI",
            Lang::Th => "Leelawadee UI",
            _ => "Segoe UI",
        }
    }
    #[cfg(target_os = "macos")]
    {
        match lang {
            Lang::ZhHans | Lang::ZhHant => "PingFang SC",
            Lang::Ja => "Hiragino Sans",
            Lang::Ko => "Apple SD Gothic Neo",
            Lang::Ar => "Geeza Pro",
            Lang::Hi => "Devanagari Sangam MN",
            Lang::Th => "Thonburi",
            _ => "Helvetica Neue",
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        match lang {
            Lang::ZhHans | Lang::ZhHant => "Noto Sans CJK SC",
            Lang::Ja => "Noto Sans CJK JP",
            Lang::Ko => "Noto Sans CJK KR",
            Lang::Ar => "Noto Naskh Arabic",
            Lang::Hi => "Noto Sans Devanagari",
            Lang::Th => "Noto Sans Thai",
            _ => "Noto Sans",
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        let _ = lang;
        "sans-serif"
    }
}

/// 该语言需要的字体字节；返回 `None` 表示沿用系统默认
pub fn load_for(lang: Lang) -> Option<Vec<u8>> {
    candidates(lang)
        .iter()
        .find_map(|path| std::fs::read(path).ok())
}

fn candidates(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::ZhHans | Lang::ZhHant => &[
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/msyh.ttf",
            "C:/Windows/Fonts/Deng.ttf",
            "C:/Windows/Fonts/simhei.ttf",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        ],
        Lang::Ja => &[
            "C:/Windows/Fonts/YuGothM.ttc",
            "C:/Windows/Fonts/meiryo.ttc",
            "C:/Windows/Fonts/msgothic.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ],
        Lang::Ko => &[
            "C:/Windows/Fonts/malgun.ttf",
            "C:/Windows/Fonts/gulim.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ],
        Lang::Ar => &[
            "C:/Windows/Fonts/segoeui.ttf",
            "/System/Library/Fonts/GeezaPro.ttc",
            "/usr/share/fonts/truetype/noto/NotoNaskhArabic-Regular.ttf",
        ],
        Lang::Hi => &[
            "C:/Windows/Fonts/Nirmala.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
        ],
        Lang::Th => &[
            "C:/Windows/Fonts/leelawui.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
        ],
        _ => &[
            "C:/Windows/Fonts/segoeui.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ],
    }
}
