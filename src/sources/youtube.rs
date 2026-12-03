//! Konektor YouTube Live chat (polling "get_live_chat" milik YouTube, tanpa API key resmi).

use std::time::Duration;

use serde_json::{json, Value};
use tokio::task::JoinHandle;

use super::{backoff, Ctx, MAX_RETRIES};
use crate::events::*;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YtTarget {
    Live(String),
    Channel(String),
    Handle(String),
}

impl YtTarget {
    pub fn key(&self) -> String {
        match self {
            YtTarget::Live(id) => id.clone(),
            YtTarget::Channel(id) => id.clone(),
            YtTarget::Handle(h) => format!("@{}", h.to_lowercase()),
        }
    }

    fn page_url(&self) -> String {
        match self {
            YtTarget::Live(id) => format!("https://www.youtube.com/watch?v={id}&hl=en&gl=US"),
            YtTarget::Channel(id) => {
                format!("https://www.youtube.com/channel/{id}/live?hl=en&gl=US")
            }
            YtTarget::Handle(h) => format!("https://www.youtube.com/@{h}/live?hl=en&gl=US"),
        }
    }
}

fn id11(s: &str) -> Option<String> {
    let id: String = s.chars().take(11).collect();
    (id.chars().count() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(id)
}

fn after<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    s.find(marker).map(|i| &s[i + marker.len()..])
}

fn valid_handle(h: &str) -> bool {
    !h.is_empty()
        && h.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn parse(input: &str) -> Result<YtTarget, String> {
    let s = input.trim();
    if let Some(h) = s.strip_prefix('@') {
        return if valid_handle(h) {
            Ok(YtTarget::Handle(h.to_string()))
        } else {
            Err("Handle YouTube tidak valid.".into())
        };
    }
    if s.contains("youtube.com") || s.contains("youtu.be") {
        if let Some(id) = after(s, "v=").and_then(id11) {
            return Ok(YtTarget::Live(id));
        }
        for marker in ["youtu.be/", "/live/", "/shorts/", "/embed/"] {
            if let Some(id) = after(s, marker).and_then(id11) {
                return Ok(YtTarget::Live(id));
            }
        }
        if let Some(rest) = after(s, "/channel/") {
            let id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if id.starts_with("UC") && id.len() == 24 {
                return Ok(YtTarget::Channel(id));
            }
        }
        if let Some(rest) = after(s, "/@") {
            let h: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
                .collect();
            if valid_handle(&h) {
                return Ok(YtTarget::Handle(h));
            }
        }
        return Err(
            "URL YouTube tidak dikenali. Pakai URL LIVE, video ID, atau channel ID.".into(),
        );
    }
    if s.len() == 24 && s.starts_with("UC") {
        return Ok(YtTarget::Channel(s.to_string()));
    }
    if let Some(id) = id11(s).filter(|id| id.len() == s.len()) {
        return Ok(YtTarget::Live(id));
    }
    Err("Isi URL LIVE YouTube, video ID (11 huruf), channel ID (UC…), atau @handle.".into())
}

// ------------------------------------------------------------ halaman live

struct Page {
    live_id: String,
    api_key: String,
    client_version: String,
    continuation: String,
    channel: String,
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = after(s, start)?;
    rest.find(end).map(|j| &rest[..j])
}

fn find_continuation(html: &str) -> Option<String> {
    // Utamakan continuation di dalam liveChatRenderer; cadangan: yang pertama di halaman.
    let from_chat = after(html, "\"liveChatRenderer\"").and_then(|rest| {
        let window: String = rest.chars().take(6000).collect();
        between(&window, "\"continuation\":\"", "\"").map(str::to_string)
    });
    from_chat.or_else(|| between(html, "\"continuation\":\"", "\"").map(str::to_string))
}

fn channel_name(html: &str) -> Option<String> {
    let rest = after(html, "\"videoDetails\"")?;
    let window: String = rest.chars().take(5000).collect();
    let mut raw = String::new();
    let mut chars = after(&window, "\"author\":\"")?.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                raw.push('\\');
                if let Some(n) = chars.next() {
                    raw.push(n);
                }
            }
            '"' => break,
            c => raw.push(c),
        }
    }
    serde_json::from_str::<String>(&format!("\"{raw}\""))
        .ok()
        .filter(|s| !s.is_empty())
}

fn parse_page(html: &str, target: &YtTarget) -> Result<Page, String> {
    if html.contains("\"isReplay\":true") {
        return Err("Siaran ini sudah selesai (hanya rekaman).".into());
    }
    if !html.contains("\"isLiveNow\":true") {
        return Err("Video/channel ini tidak sedang LIVE.".into());
    }
    let api_key = between(html, "\"INNERTUBE_API_KEY\":\"", "\"")
        .ok_or("INNERTUBE_API_KEY tidak ditemukan")?;
    let client_version = between(html, "\"clientVersion\":\"", "\"").unwrap_or("2.20250101.00.00");
    let continuation = find_continuation(html)
        .ok_or("Chat LIVE tidak tersedia (chat dimatikan atau LIVE sudah selesai).")?;
    let live_id = between(
        html,
        "<link rel=\"canonical\" href=\"https://www.youtube.com/watch?v=",
        "\"",
    )
    .and_then(id11)
    .or_else(|| match target {
        YtTarget::Live(id) => Some(id.clone()),
        _ => None,
    })
    .unwrap_or_default();
    let channel = channel_name(html).unwrap_or_else(|| match target {
        YtTarget::Handle(h) => format!("@{h}"),
        _ => "YouTube".to_string(),
    });
    Ok(Page {
        live_id,
        api_key: api_key.to_string(),
        client_version: client_version.to_string(),
        continuation,
        channel,
    })
}

async fn fetch_page(http: &reqwest::Client, target: &YtTarget) -> Result<Page, String> {
    let resp = http
        .get(target.page_url())
        .header("User-Agent", UA)
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Cookie", "CONSENT=PENDING+987; SOCS=CAI")
        .send()
        .await
        .map_err(|e| format!("Tidak bisa membuka YouTube: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("YouTube membalas HTTP {}", resp.status().as_u16()));
    }
    let html = resp.text().await.map_err(|e| e.to_string())?;
    parse_page(&html, target)
}

// ------------------------------------------------------------- parse chat

#[derive(Debug)]
pub enum YtItem {
    Chat {
        user: User,
        text: String,
        parts: Vec<Part>,
    },
    SuperChat {
        user: User,
        amount: String,
        sticker: String,
        text: String,
        parts: Vec<Part>,
    },
    Membership {
        user: User,
        text: String,
        parts: Vec<Part>,
    },
}

pub struct Batch {
    pub items: Vec<YtItem>,
    pub next: Option<String>,
    pub timeout_ms: u64,
}

fn abs_url(u: &str) -> String {
    if let Some(rest) = u.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        u.to_string()
    }
}

fn last_thumb(v: &Value) -> String {
    v["thumbnails"]
        .as_array()
        .and_then(|a| a.last())
        .and_then(|t| t["url"].as_str())
        .map(abs_url)
        .unwrap_or_default()
}

fn runs_to_parts(runs: &Value) -> (String, Vec<Part>) {
    let mut text = String::new();
    let mut parts = Vec::new();
    for run in runs.as_array().into_iter().flatten() {
        if let Some(t) = run["text"].as_str() {
            text.push_str(t);
            parts.push(Part::Text(t.to_string()));
        } else if let Some(e) = run["emoji"].as_object() {
            let url = e
                .get("image")
                .and_then(|i| i["thumbnails"].as_array())
                .and_then(|a| a.first())
                .and_then(|t| t["url"].as_str())
                .map(abs_url)
                .unwrap_or_default();
            if !url.is_empty() {
                let alt = e
                    .get("shortcuts")
                    .and_then(|s| s.get(0))
                    .and_then(|s| s.as_str())
                    .or_else(|| e.get("emojiId").and_then(|s| s.as_str()))
                    .unwrap_or("emoji")
                    .to_string();
                parts.push(Part::Image { url, alt });
            }
        }
    }
    (text, parts)
}

fn author_of(r: &Value) -> User {
    let name = r["authorName"]["simpleText"]
        .as_str()
        .unwrap_or("Penonton")
        .to_string();
    User {
        username: name.clone(),
        nickname: name,
        avatar: last_thumb(&r["authorPhoto"]),
    }
}

fn parse_item(item: &Value) -> Option<YtItem> {
    if let Some(r) = item.get("liveChatTextMessageRenderer") {
        let (text, parts) = runs_to_parts(&r["message"]["runs"]);
        if parts.is_empty() {
            return None;
        }
        return Some(YtItem::Chat {
            user: author_of(r),
            text,
            parts,
        });
    }
    if let Some(r) = item.get("liveChatPaidMessageRenderer") {
        let (text, parts) = runs_to_parts(&r["message"]["runs"]);
        let amount = r["purchaseAmountText"]["simpleText"]
            .as_str()
            .unwrap_or("")
            .to_string();
        return Some(YtItem::SuperChat {
            user: author_of(r),
            amount,
            sticker: String::new(),
            text,
            parts,
        });
    }
    if let Some(r) = item.get("liveChatPaidStickerRenderer") {
        let amount = r["purchaseAmountText"]["simpleText"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let sticker = last_thumb(&r["sticker"]);
        return Some(YtItem::SuperChat {
            user: author_of(r),
            amount,
            sticker,
            text: String::new(),
            parts: Vec::new(),
        });
    }
    if let Some(r) = item.get("liveChatMembershipItemRenderer") {
        let (text, parts) = runs_to_parts(&r["headerSubtext"]["runs"]);
        return Some(YtItem::Membership {
            user: author_of(r),
            text,
            parts,
        });
    }
    None
}

pub fn parse_response(v: &Value) -> Result<Batch, String> {
    let cont = v
        .get("continuationContents")
        .and_then(|c| c.get("liveChatContinuation"))
        .ok_or("respons chat tidak dikenali")?;
    let items = cont["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.get("addChatItemAction"))
        .filter_map(|a| parse_item(&a["item"]))
        .collect();
    let first = cont["continuations"].as_array().and_then(|a| a.first());
    let data = first
        .and_then(|c| c.as_object())
        .and_then(|o| o.values().next());
    let next = data
        .and_then(|d| d["continuation"].as_str())
        .map(str::to_string);
    let timeout_ms = data
        .and_then(|d| d["timeoutMs"].as_u64())
        .unwrap_or(2000)
        .clamp(1000, 8000);
    Ok(Batch {
        items,
        next,
        timeout_ms,
    })
}

fn context(client_version: &str) -> Value {
    json!({ "client": { "clientName": "WEB", "clientVersion": client_version, "hl": "en", "gl": "US" } })
}

async fn post_json(http: &reqwest::Client, url: &str, body: &Value) -> Result<Value, String> {
    let resp = http
        .post(url)
        .header("User-Agent", UA)
        .header("Origin", "https://www.youtube.com")
        .json(body)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Value>().await.map_err(|e| e.to_string())
}

// ------------------------------------------------------------ statistik

/// "1,234" -> 1234, "1.2K" -> 1200, "3M" -> 3_000_000.
pub fn parse_public_count(text: &str) -> Option<u64> {
    let token = text
        .split_whitespace()
        .find(|t| t.chars().any(|c| c.is_ascii_digit()))?;
    let (num, mult) = match token.chars().last()? {
        'K' | 'k' => (&token[..token.len() - 1], 1_000.0),
        'M' | 'm' => (&token[..token.len() - 1], 1_000_000.0),
        'B' | 'b' => (&token[..token.len() - 1], 1_000_000_000.0),
        _ => (token, 1.0),
    };
    if mult > 1.0 {
        let cleaned: String = num
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
            .collect::<String>()
            .replace(',', ".");
        cleaned
            .parse::<f64>()
            .ok()
            .map(|n| (n * mult).round() as u64)
    } else {
        let digits: String = num.chars().filter(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    }
}

pub fn parse_metadata(v: &Value) -> StatsPatch {
    let mut patch = StatsPatch::default();
    for a in v["actions"].as_array().into_iter().flatten() {
        if let Some(vc) =
            a["updateViewershipAction"]["viewCount"]["videoViewCountRenderer"].as_object()
        {
            let text = vc.get("viewCount").and_then(|c| {
                c["simpleText"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| c["runs"][0]["text"].as_str().map(str::to_string))
            });
            if let Some(n) = text.as_deref().and_then(parse_public_count) {
                patch.viewers = Some(n);
            }
        }
        let toggle = &a["updateToggleButtonTextAction"];
        if toggle["buttonId"].as_str() == Some("TOGGLE_BUTTON_ID_TYPE_LIKE") {
            let text = toggle["defaultText"]["simpleText"]
                .as_str()
                .or_else(|| toggle["defaultText"]["runs"][0]["text"].as_str());
            if let Some(n) = text.and_then(parse_public_count) {
                patch.likes = Some(n);
            }
        }
    }
    patch
}

struct AbortOnDrop(JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn stats_loop(ctx: Ctx, api_key: String, client_version: String, live_id: String) {
    if live_id.is_empty() {
        return;
    }
    let url = format!("https://www.youtube.com/youtubei/v1/updated_metadata?key={api_key}");
    let body = json!({ "context": context(&client_version), "videoId": live_id });
    loop {
        if let Ok(v) = post_json(&ctx.hub.http, &url, &body).await {
            let patch = parse_metadata(&v);
            if patch.viewers.is_some() || patch.likes.is_some() {
                ctx.hub.emit(AppEvent::Stats {
                    id: ctx.id.clone(),
                    patch,
                });
            }
        }
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
}

// ---------------------------------------------------------------- jalankan

fn emit_item(ctx: &Ctx, item: YtItem, silent: bool) {
    let platform = Platform::YouTube;
    match item {
        YtItem::Chat { user, text, parts } => {
            let msg = ChatMsg {
                platform,
                user,
                text,
                parts,
                speech: Speech::Off,
            };
            if silent {
                ctx.hub.chat_silent(msg);
            } else {
                ctx.hub.chat(msg);
            }
        }
        YtItem::SuperChat {
            user,
            amount,
            sticker,
            text,
            parts,
        } => {
            if !silent {
                ctx.hub.activity(Activity {
                    platform,
                    user,
                    kind: ActivityKind::SuperChat { amount, sticker },
                    text,
                    parts,
                });
            }
        }
        YtItem::Membership { user, text, parts } => {
            if !silent {
                ctx.hub.activity(Activity {
                    platform,
                    user,
                    kind: ActivityKind::Membership,
                    text,
                    parts,
                });
            }
        }
    }
}

pub async fn run(mut ctx: Ctx, target: YtTarget) -> Option<String> {
    let http = ctx.hub.http.clone();
    let page = tokio::select! {
        r = fetch_page(&http, &target) => r,
        _ = ctx.wait_stop() => Err("Dibatalkan.".to_string()),
    };
    let page = match page {
        Ok(p) => p,
        Err(e) => {
            ctx.hub.emit(AppEvent::Connected(Err(e)));
            return None;
        }
    };
    ctx.hub.emit(AppEvent::Connected(Ok(SourceInfo {
        id: ctx.id.clone(),
        platform: Platform::YouTube,
        label: page.channel.clone(),
    })));
    let _stats = AbortOnDrop(tokio::spawn(stats_loop(
        ctx.clone(),
        page.api_key.clone(),
        page.client_version.clone(),
        page.live_id.clone(),
    )));

    let url = format!(
        "https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?key={}",
        page.api_key
    );
    let mut continuation = page.continuation;
    let mut fails = 0u32;
    let mut first = true;
    loop {
        if ctx.stopped() {
            return Some("diputuskan".into());
        }
        let body =
            json!({ "context": context(&page.client_version), "continuation": continuation });
        let result = tokio::select! {
            r = post_json(&http, &url, &body) => r.and_then(|v| parse_response(&v)),
            _ = ctx.wait_stop() => return Some("diputuskan".into()),
        };
        match result {
            Ok(batch) => {
                fails = 0;
                for item in batch.items {
                    emit_item(&ctx, item, first);
                }
                first = false;
                match batch.next {
                    Some(next) => continuation = next,
                    None => return Some("LIVE YouTube selesai".into()),
                }
                if ctx.sleep(Duration::from_millis(batch.timeout_ms)).await {
                    return Some("diputuskan".into());
                }
            }
            Err(e) => {
                fails += 1;
                if fails > MAX_RETRIES {
                    return Some(format!("YouTube terputus: {e}"));
                }
                ctx.hub.emit(AppEvent::Notice(format!(
                    "{}: gangguan ({e}), mencoba lagi…",
                    page.channel
                )));
                if ctx.sleep(backoff(fails - 1)).await {
                    return Some("diputuskan".into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(
            parse("https://www.youtube.com/watch?v=dQw4w9WgXcQ").unwrap(),
            YtTarget::Live("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            parse("https://youtu.be/dQw4w9WgXcQ?t=5").unwrap(),
            YtTarget::Live("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            parse("https://www.youtube.com/live/dQw4w9WgXcQ").unwrap(),
            YtTarget::Live("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            parse("dQw4w9WgXcQ").unwrap(),
            YtTarget::Live("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            parse("https://www.youtube.com/channel/UCuAXFkgsw1L7xaCfnd5JJOw").unwrap(),
            YtTarget::Channel("UCuAXFkgsw1L7xaCfnd5JJOw".into())
        );
        assert_eq!(
            parse("@nama.channel").unwrap(),
            YtTarget::Handle("nama.channel".into())
        );
        assert_eq!(
            parse("https://www.youtube.com/@nama/live").unwrap(),
            YtTarget::Handle("nama".into())
        );
        assert!(parse("halo").is_err());
    }

    #[test]
    fn counts() {
        assert_eq!(parse_public_count("1,234 watching now"), Some(1234));
        assert_eq!(parse_public_count("1.2K"), Some(1200));
        assert_eq!(parse_public_count("3M likes"), Some(3_000_000));
        assert_eq!(parse_public_count("tidak ada"), None);
    }

    #[test]
    fn chat_response() {
        let v = json!({"continuationContents":{"liveChatContinuation":{
        "continuations":[{"timedContinuationData":{"continuation":"NEXT","timeoutMs":3000}}],
        "actions":[
          {"addChatItemAction":{"item":{"liveChatTextMessageRenderer":{
             "authorName":{"simpleText":"Budi"},
             "authorPhoto":{"thumbnails":[{"url":"//yt3.ggpht.com/a=s32"},{"url":"//yt3.ggpht.com/a=s64"}]},
             "message":{"runs":[{"text":"halo "},{"emoji":{"emojiId":"x","shortcuts":[":hai:"],"image":{"thumbnails":[{"url":"https://e/1.png"}]}}}]}}}}},
          {"addChatItemAction":{"item":{"liveChatPaidMessageRenderer":{
             "authorName":{"simpleText":"Sultan"},"purchaseAmountText":{"simpleText":"Rp50.000"},
             "message":{"runs":[{"text":"semangat"}]}}}}},
          {"addChatItemAction":{"item":{"liveChatMembershipItemRenderer":{
             "authorName":{"simpleText":"Member"},"headerSubtext":{"runs":[{"text":"Welcome!"}]}}}}}
        ]}}});
        let b = parse_response(&v).unwrap();
        assert_eq!(b.next.as_deref(), Some("NEXT"));
        assert_eq!(b.timeout_ms, 3000);
        assert_eq!(b.items.len(), 3);
        match &b.items[0] {
            YtItem::Chat { user, text, parts } => {
                assert_eq!(user.nickname, "Budi");
                assert_eq!(user.avatar, "https://yt3.ggpht.com/a=s64");
                assert_eq!(text, "halo ");
                assert_eq!(parts.len(), 2);
            }
            _ => panic!("harusnya chat"),
        }
        assert!(matches!(&b.items[1], YtItem::SuperChat { amount, .. } if amount == "Rp50.000"));
        assert!(matches!(&b.items[2], YtItem::Membership { .. }));
    }

    #[test]
    fn page_parsing() {
        let html = r#"<link rel="canonical" href="https://www.youtube.com/watch?v=dQw4w9WgXcQ">
          "INNERTUBE_API_KEY":"KEY123","clientVersion":"2.20260101.00.00"
          "isLiveNow":true "videoDetails":{"videoId":"x","author":"Pak \"Budi\""}
          "liveChatRenderer":{"continuations":[{"reloadContinuationData":{"continuation":"CONT1"}}]}"#;
        let p = parse_page(html, &YtTarget::Live("dQw4w9WgXcQ".into())).unwrap();
        assert_eq!(p.api_key, "KEY123");
        assert_eq!(p.continuation, "CONT1");
        assert_eq!(p.live_id, "dQw4w9WgXcQ");
        assert_eq!(p.channel, "Pak \"Budi\"");
        assert!(parse_page("<html></html>", &YtTarget::Live("dQw4w9WgXcQ".into())).is_err());
    }

    #[test]
    fn metadata() {
        let v = json!({"actions":[
            {"updateViewershipAction":{"viewCount":{"videoViewCountRenderer":{"viewCount":{"simpleText":"1,234 watching now"}}}}},
            {"updateToggleButtonTextAction":{"buttonId":"TOGGLE_BUTTON_ID_TYPE_LIKE","defaultText":{"simpleText":"5.6K"}}}]});
        let p = parse_metadata(&v);
        assert_eq!(p.viewers, Some(1234));
        assert_eq!(p.likes, Some(5600));
    }
}
