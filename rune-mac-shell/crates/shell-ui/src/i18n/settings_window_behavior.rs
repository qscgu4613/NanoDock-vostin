//! 4-locale settings labels (`zh-CN` / `zh-TW` / `zh-HK` / `en-US`) for Nano component window
//! open behavior.

use super::{Label, UiLocale};

#[rustfmt::skip]
static WINDOW_BEHAVIOR_TRANSLATIONS: [[&str; 4]; 3] = [
    ["Nano 组件窗口默认打开方式", "Nano 元件視窗預設開啟方式", "Nano 元件視窗預設開啟方式", "Nano component window open behavior"],
    ["新建窗口", "新建視窗", "新建視窗", "New window"],
    ["优先使用现有窗口", "優先使用現有視窗", "優先使用現有視窗", "Prefer existing window"],
];

const fn window_behavior_label_index(label: Label) -> Option<usize> {
    let idx = match label {
        Label::NanoWindowOpenBehavior => 0,
        Label::NanoWindowOpenNew => 1,
        Label::NanoWindowOpenPreferExisting => 2,
        _ => return None,
    };
    Some(idx)
}

pub(super) fn window_behavior_label_text(label: Label, locale: UiLocale) -> Option<&'static str> {
    window_behavior_label_index(label)
        .map(|idx| WINDOW_BEHAVIOR_TRANSLATIONS[idx][locale.to_u8() as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_behavior_settings_labels_cover_four_locales_cleanly() {
        let labels = [
            Label::NanoWindowOpenBehavior,
            Label::NanoWindowOpenNew,
            Label::NanoWindowOpenPreferExisting,
        ];
        assert_eq!(labels.len(), WINDOW_BEHAVIOR_TRANSLATIONS.len());
        for lbl in labels {
            for &locale in UiLocale::ALL {
                let text = lbl.text(locale);
                assert!(!text.trim().is_empty(), "empty label {lbl:?} in {locale:?}");
                assert!(!text.contains("DIP"), "layout unit DIP in `{text}`");
                assert!(!text.contains("::"), "Rust path `::` in `{text}`");
            }
            assert_ne!(
                lbl.text(UiLocale::ZhCn),
                lbl.text(UiLocale::EnUs),
                "zh-CN and en-US must differ for {lbl:?}"
            );
        }
    }
}
