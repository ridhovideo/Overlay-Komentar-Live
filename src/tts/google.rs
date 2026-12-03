//! Google Translate TTS: ringan, banyak bahasa, tanpa API key (tidak resmi).

use std::time::Duration;

use super::lang::google_code;

const ENDPOINT: &str = "https://translate.google.com/translate_tts";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Potong teks menjadi bagian <= `max` karakter (batas kata/tanda baca bila bisa).
pub fn split_text(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest: Vec<char> = text.chars().collect();
    while !rest.is_empty() {
        if rest.len() <= max {
            out.push(rest.iter().collect::<String>().trim().to_string());
            break;
        }
        let window = &rest[..max];
        let cut = window
            .iter()
            .rposition(|c| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '.' | ',' | '!' | '?' | '。' | '、' | '！' | '？' | '،' | '؟' | '।'
                    )
            })
            .map(|p| p + 1)
            .filter(|p| *p > max / 3)
            .unwrap_or(max);
        let piece: String = rest[..cut].iter().collect();
        let piece = piece.trim();
        if !piece.is_empty() {
            out.push(piece.to_string());
        }
        rest.drain(..cut);
    }
    out.retain(|s| !s.is_empty());
    out
}

/// Mengembalikan beberapa potongan MP3 (diputar berurutan).
pub async fn synth(http: &reqwest::Client, text: &str, lang: &str) -> Result<Vec<Vec<u8>>, String> {
    let tl = google_code(lang);
    let mut clips = Vec::new();
    for chunk in split_text(text, 180) {
        let url = reqwest::Url::parse_with_params(
            ENDPOINT,
            &[
                ("ie", "UTF-8"),
                ("client", "tw-ob"),
                ("tl", tl.as_str()),
                ("q", chunk.as_str()),
            ],
        )
        .map_err(|e| e.to_string())?;
        let resp = http
            .get(url)
            .header("User-Agent", UA)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!(
                "Google TTS HTTP {} (bahasa {tl})",
                resp.status().as_u16()
            ));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        if bytes.is_empty() {
            return Err("Google TTS mengirim audio kosong".into());
        }
        clips.push(bytes.to_vec());
    }
    if clips.is_empty() {
        Err("teks kosong".into())
    } else {
        Ok(clips)
    }
}

#[cfg(test)]
mod tests {
    use super::split_text;

    #[test]
    fn splitting() {
        assert_eq!(split_text("halo dunia", 50), vec!["halo dunia"]);
        let long = "kata ".repeat(100);
        let parts = split_text(&long, 180);
        assert!(parts.len() >= 3);
        assert!(parts.iter().all(|p| p.chars().count() <= 180));
        let cjk = "你".repeat(400);
        assert_eq!(split_text(&cjk, 180).len(), 3);
    }
}
