//! 17 个语种的命名词表。每个文件导出 12 个形容词与 4+4+4 个名词。

use crate::i18n::Lang;

pub mod ar;
pub mod de;
pub mod en;
pub mod es;
pub mod fr;
pub mod hi;
pub mod id;
pub mod it;
pub mod ja;
pub mod ko;
pub mod pt;
pub mod ru;
pub mod th;
pub mod tr;
pub mod vi;
pub mod zh_hans;
pub mod zh_hant;

pub struct Pool {
    pub adjectives: &'static [&'static str; 12],
    /// 动物 / 水果 / 蔬菜各 4 个，合成 12 个名词
    pub animals: &'static [&'static str; 4],
    pub fruits: &'static [&'static str; 4],
    pub veggies: &'static [&'static str; 4],
}

impl Pool {
    /// 动物、水果、蔬菜按顺序拼成一个 12 项名词池
    pub fn nouns(&self) -> [&'static str; 12] {
        let groups = [self.animals, self.fruits, self.veggies];
        let mut nouns = [""; 12];

        for (index, slot) in nouns.iter_mut().enumerate() {
            *slot = groups[index / 4][index % 4];
        }

        nouns
    }
}

pub fn pool(lang: Lang) -> &'static Pool {
    macro_rules! pool {
        ($module:ident) => {
            &Pool {
                adjectives: &$module::ADJECTIVES,
                animals: &$module::ANIMALS,
                fruits: &$module::FRUITS,
                veggies: &$module::VEGGIES,
            }
        };
    }

    match lang {
        Lang::ZhHans => pool!(zh_hans),
        Lang::ZhHant => pool!(zh_hant),
        Lang::En => pool!(en),
        Lang::Ja => pool!(ja),
        Lang::Ko => pool!(ko),
        Lang::Es => pool!(es),
        Lang::Pt => pool!(pt),
        Lang::Fr => pool!(fr),
        Lang::De => pool!(de),
        Lang::It => pool!(it),
        Lang::Ru => pool!(ru),
        Lang::Tr => pool!(tr),
        Lang::Vi => pool!(vi),
        Lang::Id => pool!(id),
        Lang::Ar => pool!(ar),
        Lang::Hi => pool!(hi),
        Lang::Th => pool!(th),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pool_is_complete() {
        for lang in Lang::ALL {
            let pool = pool(lang);
            for (label, words) in [
                ("形容词", pool.adjectives.as_slice()),
                ("动物", pool.animals.as_slice()),
                ("水果", pool.fruits.as_slice()),
                ("蔬菜", pool.veggies.as_slice()),
            ] {
                for word in words {
                    assert!(!word.trim().is_empty(), "{} 的{label}有空串", lang.code());
                }
                let mut sorted = words.to_vec();
                sorted.sort_unstable();
                sorted.dedup();
                assert_eq!(sorted.len(), words.len(), "{} 的{label}有重复", lang.code());
            }
        }
    }

    #[test]
    fn nouns_are_twelve() {
        let nouns = pool(Lang::ZhHans).nouns();
        assert_eq!(nouns.len(), 12);
        assert_eq!(nouns[0], "海豚");
        assert_eq!(nouns[4], "西瓜");
        assert_eq!(nouns[8], "南瓜");
        assert!(nouns.iter().all(|noun| !noun.is_empty()));
    }
}
