//! Daftar bahasa + deteksi bahasa otomatis (offline) untuk TTS.

use whatlang::{Detector, Lang, Script};

pub struct LangInfo {
    pub code: &'static str,
    pub name: &'static str,
    /// Kode bahasa untuk Google Translate TTS.
    pub google: &'static str,
}

macro_rules! l {
    ($c:expr, $n:expr) => {
        LangInfo {
            code: $c,
            name: $n,
            google: $c,
        }
    };
    ($c:expr, $n:expr, $g:expr) => {
        LangInfo {
            code: $c,
            name: $n,
            google: $g,
        }
    };
}

/// Bahasa yang bisa dipilih di pengaturan (urut: yang paling sering dipakai dulu).
pub const LANGS: &[LangInfo] = &[
    l!("id", "Indonesia"),
    l!("ms", "Melayu"),
    l!("en", "Inggris"),
    l!("jv", "Jawa"),
    l!("su", "Sunda"),
    l!("fil", "Filipino", "tl"),
    l!("ar", "Arab"),
    l!("zh", "Mandarin", "zh-CN"),
    l!("ja", "Jepang"),
    l!("ko", "Korea"),
    l!("th", "Thai"),
    l!("vi", "Vietnam"),
    l!("hi", "Hindi"),
    l!("bn", "Bengali"),
    l!("ta", "Tamil"),
    l!("te", "Telugu"),
    l!("kn", "Kannada"),
    l!("ml", "Malayalam"),
    l!("mr", "Marathi"),
    l!("gu", "Gujarati"),
    l!("pa", "Punjabi"),
    l!("ur", "Urdu"),
    l!("ne", "Nepal"),
    l!("si", "Sinhala"),
    l!("my", "Myanmar"),
    l!("km", "Khmer"),
    l!("lo", "Lao"),
    l!("ru", "Rusia"),
    l!("uk", "Ukraina"),
    l!("be", "Belarus"),
    l!("bg", "Bulgaria"),
    l!("sr", "Serbia"),
    l!("hr", "Kroasia"),
    l!("mk", "Makedonia"),
    l!("sl", "Slovenia"),
    l!("sk", "Slovakia"),
    l!("cs", "Ceko"),
    l!("pl", "Polandia"),
    l!("ro", "Rumania"),
    l!("hu", "Hungaria"),
    l!("el", "Yunani"),
    l!("tr", "Turki"),
    l!("he", "Ibrani", "iw"),
    l!("fa", "Persia"),
    l!("es", "Spanyol"),
    l!("pt", "Portugis"),
    l!("fr", "Prancis"),
    l!("de", "Jerman"),
    l!("it", "Italia"),
    l!("nl", "Belanda"),
    l!("sv", "Swedia"),
    l!("da", "Denmark"),
    l!("nb", "Norwegia", "no"),
    l!("fi", "Finlandia"),
    l!("et", "Estonia"),
    l!("lv", "Latvia"),
    l!("lt", "Lituania"),
    l!("ca", "Katalan"),
    l!("af", "Afrikaans"),
    l!("sw", "Swahili"),
    l!("am", "Amharik"),
    l!("zu", "Zulu"),
    l!("ka", "Georgia"),
    l!("hy", "Armenia"),
    l!("az", "Azerbaijan"),
    l!("uz", "Uzbek"),
    l!("kk", "Kazakh"),
    l!("mn", "Mongolia"),
    l!("sq", "Albania"),
    l!("bs", "Bosnia"),
    l!("is", "Islandia"),
    l!("cy", "Wales"),
    l!("ga", "Irlandia"),
    l!("mt", "Malta"),
    l!("gl", "Galisia"),
    l!("eu", "Basque"),
    l!("la", "Latin"),
    l!("eo", "Esperanto"),
    l!("so", "Somalia"),
    l!("ps", "Pashto"),
];

pub fn lang_name(code: &str) -> String {
    LANGS
        .iter()
        .find(|l| l.code == code)
        .map(|l| format!("{} ({})", l.name, l.code))
        .unwrap_or_else(|| code.to_string())
}

pub fn google_code(code: &str) -> String {
    LANGS
        .iter()
        .find(|l| l.code == code)
        .map(|l| l.google.to_string())
        .unwrap_or_else(|| code.to_string())
}

/// Pemetaan bahasa whatlang -> kode ISO 639-1 yang kita pakai.
const WHATLANG_MAP: &[(Lang, &str)] = &[
    (Lang::Ind, "id"),
    (Lang::Eng, "en"),
    (Lang::Jav, "jv"),
    (Lang::Tgl, "fil"),
    (Lang::Ara, "ar"),
    (Lang::Cmn, "zh"),
    (Lang::Jpn, "ja"),
    (Lang::Kor, "ko"),
    (Lang::Tha, "th"),
    (Lang::Vie, "vi"),
    (Lang::Hin, "hi"),
    (Lang::Ben, "bn"),
    (Lang::Tam, "ta"),
    (Lang::Tel, "te"),
    (Lang::Kan, "kn"),
    (Lang::Mal, "ml"),
    (Lang::Mar, "mr"),
    (Lang::Guj, "gu"),
    (Lang::Pan, "pa"),
    (Lang::Urd, "ur"),
    (Lang::Nep, "ne"),
    (Lang::Sin, "si"),
    (Lang::Mya, "my"),
    (Lang::Khm, "km"),
    (Lang::Rus, "ru"),
    (Lang::Ukr, "uk"),
    (Lang::Bel, "be"),
    (Lang::Bul, "bg"),
    (Lang::Srp, "sr"),
    (Lang::Hrv, "hr"),
    (Lang::Mkd, "mk"),
    (Lang::Slv, "sl"),
    (Lang::Slk, "sk"),
    (Lang::Ces, "cs"),
    (Lang::Pol, "pl"),
    (Lang::Ron, "ro"),
    (Lang::Hun, "hu"),
    (Lang::Ell, "el"),
    (Lang::Tur, "tr"),
    (Lang::Heb, "he"),
    (Lang::Pes, "fa"),
    (Lang::Spa, "es"),
    (Lang::Por, "pt"),
    (Lang::Fra, "fr"),
    (Lang::Deu, "de"),
    (Lang::Ita, "it"),
    (Lang::Nld, "nl"),
    (Lang::Swe, "sv"),
    (Lang::Dan, "da"),
    (Lang::Nob, "nb"),
    (Lang::Fin, "fi"),
    (Lang::Est, "et"),
    (Lang::Lav, "lv"),
    (Lang::Lit, "lt"),
    (Lang::Cat, "ca"),
    (Lang::Afr, "af"),
    (Lang::Amh, "am"),
    (Lang::Zul, "zu"),
    (Lang::Kat, "ka"),
    (Lang::Aze, "az"),
    (Lang::Uzb, "uz"),
    (Lang::Lat, "la"),
    (Lang::Epo, "eo"),
];

fn to_code(lang: Lang) -> Option<&'static str> {
    WHATLANG_MAP
        .iter()
        .find(|(l, _)| *l == lang)
        .map(|(_, c)| *c)
}

fn from_code(code: &str) -> Option<Lang> {
    WHATLANG_MAP
        .iter()
        .find(|(_, c)| *c == code)
        .map(|(l, _)| *l)
}

fn script_default(script: Script) -> Option<&'static str> {
    Some(match script {
        Script::Cyrillic => "ru",
        Script::Arabic => "ar",
        Script::Devanagari => "hi",
        Script::Hebrew => "he",
        Script::Greek => "el",
        Script::Thai => "th",
        Script::Bengali => "bn",
        Script::Tamil => "ta",
        Script::Telugu => "te",
        Script::Kannada => "kn",
        Script::Malayalam => "ml",
        Script::Gujarati => "gu",
        Script::Gurmukhi => "pa",
        Script::Myanmar => "my",
        Script::Sinhala => "si",
        Script::Khmer => "km",
        Script::Georgian => "ka",
        Script::Ethiopic => "am",
        Script::Mandarin => "zh",
        Script::Hiragana | Script::Katakana => "ja",
        Script::Hangul => "ko",
        _ => return None,
    })
}

fn has_kana(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF))
}

fn has_hangul(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c as u32, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F))
}

/// Tentukan bahasa sebuah komentar. `allow` kosong = semua bahasa.
/// Komentar pendek/ambigu (mis. "wkwk", "halo") jatuh ke `default_lang`.
pub fn detect(text: &str, default_lang: &str, allow: &[String]) -> String {
    let default = default_lang.trim().to_lowercase();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters == 0 {
        return default;
    }
    let allowed = |code: &str| allow.is_empty() || allow.iter().any(|a| a == code);

    // Kana / Hangul sudah pasti Jepang / Korea.
    let quick = if has_kana(text) {
        Some("ja")
    } else if has_hangul(text) {
        Some("ko")
    } else {
        None
    };
    if let Some(code) = quick {
        return if allowed(code) {
            code.to_string()
        } else {
            default
        };
    }

    let list: Vec<Lang> = allow.iter().filter_map(|c| from_code(c)).collect();
    let info = if list.is_empty() {
        whatlang::detect(text)
    } else {
        Detector::with_allowlist(list).detect(text)
    };
    let script = whatlang::detect_script(text);

    let guess: Option<&'static str> = match script {
        // Huruf Latin: hanya percaya bila teks cukup panjang dan yakin.
        Some(Script::Latin) | None => info
            .filter(|i| i.is_reliable() && letters >= 10)
            .and_then(|i| to_code(i.lang())),
        // Aksara lain: bahasa terdeteksi bila yakin, kalau tidak pakai bawaan aksara.
        Some(s) => info
            .filter(|i| i.is_reliable())
            .and_then(|i| to_code(i.lang()))
            .or_else(|| script_default(s)),
    };

    match guess {
        Some(code) if allowed(code) => code.to_string(),
        _ => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_based_detection() {
        assert_eq!(detect("こんにちは、元気ですか", "id", &[]), "ja");
        assert_eq!(detect("안녕하세요 여러분", "id", &[]), "ko");
        assert_eq!(detect("你好大家，欢迎来到直播间", "id", &[]), "zh");
        assert_eq!(detect("สวัสดีครับทุกคน ยินดีต้อนรับ", "id", &[]), "th");
        assert_eq!(
            detect("Привет всем, добро пожаловать в эфир", "id", &[]),
            "ru"
        );
        assert_eq!(detect("مرحبا بكم في البث المباشر", "id", &[]), "ar");
    }

    #[test]
    fn latin_long_text() {
        let en = detect(
            "Hello everyone, thank you so much for joining the stream tonight",
            "id",
            &[],
        );
        assert_eq!(en, "en");
        let id = detect(
            "Selamat malam semuanya, terima kasih sudah menonton live malam ini",
            "en",
            &[],
        );
        assert_eq!(id, "id");
    }

    #[test]
    fn short_text_uses_default() {
        assert_eq!(detect("wkwk", "ms", &[]), "ms");
        assert_eq!(detect("123 456", "id", &[]), "id");
    }

    #[test]
    fn allow_list_limits_result() {
        let allow = vec!["id".to_string()];
        assert_eq!(
            detect(
                "Hello everyone, thank you so much for joining",
                "id",
                &allow
            ),
            "id"
        );
    }
}
