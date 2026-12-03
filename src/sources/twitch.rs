//! Konektor Twitch chat: IRC anonim lewat WebSocket (tanpa login / token).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::{backoff, Ctx, MAX_RETRIES};
use crate::events::*;

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

const IRC_URL: &str = "wss://irc-ws.chat.twitch.tv:443";
const GQL_URL: &str = "https://gql.twitch.tv/gql";
const GQL_CLIENT_ID: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";

pub fn clean_channel(input: &str) -> Result<String, String> {
    let mut s = input.trim();
    if let Some(i) = s.find("twitch.tv/") {
        s = &s[i + "twitch.tv/".len()..];
    }
    let s = s.trim_start_matches('#').trim_start_matches('@');
    let s = s
        .split(|c| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if s.is_empty() || s.len() > 25 || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Nama channel Twitch tidak valid.".into());
    }
    Ok(s)
}

// -------------------------------------------------------------- parser IRC

#[derive(Debug, Default)]
pub struct Irc {
    pub tags: HashMap<String, String>,
    pub nick: String,
    pub command: String,
    pub params: Vec<String>,
    pub trailing: Option<String>,
}

fn unescape_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some(':') => out.push(';'),
            Some('\\') => out.push('\\'),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

pub fn parse_line(line: &str) -> Option<Irc> {
    let mut rest = line.trim_end_matches(['\r', '\n']);
    if rest.is_empty() {
        return None;
    }
    let mut irc = Irc::default();
    if let Some(r) = rest.strip_prefix('@') {
        let (tags, r) = r.split_once(' ')?;
        for kv in tags.split(';') {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            irc.tags.insert(k.to_string(), unescape_tag(v));
        }
        rest = r.trim_start();
    }
    if let Some(r) = rest.strip_prefix(':') {
        let (prefix, r) = r.split_once(' ')?;
        irc.nick = prefix.split('!').next().unwrap_or("").to_string();
        rest = r.trim_start();
    }
    let (head, trailing) = match rest.split_once(" :") {
        Some((h, t)) => (h, Some(t.to_string())),
        None => (rest, None),
    };
    let mut it = head.split_whitespace();
    irc.command = it.next()?.to_string();
    irc.params = it.map(str::to_string).collect();
    irc.trailing = trailing;
    Some(irc)
}

/// Pecah teks menjadi bagian teks + gambar emote sesuai tag `emotes` ("25:0-4,6-10/1902:12-16").
pub fn split_emotes(text: &str, emotes_tag: &str) -> Vec<Part> {
    let chars: Vec<char> = text.chars().collect();
    let mut ranges: Vec<(usize, usize, String)> = Vec::new();
    for group in emotes_tag.split('/').filter(|g| !g.is_empty()) {
        let Some((id, spans)) = group.split_once(':') else {
            continue;
        };
        for span in spans.split(',') {
            if let Some((a, b)) = span.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    if a <= b && b < chars.len() {
                        ranges.push((a, b, id.to_string()));
                    }
                }
            }
        }
    }
    ranges.sort_by_key(|r| r.0);
    let mut parts = Vec::new();
    let mut pos = 0;
    for (a, b, id) in ranges {
        if a < pos {
            continue;
        }
        if a > pos {
            parts.push(Part::Text(chars[pos..a].iter().collect()));
        }
        parts.push(Part::Image {
            url: format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/1.0"),
            alt: chars[a..=b].iter().collect(),
        });
        pos = b + 1;
    }
    if pos < chars.len() {
        parts.push(Part::Text(chars[pos..].iter().collect()));
    }
    parts
}

fn user_of(irc: &Irc) -> User {
    let nick = if irc.nick.is_empty() {
        irc.tags.get("login").cloned().unwrap_or_default()
    } else {
        irc.nick.clone()
    };
    let name = irc
        .tags
        .get("display-name")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            if nick.is_empty() {
                "Penonton".into()
            } else {
                nick.clone()
            }
        });
    User {
        username: if nick.is_empty() { name.clone() } else { nick },
        nickname: name,
        avatar: String::new(),
    }
}

fn handle_line(ctx: &Ctx, irc: &Irc) {
    match irc.command.as_str() {
        "PRIVMSG" => {
            let raw = irc.trailing.clone().unwrap_or_default();
            let raw = raw
                .strip_prefix("\u{1}ACTION ")
                .map(|s| s.trim_end_matches('\u{1}').to_string())
                .unwrap_or(raw);
            if raw.trim().is_empty() {
                return;
            }
            let parts = split_emotes(
                &raw,
                irc.tags.get("emotes").map(String::as_str).unwrap_or(""),
            );
            let text: String = parts
                .iter()
                .filter_map(|p| {
                    if let Part::Text(t) = p {
                        Some(t.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            let user = user_of(irc);
            if let Some(bits) = irc.tags.get("bits").filter(|b| !b.is_empty() && *b != "0") {
                ctx.hub.activity(Activity {
                    platform: Platform::Twitch,
                    user: user.clone(),
                    kind: ActivityKind::Cheer {
                        amount: format!("{bits} bits"),
                    },
                    text: text.trim().to_string(),
                    parts: Vec::new(),
                });
            }
            ctx.hub.chat(ChatMsg {
                platform: Platform::Twitch,
                user,
                text,
                parts,
                speech: Speech::Off,
            });
        }
        "USERNOTICE" => {
            let id = irc.tags.get("msg-id").map(String::as_str).unwrap_or("");
            if matches!(id, "sub" | "resub" | "subgift" | "anonsubgift") {
                let text = irc.trailing.clone().unwrap_or_default();
                ctx.hub.activity(Activity {
                    platform: Platform::Twitch,
                    user: user_of(irc),
                    kind: ActivityKind::Subscription,
                    text: text.clone(),
                    parts: if text.is_empty() {
                        Vec::new()
                    } else {
                        vec![Part::Text(text)]
                    },
                });
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- koneksi

async fn send(ws: &mut Ws, line: String) -> Result<(), String> {
    ws.send(Message::Text(line.into()))
        .await
        .map_err(|e| e.to_string())
}

async fn open(channel: &str) -> Result<Ws, String> {
    let (mut ws, _) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(IRC_URL),
    )
    .await
    .map_err(|_| "waktu habis menghubungi Twitch".to_string())?
    .map_err(|e| format!("Twitch menolak koneksi: {e}"))?;
    send(&mut ws, "CAP REQ :twitch.tv/tags twitch.tv/commands".into()).await?;
    send(&mut ws, "PASS SCHMOOPIIE".into()).await?;
    send(
        &mut ws,
        format!("NICK justinfan{}", fastrand::u32(10_000..99_999_999)),
    )
    .await?;
    send(&mut ws, format!("JOIN #{channel}")).await?;

    // Tunggu konfirmasi bergabung ke channel.
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        let Ok(Some(msg)) = tokio::time::timeout(Duration::from_secs(12), ws.next()).await else {
            break;
        };
        let Ok(Message::Text(t)) = msg else { continue };
        for line in t.as_str().lines() {
            let Some(irc) = parse_line(line) else {
                continue;
            };
            match irc.command.as_str() {
                "PING" => {
                    send(
                        &mut ws,
                        format!(
                            "PONG :{}",
                            irc.trailing
                                .clone()
                                .unwrap_or_else(|| "tmi.twitch.tv".into())
                        ),
                    )
                    .await?
                }
                "JOIN" | "366" => return Ok(ws),
                "NOTICE" => return Err(format!("Twitch: {}", irc.trailing.unwrap_or_default())),
                _ => {}
            }
        }
    }
    Err("Tidak ada konfirmasi bergabung ke channel Twitch.".into())
}

enum End {
    Stopped,
    Dropped(String),
}

async fn serve(ctx: &mut Ctx, mut ws: Ws) -> End {
    loop {
        tokio::select! {
            _ = ctx.wait_stop() => {
                let _ = ws.close(None).await;
                return End::Stopped;
            }
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(t))) => {
                    for line in t.as_str().lines() {
                        let Some(irc) = parse_line(line) else { continue };
                        match irc.command.as_str() {
                            "PING" => {
                                let pong = format!("PONG :{}", irc.trailing.clone().unwrap_or_else(|| "tmi.twitch.tv".into()));
                                if let Err(e) = send(&mut ws, pong).await {
                                    return End::Dropped(e);
                                }
                            }
                            "RECONNECT" => return End::Dropped("Twitch meminta sambung ulang".into()),
                            _ => handle_line(ctx, &irc),
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None => return End::Dropped("server menutup koneksi".into()),
                Some(Ok(_)) => {}
                Some(Err(e)) => return End::Dropped(e.to_string()),
            }
        }
    }
}

async fn viewers_loop(ctx: Ctx, channel: String) {
    let body = json!({ "query": format!("query {{ user(login: \"{channel}\") {{ stream {{ viewersCount }} }} }}") });
    loop {
        let resp = ctx
            .hub
            .http
            .post(GQL_URL)
            .header("Client-ID", GQL_CLIENT_ID)
            .json(&body)
            .timeout(Duration::from_secs(10))
            .send()
            .await;
        if let Ok(resp) = resp {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                if let Some(n) = v["data"]["user"]["stream"]["viewersCount"].as_u64() {
                    ctx.hub.emit(AppEvent::Stats {
                        id: ctx.id.clone(),
                        patch: StatsPatch {
                            viewers: Some(n),
                            ..Default::default()
                        },
                    });
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub async fn run(mut ctx: Ctx, channel: String) -> Option<String> {
    let label = format!("#{channel}");
    let mut announced = false;
    let mut attempt = 0u32;
    let mut _viewers: Option<AbortOnDrop> = None;
    loop {
        let opened = tokio::select! {
            r = open(&channel) => r,
            _ = ctx.wait_stop() => Err("Dibatalkan.".to_string()),
        };
        let reason = match opened {
            Ok(ws) => {
                if !announced {
                    announced = true;
                    ctx.hub.emit(AppEvent::Connected(Ok(SourceInfo {
                        id: ctx.id.clone(),
                        platform: Platform::Twitch,
                        label: label.clone(),
                    })));
                    _viewers = Some(AbortOnDrop(tokio::spawn(viewers_loop(
                        ctx.clone(),
                        channel.clone(),
                    ))));
                }
                let started = Instant::now();
                match serve(&mut ctx, ws).await {
                    End::Stopped => return Some("diputuskan".into()),
                    End::Dropped(r) => {
                        if started.elapsed() > Duration::from_secs(60) {
                            attempt = 0;
                        }
                        r
                    }
                }
            }
            Err(e) => {
                if !announced {
                    ctx.hub.emit(AppEvent::Connected(Err(e)));
                    return None;
                }
                if ctx.stopped() {
                    return Some("diputuskan".into());
                }
                e
            }
        };
        attempt += 1;
        if attempt > MAX_RETRIES {
            return Some(format!("Twitch terputus: {reason}"));
        }
        ctx.hub.emit(AppEvent::Notice(format!(
            "{label}: terputus ({reason}), menyambung ulang…"
        )));
        if ctx.sleep(backoff(attempt - 1)).await {
            return Some("diputuskan".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels() {
        assert_eq!(
            clean_channel("https://www.twitch.tv/Nama_Channel?x=1").unwrap(),
            "nama_channel"
        );
        assert_eq!(clean_channel("#abc").unwrap(), "abc");
        assert!(clean_channel("a b").is_err());
    }

    #[test]
    fn irc_privmsg() {
        let line = "@badge-info=;display-name=Budi\\sSantoso;emotes=25:0-4;bits=100 :budi!budi@budi.tmi.twitch.tv PRIVMSG #chan :Kappa halo semua";
        let irc = parse_line(line).unwrap();
        assert_eq!(irc.command, "PRIVMSG");
        assert_eq!(irc.nick, "budi");
        assert_eq!(irc.params, vec!["#chan"]);
        assert_eq!(irc.tags["display-name"], "Budi Santoso");
        assert_eq!(irc.trailing.as_deref(), Some("Kappa halo semua"));
        let parts = split_emotes(irc.trailing.as_deref().unwrap(), &irc.tags["emotes"]);
        assert_eq!(parts.len(), 2);
        assert!(matches!(&parts[0], Part::Image { alt, .. } if alt == "Kappa"));
        assert!(matches!(&parts[1], Part::Text(t) if t == " halo semua"));
    }

    #[test]
    fn irc_ping_and_misc() {
        let irc = parse_line("PING :tmi.twitch.tv").unwrap();
        assert_eq!(irc.command, "PING");
        assert_eq!(irc.trailing.as_deref(), Some("tmi.twitch.tv"));
        let irc = parse_line(":tmi.twitch.tv 366 justinfan1 #chan :End of /NAMES list").unwrap();
        assert_eq!(irc.command, "366");
        assert!(parse_line("").is_none());
    }
}
