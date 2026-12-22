//! The ASR worker takes a locale. Hy-MT takes a full language name in the
//! prompt and glossary keys use the same name. Never use shared menu indices.
use crate::Settings;

// Nemotron 3.5 transcription-ready and broad-coverage locales only.
// Deliberately omit adaptation-only tags which need fine-tuning.
pub const SOURCES: &[(&str, &str, &str)] = &[
    ("自动识别", "auto", ""),
    ("英语（美国）", "en-US", "英语"),
    ("普通话", "zh-CN", "中文"),
    ("日语", "ja-JP", "日语"),
    ("韩语", "ko-KR", "韩语"),
    ("法语（法国）", "fr-FR", "法语"),
    ("德语", "de-DE", "德语"),
    ("西班牙语（西班牙）", "es-ES", "西班牙语"),
    ("俄语", "ru-RU", "俄语"),
    ("英语（英国）", "en-GB", "英语"),
    ("西班牙语（美国）", "es-US", "西班牙语"),
    ("法语（加拿大）", "fr-CA", "法语"),
    ("意大利语", "it-IT", "意大利语"),
    ("葡萄牙语（巴西）", "pt-BR", "葡萄牙语"),
    ("葡萄牙语（葡萄牙）", "pt-PT", "葡萄牙语"),
    ("荷兰语", "nl-NL", "荷兰语"),
    ("土耳其语", "tr-TR", "土耳其语"),
    ("阿拉伯语", "ar-AR", "阿拉伯语"),
    ("印地语", "hi-IN", "印地语"),
    ("越南语", "vi-VN", "越南语"),
    ("乌克兰语", "uk-UA", "乌克兰语"),
    ("波兰语", "pl-PL", "波兰语"),
    ("瑞典语", "sv-SE", "瑞典语"),
    ("捷克语", "cs-CZ", "捷克语"),
    ("挪威语（书面挪威语）", "nb-NO", "挪威语"),
    ("丹麦语", "da-DK", "丹麦语"),
    ("保加利亚语", "bg-BG", "保加利亚语"),
    ("芬兰语", "fi-FI", "芬兰语"),
    ("克罗地亚语", "hr-HR", "克罗地亚语"),
    ("斯洛伐克语", "sk-SK", "斯洛伐克语"),
    ("匈牙利语", "hu-HU", "匈牙利语"),
    ("罗马尼亚语", "ro-RO", "罗马尼亚语"),
    ("爱沙尼亚语", "et-EE", "爱沙尼亚语"),
];

// Hy-MT3 language names and search codes (including script variants).
pub const TARGETS: &[(&str, &str, &str)] = &[
    ("中文", "zh", "Chinese 简体中文 普通话"),
    ("繁体中文", "zh-TR", "Traditional Chinese zh-TW"),
    ("英语", "en", "English"),
    ("日语", "ja", "Japanese"),
    ("韩语", "ko", "Korean"),
    ("粤语", "yue", "Cantonese 广东话"),
    ("法语", "fr", "French"),
    ("德语", "de", "German"),
    ("西班牙语", "es", "Spanish"),
    ("俄语", "ru", "Russian"),
    ("意大利语", "it", "Italian"),
    ("葡萄牙语", "pt", "Portuguese"),
    ("阿拉伯语", "ar", "Arabic"),
    ("印地语", "hi", "Hindi"),
    ("泰语", "th", "Thai"),
    ("越南语", "vi", "Vietnamese"),
    ("马来语", "ms", "Malay"),
    ("印尼语", "id", "Indonesian 印度尼西亚语"),
    ("菲律宾语", "tl", "Filipino Tagalog"),
    ("土耳其语", "tr", "Turkish"),
    ("荷兰语", "nl", "Dutch"),
    ("波兰语", "pl", "Polish"),
    ("捷克语", "cs", "Czech"),
    ("乌克兰语", "uk", "Ukrainian"),
    ("高棉语", "km", "Khmer"),
    ("缅甸语", "my", "Burmese"),
    ("波斯语", "fa", "Persian"),
    ("古吉拉特语", "gu", "Gujarati"),
    ("乌尔都语", "ur", "Urdu"),
    ("泰卢固语", "te", "Telugu"),
    ("马拉地语", "mr", "Marathi"),
    ("希伯来语", "he", "Hebrew"),
    ("孟加拉语", "bn", "Bengali"),
    ("泰米尔语", "ta", "Tamil"),
    ("藏语", "bo", "Tibetan"),
    ("传统蒙古语", "mn", "Traditional Mongolian"),
    ("阿拉伯字母哈萨克语", "kk", "Arabic Kazakh"),
    ("维吾尔语", "ug", "Uyghur"),
    ("希腊语", "el", "Greek"),
    ("罗马尼亚语", "ro", "Romanian"),
    ("匈牙利语", "hu", "Hungarian"),
    ("保加利亚语", "bg", "Bulgarian"),
    ("塞尔维亚语", "sr", "Serbian"),
    ("克罗地亚语", "hr", "Croatian"),
    ("斯洛伐克语", "sk", "Slovak"),
    ("斯洛文尼亚语", "sl", "Slovenian"),
    ("阿尔巴尼亚语", "sq", "Albanian"),
    ("马其顿语", "mk", "Macedonian"),
    ("白俄罗斯语", "be", "Belarusian"),
    ("立陶宛语", "lt", "Lithuanian"),
    ("拉脱维亚语", "lv", "Latvian"),
    ("爱沙尼亚语", "et", "Estonian"),
    ("芬兰语", "fi", "Finnish"),
    ("瑞典语", "sv", "Swedish"),
    ("丹麦语", "da", "Danish"),
    ("挪威语", "nb", "Norwegian Bokmål"),
    ("新挪威语", "nn", "Norwegian Nynorsk"),
    ("冰岛语", "is", "Icelandic"),
    ("爱尔兰语", "ga", "Irish"),
    ("苏格兰盖尔语", "gd", "Scottish Gaelic"),
    ("威尔士语", "cy", "Welsh"),
    ("加泰罗尼亚语", "ca", "Catalan"),
    ("加利西亚语", "gl", "Galician"),
    ("巴斯克语", "eu", "Basque"),
    ("南非荷兰语", "af", "Afrikaans"),
    ("卢森堡语", "lb", "Luxembourgish"),
    ("马耳他语", "mt", "Maltese"),
    ("世界语", "eo", "Esperanto"),
    ("意第绪语", "yi", "Yiddish"),
    ("亚美尼亚语", "hy", "Armenian"),
    ("格鲁吉亚语", "ka", "Georgian"),
    ("阿塞拜疆语", "az", "Azerbaijani"),
    ("乌兹别克语", "uz", "Uzbek"),
    ("吉尔吉斯语", "ky", "Kyrgyz"),
    ("土库曼语", "tk", "Turkmen"),
    ("塔吉克语", "tg", "Tajik"),
    ("鞑靼语", "tt", "Tatar"),
    ("巴什基尔语", "ba", "Bashkir"),
    ("库尔德语", "ku", "Kurdish"),
    ("中库尔德语", "ckb", "Central Kurdish"),
    ("普什图语", "ps", "Pashto"),
    ("尼泊尔语", "ne", "Nepali"),
    ("僧伽罗语", "si", "Sinhala"),
    ("旁遮普语", "pa", "Punjabi"),
    ("信德语", "sd", "Sindhi"),
    ("阿萨姆语", "as", "Assamese"),
    ("奥里亚语", "or", "Odia"),
    ("卡纳达语", "kn", "Kannada"),
    ("马拉雅拉姆语", "ml", "Malayalam"),
    ("梵语", "sa", "Sanskrit"),
    ("老挝语", "lo", "Lao"),
    ("爪哇语", "jv", "Javanese"),
    ("巽他语", "su", "Sundanese"),
    ("宿务语", "ceb", "Cebuano"),
    ("瓦瑞语", "war", "Waray"),
    ("斯瓦希里语", "sw", "Swahili"),
    ("阿姆哈拉语", "am", "Amharic"),
    ("索马里语", "so", "Somali"),
    ("马达加斯加语", "mg", "Malagasy"),
    ("海地克里奥尔语", "ht", "Haitian Creole"),
    ("西里尔哈萨克语", "kk-Cyrl", "Cyrillic Kazakh"),
    ("西里尔蒙古语", "mn-Cyrl", "Cyrillic Mongolian"),
];

pub fn target_label(name: &str) -> &str {
    TARGETS
        .iter()
        .find(|entry| entry.0 == name)
        .map_or(name, |l| crate::i18n::language(l.1))
}
pub fn source_name(s: &Settings) -> &str {
    SOURCES
        .iter()
        .find(|l| l.1 == s.language)
        .map_or(&s.language, |l| crate::i18n::language(l.1))
}
pub fn swapped(s: &Settings) -> Option<(&'static str, &'static str)> {
    let from = SOURCES.iter().find(|l| l.1 == s.language)?;
    let name = if s.target == "繁体中文" {
        "中文"
    } else {
        &s.target
    };
    let to = SOURCES.iter().find(|l| l.2 == name && !name.is_empty())?;
    if from.2 == to.2 {
        return None;
    }
    Some((
        to.1,
        if from.2.is_empty() {
            if name == "英语" {
                "中文"
            } else {
                "英语"
            }
        } else {
            from.2
        },
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_tables_and_swap() {
        use std::collections::HashSet;
        assert_eq!(SOURCES.len(), 33);
        assert_eq!(TARGETS.len(), 102);
        for table in [SOURCES, TARGETS] {
            assert_eq!(
                table.iter().map(|l| l.1).collect::<HashSet<_>>().len(),
                table.len()
            );
            assert_eq!(
                table.iter().map(|l| l.0).collect::<HashSet<_>>().len(),
                table.len()
            );
        }
        for l in &SOURCES[1..] {
            assert!(TARGETS.iter().any(|t| t.0 == l.2));
        }
        let mut cfg = Settings::default();
        assert_eq!(swapped(&cfg), Some(("zh-CN", "英语")));
        cfg.target = "粤语".into();
        assert_eq!(swapped(&cfg), None);
        cfg.target = "日语".into();
        cfg.language = "fr-CA".into();
        assert_eq!(swapped(&cfg), Some(("ja-JP", "法语")));
    }
}
