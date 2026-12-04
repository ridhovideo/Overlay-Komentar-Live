//! Suara Google "Standard" lewat ttsfree.com — jalur tamu (tanpa akun/API key).
//!
//! Tidak resmi: meniru yang dilakukan halaman webnya. Dibuat hemat dan sopan:
//! satu sesi dipakai ulang, permintaan berurutan (tidak paralel), dan setelah gagal
//! berulang dijeda beberapa menit (aplikasi memakai Google sebagai cadangan).
//! Untuk pemakaian berat, pakai API resmi ttsfree (berbayar).
//!
//! Alur: (1) buka halaman -> cookie sesi + `csrf_token` + `process`;
//!       (2) POST `voicegen.php`; (3) baca `processing.php` (SSE) -> `link_mp3`; (4) unduh mp3.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use reqwest::header::{COOKIE, REFERER, USER_AGENT};
use tokio::sync::Mutex;

const BASE: &str = "https://ttsfree.com";
/// Halaman mana pun cukup: token dari satu halaman berlaku untuk semua bahasa.
const PAGE: &str = "https://ttsfree.com/text-to-speech/malaysian-malay";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Batas karakter per permintaan untuk tamu.
const MAX_CHARS: usize = 450;
/// Sesi diperbarui bila lebih tua dari ini.
const SESSION_TTL: Duration = Duration::from_secs(600);
/// Setelah gagal berulang, jangan coba lagi selama ini.
const PAUSE: Duration = Duration::from_secs(120);
const MAX_FAILS: u32 = 3;

/// Kode bahasa aplikasi -> locale suara ttsfree. `None` = tidak didukung (pakai Google).
fn locale(lang: &str) -> Option<&'static str> {
    match lang {
        "id" => Some("id-ID"),
        "ms" => Some("ms-MY"),
        "en" => Some("en-US"),
        _ => None,
    }
}

pub fn supports(lang: &str) -> bool {
    locale(lang).is_some()
}

#[derive(Clone)]
struct Session {
    cookie: String,
    csrf: String,
    process: String,
    born: Instant,
}

struct State {
    session: Option<Session>,
    fails: u32,
    paused_until: Option<Instant>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            session: None,
            fails: 0,
            paused_until: None,
        })
    })
}

/// Membuat satu klip mp3. `variant` = "A".."D" (Standard-A, dst).
pub async fn synth(
    http: &reqwest::Client,
    text: &str,
    lang: &str,
    variant: &str,
) -> Result<Vec<u8>, String> {
    let locale = locale(lang).ok_or_else(|| format!("ttsfree belum mendukung bahasa {lang}"))?;
    let variant = match variant.trim().to_uppercase().as_str() {
        v @ ("A" | "B" | "C" | "D") => v.to_string(),
        _ => "A".to_string(),
    };
    let voice = format!("{locale}-Standard-{variant}");
    let text = super::filter::truncate_words(text, MAX_CHARS);

    // Kunci dipegang sepanjang permintaan: otomatis berurutan & hemat.
    let mut st = state().lock().await;
    if let Some(until) = st.paused_until {
        if Instant::now() < until {
            return Err("ttsfree dijeda sementara setelah gagal berulang".into());
        }
        st.paused_until = None;
        st.fails = 0;
    }

    let mut last_err = String::from("gagal");
    for attempt in 0..2 {
        let stale = st
            .session
            .as_ref()
            .map_or(true, |s| s.born.elapsed() > SESSION_TTL);
        if attempt > 0 || stale {
            match open_session(http).await {
                Ok(s) => st.session = Some(s),
                Err(e) => {
                    last_err = e;
                    continue;
                }
            }
        }
        let Some(session) = st.session.clone() else {
            continue;
        };
        match convert(http, &session, &text, locale, &voice).await {
            Ok(bytes) => {
                st.fails = 0;
                return Ok(bytes);
            }
            Err(e) => {
                last_err = e;
                st.session = None; // coba lagi dengan sesi baru
            }
        }
    }

    st.fails += 1;
    if st.fails >= MAX_FAILS {
        st.paused_until = Some(Instant::now() + PAUSE);
    }
    Err(last_err)
}

async fn open_session(http: &reqwest::Client) -> Result<Session, String> {
    let resp = http
        .get(PAGE)
        .header(USER_AGENT, UA)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("ttsfree: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("ttsfree halaman HTTP {}", resp.status().as_u16()));
    }
    let cookie = resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(session_cookie)
        .ok_or_else(|| "ttsfree tidak memberi sesi".to_string())?;
    let html = resp.text().await.map_err(|e| format!("ttsfree: {e}"))?;
    let csrf = input_value(&html, "csrf_token")
        .ok_or_else(|| "ttsfree: csrf_token tidak ditemukan (situs berubah?)".to_string())?;
    let process = input_value(&html, "process")
        .ok_or_else(|| "ttsfree: process tidak ditemukan (situs berubah?)".to_string())?;
    Ok(Session {
        cookie,
        csrf,
        process,
        born: Instant::now(),
    })
}

async fn convert(
    http: &reqwest::Client,
    s: &Session,
    text: &str,
    locale: &str,
    voice: &str,
) -> Result<Vec<u8>, String> {
    let cookie = format!("PHPSESSID={}", s.cookie);

    let gen_url = reqwest::Url::parse_with_params(
        &format!("{BASE}/voice/convert/voicegen.php"),
        &[("id", s.process.as_str())],
    )
    .map_err(|e| e.to_string())?;
    let form = [
        ("input_text", text),
        ("select_lang", locale),
        ("voiceID", voice),
        ("voice_service", "voice_goo"),
        ("process", s.process.as_str()),
        ("csrf_token", s.csrf.as_str()),
        ("voice", voice),
        ("volume_range", "0"),
        ("voice_pitch", "0"),
        ("music", ""),
    ];
    let resp = http
        .post(gen_url)
        .header(USER_AGENT, UA)
        .header(COOKIE, &cookie)
        .header(REFERER, PAGE)
        .header("X-Requested-With", "XMLHttpRequest")
        .form(&form)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("ttsfree: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("ttsfree voicegen HTTP {}", resp.status().as_u16()));
    }

    // Progres (SSE) biasanya langsung "finish"; beri beberapa kesempatan.
    let progress_url = reqwest::Url::parse_with_params(
        &format!("{BASE}/voice/convert/processing.php"),
        &[("id", s.process.as_str())],
    )
    .map_err(|e| e.to_string())?;
    let mut link: Option<String> = None;
    for _ in 0..4 {
        let body = http
            .get(progress_url.clone())
            .header(USER_AGENT, UA)
            .header(COOKIE, &cookie)
            .header("Accept", "text/event-stream")
            .timeout(Duration::from_secs(8))
            .send()
            .await;
        if let Ok(resp) = body {
            if let Ok(text) = resp.text().await {
                match parse_progress(&text) {
                    Some(Ok(l)) => {
                        link = Some(l);
                        break;
                    }
                    Some(Err(e)) => return Err(format!("ttsfree: {e}")),
                    None => {}
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    let link = link.ok_or_else(|| "ttsfree: audio belum siap".to_string())?;
    // Cookie hanya dikirim ke ttsfree.com, apa pun isi balasan server.
    if !link.starts_with("https://ttsfree.com/") {
        return Err("ttsfree: alamat audio tidak dikenal".into());
    }

    let audio = http
        .get(&link)
        .header(USER_AGENT, UA)
        .header(COOKIE, &cookie)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("ttsfree: {e}"))?;
    if !audio.status().is_success() {
        return Err(format!("ttsfree unduh HTTP {}", audio.status().as_u16()));
    }
    let bytes = audio.bytes().await.map_err(|e| format!("ttsfree: {e}"))?;
    let looks_mp3 = bytes.starts_with(b"ID3") || (bytes.len() > 2 && bytes[0] == 0xFF && bytes[1] & 0xE0 == 0xE0);
    if !looks_mp3 {
        return Err("ttsfree mengirim data yang bukan mp3".into());
    }
    Ok(bytes.to_vec())
}

// ---------------------------------------------------------------- pembaca

/// "PHPSESSID=abc; path=/; ..." -> "abc"
fn session_cookie(set_cookie: &str) -> Option<String> {
    let first = set_cookie.split(';').next()?;
    let (name, value) = first.split_once('=')?;
    let value = value.trim();
    (name.trim().eq_ignore_ascii_case("PHPSESSID") && !value.is_empty())
        .then(|| value.to_string())
}

/// Nilai atribut `value` dari `<input ... name="NAMA" ...>`, urutan atribut bebas.
fn input_value(html: &str, name: &str) -> Option<String> {
    let needle = format!("name=\"{name}\"");
    let mut rest = html;
    while let Some(i) = rest.find("<input") {
        let from = &rest[i..];
        let end = from.find('>')?;
        let tag = &from[..end];
        if tag.contains(&needle) {
            if let Some(v) = tag.find("value=\"") {
                let val = &tag[v + 7..];
                if let Some(e) = val.find('"') {
                    return Some(val[..e].to_string());
                }
            }
        }
        rest = &from[end..];
    }
    None
}

/// Membaca balasan SSE. `Some(Ok(link))` = selesai, `Some(Err)` = galat dari server,
/// `None` = belum ada hasil akhir.
fn parse_progress(body: &str) -> Option<Result<String, String>> {
    for line in body.lines() {
        let Some(json) = line.trim().strip_prefix("data:") else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json.trim()) else {
            continue;
        };
        match v.get("status").and_then(|s| s.as_str()) {
            Some("finish") => {
                if let Some(link) = v.get("link_mp3").and_then(|l| l.as_str()) {
                    if !link.is_empty() {
                        return Some(Ok(link.to_string()));
                    }
                }
            }
            Some("error") => {
                let mess = v.get("mess").and_then(|m| m.as_str()).unwrap_or("galat");
                return Some(Err(strip_tags(mess)));
            }
            _ => {}
        }
    }
    None
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_languages() {
        assert_eq!(locale("ms"), Some("ms-MY"));
        assert!(supports("id") && supports("en"));
        assert!(!supports("jv"));
    }

    #[test]
    fn reads_cookie_and_inputs() {
        assert_eq!(
            session_cookie("PHPSESSID=abc123; path=/; HttpOnly").as_deref(),
            Some("abc123")
        );
        assert_eq!(session_cookie("other=1; path=/"), None);

        let html = r#"<form><input type="hidden" name="csrf_token" value="tok123">
            <input name="process" type="hidden" value="proc_9-x"><input name="x"></form>"#;
        assert_eq!(input_value(html, "csrf_token").as_deref(), Some("tok123"));
        assert_eq!(input_value(html, "process").as_deref(), Some("proc_9-x"));
        assert_eq!(input_value(html, "nope"), None);
    }

    #[test]
    fn parses_progress_stream() {
        let ok = "data: {\"status\":\"finish\",\"mess\":\"x\",\"link_mp3\":\"https:\\/\\/ttsfree.com\\/a.mp3?file=1\",\"percel\":100}\n\n";
        assert_eq!(
            parse_progress(ok),
            Some(Ok("https://ttsfree.com/a.mp3?file=1".to_string()))
        );
        let busy = "data: {\"status\":\"processing\",\"mess\":\"..\",\"percel\":40}\n";
        assert_eq!(parse_progress(busy), None);
        let err = "data: {\"status\":\"error\",\"mess\":\"<b>Limit</b> habis\"}\n";
        assert_eq!(parse_progress(err), Some(Err("Limit habis".to_string())));
    }
}
