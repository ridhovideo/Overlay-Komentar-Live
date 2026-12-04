//! Pembersih teks + mode filter: menentukan komentar mana yang boleh dibaca TTS.

use crate::config::{parse_codes, FilterAction, FilterSettings, TtsSettings};

/// Hasil penilaian sebuah komentar.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Boleh dibaca; isinya teks yang sudah dibersihkan.
    Speak(String),
    /// Tidak dibaca karena aturan umum (perintah, tautan, terlalu pendek, ...).
    Skipped(String),
    /// Diblokir oleh mode filter (kata terlarang, ...).
    Filtered(String),
}

pub fn evaluate(raw: &str, tts: &TtsSettings, filter: &FilterSettings) -> Verdict {
    let mut text = collapse_ws(raw);
    if text.is_empty() {
        return Verdict::Skipped("kosong".into());
    }
    if tts.skip_commands && (text.starts_with('!') || text.starts_with('/')) {
        return Verdict::Skipped("perintah chat".into());
    }

    if tts.strip_urls {
        let kept: Vec<&str> = text.split(' ').filter(|t| !is_url(t)).collect();
        if kept.is_empty() {
            return Verdict::Skipped("hanya tautan".into());
        }
        text = kept.join(" ");
    }

    if tts.strip_emoji {
        text = strip_emoji(&text);
        text = collapse_ws(&text);
    }

    // Filter dicek sebelum huruf berulang diringkas agar "anjiiing" tetap tertangkap.
    if filter.enabled {
        let words = WordSet::new(&filter.words, filter.smart);
        if !words.is_empty() {
            match filter.action {
                FilterAction::SkipComment => {
                    if let Some(hit) = words.find_in_text(&text, filter.whole_word, filter.smart) {
                        return Verdict::Filtered(format!("kata terlarang: {hit}"));
                    }
                }
                FilterAction::CensorWord => {
                    if let Some(hit) = words.phrase_hit(&text, filter.smart) {
                        return Verdict::Filtered(format!("frasa terlarang: {hit}"));
                    }
                    let mut first_hit: Option<String> = None;
                    let kept: Vec<&str> = text
                        .split(' ')
                        .filter(
                            |t| match words.find_in_token(t, filter.whole_word, filter.smart) {
                                Some(h) => {
                                    first_hit.get_or_insert(h);
                                    false
                                }
                                None => true,
                            },
                        )
                        .collect();
                    if kept.is_empty() {
                        return Verdict::Filtered(format!(
                            "semua kata disensor: {}",
                            first_hit.unwrap_or_default()
                        ));
                    }
                    let rest = kept.join(" ");
                    if let Some(hit) = words.spaced_hit(&rest, filter.whole_word, filter.smart) {
                        return Verdict::Filtered(format!("kata terlarang: {hit}"));
                    }
                    text = rest;
                }
            }
        }
    }

    if tts.collapse_repeats {
        text = collapse_repeats(&text);
    }
    let text = collapse_ws(&text);

    let letters = text.chars().filter(|c| c.is_alphanumeric()).count();
    if letters == 0 {
        return Verdict::Skipped("tidak ada huruf/angka".into());
    }
    if filter.enabled && letters < filter.min_letters {
        return Verdict::Skipped("terlalu pendek".into());
    }

    Verdict::Speak(truncate_words(&text, tts.max_chars))
}

/// Cek aturan bahasa (hanya baca / jangan baca bahasa tertentu).
pub fn language_allowed(lang: &str, filter: &FilterSettings) -> Result<(), String> {
    if !filter.enabled {
        return Ok(());
    }
    let only = parse_codes(&filter.only_langs);
    if !only.is_empty() && !only.iter().any(|c| c == lang) {
        return Err(format!("bahasa {lang} tidak diizinkan"));
    }
    let block = parse_codes(&filter.block_langs);
    if block.iter().any(|c| c == lang) {
        return Err(format!("bahasa {lang} diblokir"));
    }
    Ok(())
}

// ---------------------------------------------------------------- pembersih

pub fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_url(token: &str) -> bool {
    let t = token.to_lowercase();
    t.starts_with("http://") || t.starts_with("https://") || t.starts_with("www.")
}

pub fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF
        | 0xFE00..=0xFE0F | 0x200D | 0x20E3 | 0xE0020..=0xE007F
        | 0xA9 | 0xAE | 0x2122 | 0x203C | 0x2049 | 0x2190..=0x21FF | 0x2934 | 0x2935)
}

pub fn strip_emoji(s: &str) -> String {
    s.chars()
        .map(|c| if is_emoji(c) { ' ' } else { c })
        .collect()
}

/// "aaaaaa" -> "aa", "wkwkwkwkwk" -> "wkwk".
pub fn collapse_repeats(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let mut out: Vec<char> = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        let mut matched = false;
        for len in 1..=4usize {
            if i + len > n {
                break;
            }
            let unit = &chars[i..i + len];
            let mut count = 1;
            while i + (count + 1) * len <= n
                && &chars[i + count * len..i + (count + 1) * len] == unit
            {
                count += 1;
            }
            if count > 2 {
                out.extend_from_slice(unit);
                out.extend_from_slice(unit);
                i += count * len;
                matched = true;
                break;
            }
        }
        if !matched {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.into_iter().collect()
}

/// Potong ke `max` karakter, usahakan di batas kata.
pub fn truncate_words(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(pos) if pos * 10 >= cut.len() * 6 => cut[..pos].trim_end().to_string(),
        _ => cut.trim_end().to_string(),
    }
}

// ------------------------------------------------------------------- filter

fn leet(c: char) -> char {
    match c {
        '0' => 'o',
        '1' | '!' | '|' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        _ => c,
    }
}

/// Bentuk "pintar": huruf kecil, leetspeak dipetakan, huruf berulang diringkas,
/// semua tanda baca dibuang.
fn smart_form(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last: Option<char> = None;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let c = leet(c);
        if !c.is_alphanumeric() {
            continue;
        }
        if last == Some(c) {
            continue;
        }
        out.push(c);
        last = Some(c);
    }
    out
}

fn edge_trim(token: &str) -> &str {
    token.trim_matches(|c: char| !c.is_alphanumeric())
}

/// Kata terlarang yang lebih pendek dari ini hanya cocok sebagai kata utuh.
const MIN_SUBSTRING_LEN: usize = 4;

struct WordSet {
    /// (kata asli huruf kecil, bentuk pintar)
    items: Vec<(String, String)>,
}

impl WordSet {
    fn new(list: &str, _smart: bool) -> Self {
        let items = list
            .lines()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let sm = smart_form(&l);
                (l, sm)
            })
            .filter(|(_, sm)| !sm.is_empty())
            .collect();
        Self { items }
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Cek satu token (satu kata). Mengembalikan kata terlarang yang cocok.
    ///
    /// Kata terlarang yang pendek (< 4 huruf) hanya cocok bila SATU KATA PENUH,
    /// supaya "eek" tidak ikut memblokir "sekali", "cek", atau "week".
    fn find_in_token(&self, token: &str, whole: bool, smart: bool) -> Option<String> {
        let plain = token.to_lowercase();
        let plain_trim = edge_trim(&plain);
        let sm = if smart {
            smart_form(token)
        } else {
            String::new()
        };
        for (word, word_sm) in &self.items {
            if word.contains(' ') {
                continue; // frasa ditangani terpisah
            }
            let exact = whole
                || word.chars().count() < MIN_SUBSTRING_LEN
                || word_sm.chars().count() < MIN_SUBSTRING_LEN;
            let hit_plain = if exact {
                plain_trim == word
            } else {
                plain.contains(word.as_str())
            };
            let hit_smart = smart
                && !sm.is_empty()
                && if exact {
                    // Token yang lebih pendek dari kata aslinya tidak dianggap sama
                    // ("ek" bukan "eek").
                    sm == *word_sm && plain_trim.chars().count() >= word.chars().count()
                } else {
                    sm.contains(word_sm.as_str())
                };
            if hit_plain || hit_smart {
                return Some(word.clone());
            }
        }
        None
    }

    /// Frasa (mengandung spasi), mis. "link bio".
    fn phrase_hit(&self, text: &str, smart: bool) -> Option<String> {
        let lower = text.to_lowercase();
        let squashed = if smart {
            smart_form(text)
        } else {
            String::new()
        };
        for (word, word_sm) in &self.items {
            if !word.contains(' ') {
                continue;
            }
            if lower.contains(word.as_str()) {
                return Some(word.clone());
            }
            if smart && !squashed.is_empty() && squashed.contains(word_sm.as_str()) {
                return Some(word.clone());
            }
        }
        None
    }

    /// Huruf yang dipisah spasi/tanda baca, mis. "a n j i n g".
    /// Hanya deretan token berhuruf tunggal yang digabung — kata-kata biasa
    /// ("bab ini") tidak disambung.
    fn spaced_hit(&self, text: &str, whole: bool, smart: bool) -> Option<String> {
        if !smart || whole {
            return None;
        }
        let mut runs: Vec<String> = Vec::new();
        let mut cur = String::new();
        for token in text.split(' ') {
            let t = edge_trim(token);
            if t.chars().count() == 1 {
                cur.push_str(t);
            } else if !cur.is_empty() {
                runs.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            runs.push(cur);
        }
        for run in runs.iter().filter(|r| r.chars().count() >= 3) {
            let squashed = smart_form(run);
            for (word, word_sm) in &self.items {
                if !word.contains(' ')
                    && word_sm.chars().count() >= MIN_SUBSTRING_LEN
                    && squashed.contains(word_sm.as_str())
                {
                    return Some(word.clone());
                }
            }
        }
        None
    }

    fn find_in_text(&self, text: &str, whole: bool, smart: bool) -> Option<String> {
        for token in text.split(' ') {
            if let Some(hit) = self.find_in_token(token, whole, smart) {
                return Some(hit);
            }
        }
        self.phrase_hit(text, smart)
            .or_else(|| self.spaced_hit(text, whole, smart))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(words: &str) -> (TtsSettings, FilterSettings) {
        let t = TtsSettings::default();
        let f = FilterSettings {
            words: words.into(),
            ..FilterSettings::default()
        };
        (t, f)
    }

    #[test]
    fn plain_text_is_spoken() {
        let (t, f) = cfg("");
        assert_eq!(
            evaluate("Halo kak  salam kenal", &t, &f),
            Verdict::Speak("Halo kak salam kenal".into())
        );
    }

    #[test]
    fn commands_urls_and_emoji() {
        let (t, f) = cfg("");
        assert!(matches!(
            evaluate("!play lagu", &t, &f),
            Verdict::Skipped(_)
        ));
        assert!(matches!(
            evaluate("https://contoh.com/x", &t, &f),
            Verdict::Skipped(_)
        ));
        assert_eq!(
            evaluate("keren banget 😍🔥 https://a.co", &t, &f),
            Verdict::Speak("keren banget".into())
        );
        assert!(matches!(evaluate("😂😂😂", &t, &f), Verdict::Skipped(_)));
    }

    #[test]
    fn blocked_word_skips_whole_comment() {
        let (t, f) = cfg("kasar\njudi");
        assert!(matches!(
            evaluate("kamu kasar sekali", &t, &f),
            Verdict::Filtered(_)
        ));
        assert!(matches!(
            evaluate("situs JUDI online", &t, &f),
            Verdict::Filtered(_)
        ));
        assert!(matches!(evaluate("halo semua", &t, &f), Verdict::Speak(_)));
    }

    #[test]
    fn smart_mode_catches_variants() {
        let (t, f) = cfg("anjing");
        assert!(matches!(
            evaluate("dasar a.n.j.i.n.g", &t, &f),
            Verdict::Filtered(_)
        ));
        assert!(matches!(
            evaluate("dasar 4nj1ng", &t, &f),
            Verdict::Filtered(_)
        ));
        assert!(matches!(
            evaluate("dasar anjiiiing", &t, &f),
            Verdict::Filtered(_)
        ));
        assert!(matches!(
            evaluate("dasar a n j i n g", &t, &f),
            Verdict::Filtered(_)
        ));
        let (t, mut f) = cfg("anjing");
        f.smart = false;
        assert!(matches!(
            evaluate("dasar 4nj1ng", &t, &f),
            Verdict::Speak(_)
        ));
    }

    #[test]
    fn short_and_spaced_words_do_not_overblock() {
        // Daftar kata dari pengguna: kata pendek ("eek") dulu memblokir hampir semua komentar.
        let (t, f) = cfg("Bokep\nNgentot\nanjing\nbabi\ntaek\neek\nkentut\nbodoh\ntolol");
        for ok in [
            "sekali lagi ya",
            "cek barang dong",
            "bab ini seru",
            "week end",
            "bebek goreng",
            "mata ekonomi",
            "halo kak salam kenal",
        ] {
            assert!(
                matches!(evaluate(ok, &t, &f), Verdict::Speak(_)),
                "harusnya dibaca: {ok}"
            );
        }
        // Yang memang terlarang tetap tertangkap.
        for bad in ["eek banget", "dasar babi", "a n j i n g", "4nj1ng", "t.o.l.o.l"] {
            assert!(
                matches!(evaluate(bad, &t, &f), Verdict::Filtered(_)),
                "harusnya difilter: {bad}"
            );
        }
    }

    #[test]
    fn whole_word_mode() {
        let (t, mut f) = cfg("ass");
        f.whole_word = true;
        assert!(matches!(evaluate("kelas pagi", &t, &f), Verdict::Speak(_)));
        assert!(matches!(evaluate("you ass", &t, &f), Verdict::Filtered(_)));
    }

    #[test]
    fn censor_mode_drops_only_the_word() {
        let (t, mut f) = cfg("bodoh");
        f.action = FilterAction::CensorWord;
        assert_eq!(
            evaluate("kamu bodoh banget", &t, &f),
            Verdict::Speak("kamu banget".into())
        );
        assert!(matches!(evaluate("bodoh", &t, &f), Verdict::Filtered(_)));
    }

    #[test]
    fn phrases_and_disabled_filter() {
        let (t, f) = cfg("link bio");
        assert!(matches!(
            evaluate("cek link bio ya", &t, &f),
            Verdict::Filtered(_)
        ));
        let (t, mut f) = cfg("kasar");
        f.enabled = false;
        assert!(matches!(evaluate("kasar", &t, &f), Verdict::Speak(_)));
    }

    #[test]
    fn repeats_are_collapsed() {
        assert_eq!(collapse_repeats("aaaaaa"), "aa");
        assert_eq!(collapse_repeats("wkwkwkwkwk"), "wkwk");
        assert_eq!(collapse_repeats("hahahaha lucu"), "haha lucu");
        assert_eq!(collapse_repeats("kopi"), "kopi");
    }

    #[test]
    fn language_rules() {
        let mut f = FilterSettings::default();
        f.only_langs = "id, ms".into();
        assert!(language_allowed("id", &f).is_ok());
        assert!(language_allowed("en", &f).is_err());
        f.only_langs.clear();
        f.block_langs = "ru".into();
        assert!(language_allowed("ru", &f).is_err());
        assert!(language_allowed("id", &f).is_ok());
    }

    #[test]
    fn truncation_prefers_word_boundary() {
        assert_eq!(truncate_words("satu dua tiga empat", 12), "satu dua");
        assert_eq!(truncate_words("pendek", 12), "pendek");
    }
}
