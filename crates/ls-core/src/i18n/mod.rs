//! 界面文案：按语言取一份 `const Tr`，字段缺失直接编译失败。
//!
//! 不使用 key 字符串查表，杜绝拼写错漏；新增一条文案只需改
//! `tr_fields!` 一处，17 个语言文件会立刻报缺字段。

mod ar;
mod de;
mod en;
mod es;
mod fr;
mod hi;
mod id;
mod it;
mod ja;
mod ko;
mod pt;
mod ru;
mod th;
mod tr;
mod vi;
mod zh_hans;
mod zh_hant;

/// 应用的英文名（取自英文文案）：文件目录、协议标识等与语言无关的地方统一用它，
/// 后续应用改名只需改 en.rs 一处
pub fn english_name() -> &'static str {
    en::TR.app_name
}

macro_rules! tr_fields {
    ($($field:ident),* $(,)?) => {
        pub struct Tr {
            $(pub $field: &'static str,)*
        }

        impl Tr {
            /// 供测试遍历所有文案
            pub fn values(&self) -> Vec<&'static str> {
                vec![$(self.$field,)*]
            }
        }
    };
}

tr_fields!(
    app_name,
    tray_open_panel,
    tray_qr,
    tray_pet,
    tray_pause,
    tray_autostart,
    tray_quit,
    tab_favorites,
    tab_others,
    empty_favorites,
    empty_lan,
    peers_more,
    status_online,
    status_offline,
    action_favorite,
    action_unfavorite,
    rename_hint,
    rename_too_long,
    setup_name,
    setup_dark,
    setup_pet,
    setup_skin,
    setup_language_debug,
    skin_kangaroo,
    skin_whale,
    skin_boat,
    page_recent,
    page_qr,
    page_setup,
    tray_subnets,
    hint_no_tray,
    file_offer,
    action_accept,
    action_reject,
    tab_messages,
    tab_contacts,
    filter_hint,
    empty_messages,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    ZhHans,
    ZhHant,
    En,
    Ja,
    Ko,
    Es,
    Pt,
    Fr,
    De,
    It,
    Ru,
    Tr,
    Vi,
    Id,
    Ar,
    Hi,
    Th,
}

impl Lang {
    pub const ALL: [Lang; 17] = [
        Lang::ZhHans,
        Lang::ZhHant,
        Lang::En,
        Lang::Ja,
        Lang::Ko,
        Lang::Es,
        Lang::Pt,
        Lang::Fr,
        Lang::De,
        Lang::It,
        Lang::Ru,
        Lang::Tr,
        Lang::Vi,
        Lang::Id,
        Lang::Ar,
        Lang::Hi,
        Lang::Th,
    ];

    /// 只看主语言标签；`zh` 再看地区决定简繁，`in` 视为 `id`
    pub fn from_tag(tag: &str) -> Lang {
        let normalized = tag.replace('_', "-").to_ascii_lowercase();
        let mut parts = normalized.split('-');
        let primary = parts.next().unwrap_or_default();
        let region = parts.next().unwrap_or_default();

        match primary {
            "zh" => match region {
                "tw" | "hk" | "mo" => Lang::ZhHant,
                _ => Lang::ZhHans,
            },
            "ja" => Lang::Ja,
            "ko" => Lang::Ko,
            "es" => Lang::Es,
            "pt" => Lang::Pt,
            "fr" => Lang::Fr,
            "de" => Lang::De,
            "it" => Lang::It,
            "ru" => Lang::Ru,
            "tr" => Lang::Tr,
            "vi" => Lang::Vi,
            "id" | "in" => Lang::Id,
            "ar" => Lang::Ar,
            "hi" => Lang::Hi,
            "th" => Lang::Th,
            "en" => Lang::En,
            _ => Lang::En,
        }
    }

    /// 跟随系统语言
    pub fn detect() -> Lang {
        sys_locale::get_locale()
            .map(|tag| Lang::from_tag(&tag))
            .unwrap_or(Lang::En)
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::ZhHans => "zh-Hans",
            Lang::ZhHant => "zh-Hant",
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::Es => "es",
            Lang::Pt => "pt",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::It => "it",
            Lang::Ru => "ru",
            Lang::Tr => "tr",
            Lang::Vi => "vi",
            Lang::Id => "id",
            Lang::Ar => "ar",
            Lang::Hi => "hi",
            Lang::Th => "th",
        }
    }

    /// 语言自己的名字（下拉选项里用，别翻译成当前界面语言）
    pub fn native(self) -> &'static str {
        match self {
            Lang::ZhHans => "简体中文",
            Lang::ZhHant => "繁體中文",
            Lang::En => "English",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::Es => "Español",
            Lang::Pt => "Português",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::It => "Italiano",
            Lang::Ru => "Русский",
            Lang::Tr => "Türkçe",
            Lang::Vi => "Tiếng Việt",
            Lang::Id => "Bahasa Indonesia",
            Lang::Ar => "العربية",
            Lang::Hi => "हिन्दी",
            Lang::Th => "ไทย",
        }
    }

    /// 只有阿拉伯语需要按右到左排版；V1 不做整窗镜像
    pub fn is_rtl(self) -> bool {
        matches!(self, Lang::Ar)
    }

    pub fn next(self) -> Lang {
        let index = Lang::ALL.iter().position(|lang| *lang == self).unwrap_or(0);
        Lang::ALL[(index + 1) % Lang::ALL.len()]
    }
}

pub fn tr(lang: Lang) -> &'static Tr {
    match lang {
        Lang::ZhHans => &zh_hans::TR,
        Lang::ZhHant => &zh_hant::TR,
        Lang::En => &en::TR,
        Lang::Ja => &ja::TR,
        Lang::Ko => &ko::TR,
        Lang::Es => &es::TR,
        Lang::Pt => &pt::TR,
        Lang::Fr => &fr::TR,
        Lang::De => &de::TR,
        Lang::It => &it::TR,
        Lang::Ru => &ru::TR,
        Lang::Tr => &tr::TR,
        Lang::Vi => &vi::TR,
        Lang::Id => &id::TR,
        Lang::Ar => &ar::TR,
        Lang::Hi => &hi::TR,
        Lang::Th => &th::TR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_registered() {
        for lang in Lang::ALL {
            let t = tr(lang);
            assert!(!t.app_name.is_empty(), "{} 缺少 app_name", lang.code());
            assert!(
                t.values().iter().all(|value| !value.trim().is_empty()),
                "{} 有空文案",
                lang.code()
            );
        }
    }

    #[test]
    fn detects_required_locales() {
        assert_eq!(Lang::from_tag("ko-KR"), Lang::Ko);
        assert_eq!(Lang::from_tag("tr"), Lang::Tr);
        assert_eq!(Lang::from_tag("vi-VN"), Lang::Vi);
        assert_eq!(Lang::from_tag("id-ID"), Lang::Id);
        assert_eq!(Lang::from_tag("ar-EG"), Lang::Ar);
        assert_eq!(Lang::from_tag("hi-IN"), Lang::Hi);
        assert_eq!(Lang::from_tag("th-TH"), Lang::Th);
        assert_eq!(Lang::from_tag("zh-TW"), Lang::ZhHant);
        assert_eq!(Lang::from_tag("zh-CN"), Lang::ZhHans);
        assert_eq!(Lang::from_tag("xx-YY"), Lang::En);
    }

    #[test]
    fn cycles_through_all_languages() {
        let mut lang = Lang::ZhHans;
        for _ in 0..Lang::ALL.len() {
            lang = lang.next();
        }
        assert_eq!(lang, Lang::ZhHans);
    }

    #[test]
    fn only_arabic_is_rtl() {
        for lang in Lang::ALL {
            assert_eq!(lang.is_rtl(), lang == Lang::Ar, "{}", lang.code());
        }
    }
}
