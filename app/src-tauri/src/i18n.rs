//! The few strings the app shows from Rust: notifications, Explorer menu
//! labels, the taskbar menu and plain message boxes. Everything else is in
//! the UI (ui/i18n.js).

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ar,
    En,
}

impl Lang {
    /// "auto" follows the Windows display language.
    pub fn resolve(setting: &str) -> Lang {
        match setting {
            "ar" => Lang::Ar,
            "en" => Lang::En,
            _ => {
                if crate::platform::system_lang_is_arabic() {
                    Lang::Ar
                } else {
                    Lang::En
                }
            }
        }
    }
}

/// Arabic plural forms: (one, two, few 3–10, many 11–99, other 100+).
fn ar_count(n: u64, forms: [&str; 5]) -> String {
    let [one, two, few, many, other] = forms;
    let n100 = n % 100;
    match n {
        1 => one.to_string(),
        2 => two.to_string(),
        _ if (3..=10).contains(&n100) => format!("{n} {few}"),
        _ if (11..=99).contains(&n100) => format!("{n} {many}"),
        _ => format!("{n} {other}"),
    }
}

pub fn files(lang: Lang, n: u64) -> String {
    match lang {
        Lang::Ar => ar_count(n, ["ملف واحد", "ملفان", "ملفات", "ملفًا", "ملف"]),
        Lang::En => {
            if n == 1 {
                "1 file".into()
            } else {
                format!("{n} files")
            }
        }
    }
}

pub fn copy_word(lang: Lang) -> &'static str {
    match lang {
        Lang::Ar => "نسخة",
        Lang::En => "Copy",
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub struct Menu {
    pub paste: &'static str,
    pub move_here: &'static str,
    pub copy_to: &'static str,
    pub move_to: &'static str,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn menu(lang: Lang) -> Menu {
    match lang {
        Lang::Ar => Menu {
            paste: "لصق باستخدام copyIT",
            move_here: "نقل إلى هنا باستخدام copyIT",
            copy_to: "نسخ إلى… باستخدام copyIT",
            move_to: "نقل إلى… باستخدام copyIT",
        },
        Lang::En => Menu {
            paste: "Paste with copyIT",
            move_here: "Move here with copyIT",
            copy_to: "Copy to… with copyIT",
            move_to: "Move to… with copyIT",
        },
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn jump(lang: Lang) -> [&'static str; 3] {
    match lang {
        Lang::Ar => ["نسخ جديد", "السجل", "الإعدادات"],
        Lang::En => ["New copy", "History", "Settings"],
    }
}

pub fn nothing_copied(lang: Lang) -> &'static str {
    match lang {
        Lang::Ar => "لا توجد ملفات منسوخة. انسخ الملفات أولًا باستخدام Ctrl+C.",
        Lang::En => "No files copied. Copy files first with Ctrl+C.",
    }
}

pub fn needs_decision(lang: Lang) -> &'static str {
    match lang {
        Lang::Ar => "يحتاج copyIT إلى قرارك",
        Lang::En => "copyIT needs your decision",
    }
}

/// Title and body of the "job finished" notification.
pub fn finished(
    lang: Lang,
    moving: bool,
    cancelled: bool,
    failed: u64,
    done: u64,
    dest: &str,
) -> (String, String) {
    let title = match (lang, cancelled, failed > 0, moving) {
        (Lang::Ar, true, _, _) => "تم إيقاف النسخ",
        (Lang::Ar, _, true, _) => "اكتمل النسخ مع أخطاء",
        (Lang::Ar, _, _, true) => "اكتمل النقل",
        (Lang::Ar, _, _, false) => "اكتمل النسخ",
        (Lang::En, true, _, _) => "Copy stopped",
        (Lang::En, _, true, _) => "Copy finished with errors",
        (Lang::En, _, _, true) => "Move finished",
        (Lang::En, _, _, false) => "Copy finished",
    };
    let body = match lang {
        Lang::Ar if failed > 0 => format!(
            "{} إلى {dest}. لم يُنسخ {}.",
            files(lang, done),
            files(lang, failed)
        ),
        Lang::Ar => format!("{} إلى {dest}", files(lang, done)),
        Lang::En if failed > 0 => format!(
            "{} to {dest}. {} weren't copied.",
            files(lang, done),
            files(lang, failed)
        ),
        Lang::En => format!("{} to {dest}", files(lang, done)),
    };
    (title.into(), body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arabic_plurals() {
        assert_eq!(files(Lang::Ar, 1), "ملف واحد");
        assert_eq!(files(Lang::Ar, 2), "ملفان");
        assert_eq!(files(Lang::Ar, 3), "3 ملفات");
        assert_eq!(files(Lang::Ar, 15), "15 ملفًا");
        assert_eq!(files(Lang::Ar, 100), "100 ملف");
        assert_eq!(files(Lang::Ar, 103), "103 ملفات");
    }
}
