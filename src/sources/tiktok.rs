//! Konektor TikTok LIVE (tanpa Node.js / Electron).
//!
//! Alur (sama dengan library `tiktok-live-connector` yang dipakai versi lama):
//!   1. Cari Room ID: HTML halaman live -> API live TikTok -> sign server Euler (cadangan).
//!   2. Minta sign server Euler menandatangani & mengambil data awal (protobuf).
//!   3. Buka WebSocket TikTok, kirim "enter room", heartbeat tiap 10 detik, kirim ACK.
//!   4. Decode pesan protobuf (chat, member, like, gift, penonton, follow/share, kontrol).
//!
//! Catatan: ini API tidak resmi dan penanda tangannya (sign server) adalah layanan pihak
//! ketiga (Euler Stream). Jika TikTok/Euler mengubah sesuatu, koneksi bisa gagal.

use std::io::Read;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use tokio::net::TcpStream;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http::HeaderValue, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::tiktok_proto as pb;
use super::{backoff, Ctx, MAX_RETRIES};
use crate::config::Settings;
use crate::events::*;

/// Harus sama dengan yang dikirim ke sign server (mereka menandatangani untuk UA ini).
const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0.0.0 Safari/537.36 Edg/128.0.2739.79";
const OFFLINE: &str = "tidak sedang LIVE";

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub fn clean_username(input: &str) -> Result<String, String> {
    let mut s = input.trim();
    if s.starts_with("http") {
        if let Some(pos) = s.find("/@") {
            s = &s[pos + 2..];
        }
    }
    let s = s.trim_start_matches('@');
    let s = s
        .split(|c| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or("");
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
    {
        return Err("Username TikTok tidak valid (hanya huruf, angka, titik, garis bawah).".into());
    }
    Ok(s.to_string())
}

// ------------------------------------------------------------ cari room id

enum Lookup {
    Live(String),
    Offline,
}

fn parse_sigi(html: &str) -> Result<Lookup, String> {
    const START: &str = "<script id=\"SIGI_STATE\" type=\"application/json\">";
    let i = html
        .find(START)
        .ok_or("tag SIGI_STATE tidak ditemukan (mungkin diblokir TikTok)")?
        + START.len();
    let j = html[i..]
        .find("</script>")
        .ok_or("SIGI_STATE tidak lengkap")?
        + i;
    let v: serde_json::Value =
        serde_json::from_str(&html[i..j]).map_err(|e| format!("SIGI_STATE rusak: {e}"))?;
    let info = &v["LiveRoom"]["liveRoomUserInfo"];
    if info.is_null() {
        return Err("data LiveRoom tidak ada di halaman".into());
    }
    let room_id = info["user"]["roomId"].as_str().unwrap_or("");
    let user_status = info["user"]["status"].as_i64().unwrap_or(0);
    let room_status = info["liveRoom"]["status"].as_i64().unwrap_or(0);
    if room_id.is_empty() || room_id == "0" || user_status == 4 || room_status == 4 {
        Ok(Lookup::Offline)
    } else {
        Ok(Lookup::Live(room_id.to_string()))
    }
}

async fn room_from_html(http: &reqwest::Client, user: &str) -> Result<Lookup, String> {
    let resp = http
        .get(format!("https://www.tiktok.com/@{user}/live"))
        .header("User-Agent", UA)
        .header("Accept", "text/html,application/json,application/protobuf")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Referer", "https://www.tiktok.com/")
        .header("Cookie", "tt-target-idc=useast1a")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let html = resp.text().await.map_err(|e| e.to_string())?;
    parse_sigi(&html)
}

async fn room_from_api(http: &reqwest::Client, user: &str) -> Result<Lookup, String> {
    let url = reqwest::Url::parse_with_params(
        "https://www.tiktok.com/api-live/user/room/",
        &[("aid", "1988"), ("sourceType", "54"), ("uniqueId", user)],
    )
    .map_err(|e| e.to_string())?;
    let resp = http
        .get(url)
        .header("User-Agent", UA)
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Referer", "https://www.tiktok.com/")
        .header("Cookie", "tt-target-idc=useast1a")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if let Some(code) = v["statusCode"].as_i64().filter(|c| *c != 0) {
        return Err(format!("API error {code}"));
    }
    let room_id = v["data"]["user"]["roomId"].as_str().unwrap_or("");
    let status = v["data"]["user"]["status"].as_i64().unwrap_or(0);
    if room_id.is_empty() {
        return Err("roomId tidak ada di respons API".into());
    }
    if room_id == "0" || status == 4 {
        Ok(Lookup::Offline)
    } else {
        Ok(Lookup::Live(room_id.to_string()))
    }
}

async fn room_from_euler(
    http: &reqwest::Client,
    cfg: &Settings,
    user: &str,
) -> Result<String, String> {
    let url = format!(
        "{}/webcast/anchors/{user}/room_id",
        cfg.sign_api_url.trim_end_matches('/')
    );
    let mut req = http
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "live-chat-overlay/4");
    if !cfg.euler_api_key.is_empty() {
        req = req.header("x-api-key", cfg.euler_api_key.trim());
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if matches!(status, 401 | 402 | 403) {
        return Err(format!("ditolak (HTTP {status}), butuh euler_api_key"));
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    match &v["room_id"] {
        serde_json::Value::String(s) if !s.is_empty() => Ok(s.clone()),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        _ => Err(v["message"]
            .as_str()
            .unwrap_or("room_id tidak ada")
            .to_string()),
    }
}

async fn lookup_room(http: &reqwest::Client, user: &str, cfg: &Settings) -> Result<String, String> {
    let mut errors: Vec<String> = Vec::new();
    match room_from_html(http, user).await {
        Ok(Lookup::Live(id)) => return Ok(id),
        Ok(Lookup::Offline) => return Err(format!("@{user} {OFFLINE}.")),
        Err(e) => errors.push(format!("HTML: {e}")),
    }
    match room_from_api(http, user).await {
        Ok(Lookup::Live(id)) => return Ok(id),
        Ok(Lookup::Offline) => return Err(format!("@{user} {OFFLINE}.")),
        Err(e) => errors.push(format!("API: {e}")),
    }
    match room_from_euler(http, cfg, user).await {
        Ok(id) => return Ok(id),
        Err(e) => errors.push(format!("Euler: {e}")),
    }
    Err(format!(
        "Gagal mendapatkan Room ID @{user}: {}. Pastikan username benar dan akun sedang LIVE.",
        errors.join(" | ")
    ))
}

// ------------------------------------------------------------- sign server

struct Signed {
    result: pb::FetchResult,
    cookie: String,
    room_id: String,
}

async fn fetch_signed(
    http: &reqwest::Client,
    cfg: &Settings,
    room_id: &str,
) -> Result<Signed, String> {
    let mut url = reqwest::Url::parse(&format!(
        "{}/webcast/rooms/{room_id}/connect",
        cfg.sign_api_url.trim_end_matches('/')
    ))
    .map_err(|e| format!("sign_api_url tidak valid: {e}"))?;
    url.query_pairs_mut()
        .append_pair("client", "ttlive-node")
        .append_pair("user_agent", UA)
        .append_pair("client_enter", "true")
        .append_pair("platform", "web");

    let mut req = http
        .get(url)
        .header("Accept", "application/protobuf,application/json")
        .header("User-Agent", "tiktok-live-connector/2.5.0 win32");
    if !cfg.euler_api_key.is_empty() {
        req = req.header("x-api-key", cfg.euler_api_key.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("tidak bisa menghubungi sign server: {e}"))?;
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let body = resp.bytes().await.map_err(|e| e.to_string())?;

    let message = || {
        serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(160).collect())
    };
    match status {
        200 => {}
        429 => {
            return Err(format!(
                "Sign server membatasi koneksi (terlalu banyak): {}. Coba lagi nanti atau isi euler_api_key di config.json.",
                message()
            ))
        }
        401 | 402 | 403 => {
            return Err(format!(
                "Sign server menolak (HTTP {status}): {}. Buat API key di eulerstream.com lalu isi euler_api_key di config.json.",
                message()
            ))
        }
        _ => return Err(format!("Sign server error HTTP {status}: {}", message())),
    }

    let cookie = headers
        .get("x-set-tt-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(crate::util::first_cookie_pair)
        .ok_or("sign server tidak memberi cookie (x-set-tt-cookie kosong)")?;
    let room_id = headers
        .get("x-room-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .unwrap_or(room_id)
        .to_string();
    let result = pb::FetchResult::decode(body.as_ref())
        .map_err(|e| format!("respons sign server tidak valid: {e}"))?;
    if result.cursor.is_empty() || result.push_server.is_empty() {
        return Err("respons sign server tidak lengkap (cursor/push server kosong)".into());
    }
    Ok(Signed {
        result,
        cookie,
        room_id,
    })
}

// --------------------------------------------------------------- websocket

fn ws_url(room_id: &str, fr: &pb::FetchResult) -> Result<String, String> {
    let mut url = reqwest::Url::parse(&fr.push_server)
        .map_err(|e| format!("push server tidak valid: {e}"))?;
    let browser_version = UA.strip_prefix("Mozilla/").unwrap_or(UA);
    let last_rtt = (fastrand::f64() * 100.0 + 100.0).to_string();
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in [
            ("version_code", "180800"),
            ("aid", "1988"),
            ("app_language", "en"),
            ("app_name", "tiktok_web"),
            ("browser_platform", "MacIntel"),
            ("browser_language", "en-DE"),
            ("browser_name", "Mozilla"),
            ("browser_version", browser_version),
            ("browser_online", "true"),
            ("cookie_enabled", "true"),
            ("tz_name", "Europe/Berlin"),
            ("device_platform", "web"),
            ("identity", "audience"),
            ("live_id", "12"),
            ("webcast_language", "en"),
            ("ws_direct", "0"),
            ("sup_ws_ds_opt", "1"),
            ("update_version_code", "2.0.0"),
            ("did_rule", "3"),
            ("screen_height", "1080"),
            ("screen_width", "1920"),
            ("heartbeat_duration", "0"),
            ("resp_content_type", "protobuf"),
            ("history_comment_count", "6"),
            ("client_enter", "1"),
            ("last_rtt", last_rtt.as_str()),
            ("User-Agent", UA),
            ("compress", "gzip"),
            ("room_id", room_id),
            ("internal_ext", fr.internal_ext.as_str()),
            ("cursor", fr.cursor.as_str()),
        ] {
            q.append_pair(k, v);
        }
        for (k, v) in &fr.route_params {
            if !v.is_empty() {
                q.append_pair(k, v);
            }
        }
    }
    Ok(format!("{}&version_code=270000", url.as_str()))
}

struct Session {
    ws: Ws,
    room_id: i64,
    initial: pb::FetchResult,
}

async fn open(hub: &crate::hub::Hub, user: &str, cfg: &Settings) -> Result<Session, String> {
    let http = &hub.http;
    let room = lookup_room(http, user, cfg).await?;
    let signed = fetch_signed(http, cfg, &room).await?;
    let url = ws_url(&signed.room_id, &signed.result)?;
    let mut req = url.into_client_request().map_err(|e| e.to_string())?;
    {
        let h = req.headers_mut();
        h.insert("User-Agent", HeaderValue::from_static(UA));
        h.insert(
            "Cookie",
            HeaderValue::from_str(&signed.cookie)
                .map_err(|_| "cookie dari sign server tidak valid")?,
        );
    }
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(20),
        tokio_tungstenite::connect_async(req),
    )
    .await
    .map_err(|_| "waktu habis saat membuka WebSocket TikTok".to_string())?
    .map_err(|e| format!("WebSocket TikTok ditolak: {e}"))?;
    Ok(Session {
        ws,
        room_id: signed.room_id.parse().unwrap_or(0),
        initial: signed.result,
    })
}

fn frame(payload_type: &str, payload: Vec<u8>, log_id: i64) -> Message {
    let f = pb::PushFrame {
        log_id,
        payload_encoding: "pb".into(),
        payload_type: payload_type.into(),
        payload,
        ..Default::default()
    };
    Message::Binary(f.encode_to_vec().into())
}

fn gunzip_if_needed(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() > 2 && data[0] == 0x1f && data[1] == 0x8b && data[2] == 8 {
        let mut out = Vec::with_capacity(data.len() * 3);
        flate2::read::GzDecoder::new(data)
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip: {e}"))?;
        Ok(out)
    } else {
        Ok(data.to_vec())
    }
}

// ----------------------------------------------------------------- dispatch

#[derive(Default)]
struct Pending {
    patch: StatsPatch,
    dirty: bool,
}

fn first_url(img: Option<&pb::ImageModel>) -> String {
    img.and_then(|i| i.url_list.first())
        .cloned()
        .unwrap_or_default()
}

fn user_of(u: Option<&pb::User>) -> User {
    let Some(u) = u else {
        return User {
            username: "penonton".into(),
            nickname: "Penonton".into(),
            avatar: String::new(),
        };
    };
    let username = if u.display_id.is_empty() {
        "penonton".to_string()
    } else {
        u.display_id.clone()
    };
    let nickname = if u.nickname.is_empty() {
        username.clone()
    } else {
        u.nickname.clone()
    };
    let avatar = [&u.avatar_thumb, &u.avatar_medium, &u.avatar_large]
        .iter()
        .map(|i| first_url(i.as_ref()))
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    User {
        username,
        nickname,
        avatar,
    }
}

fn emote_part(e: &pb::EmoteModel) -> Option<Part> {
    let url = first_url(e.image.as_ref());
    if url.is_empty() {
        None
    } else {
        let alt = if e.emote_id.is_empty() {
            "emote".to_string()
        } else {
            e.emote_id.clone()
        };
        Some(Part::Image { url, alt })
    }
}

fn send_chat(ctx: &Ctx, msg: ChatMsg, silent: bool) {
    if silent {
        ctx.hub.chat_silent(msg);
    } else {
        ctx.hub.chat(msg);
    }
}

/// Mengembalikan true bila siaran berakhir.
fn dispatch(ctx: &Ctx, m: &pb::ProtoMessage, silent: bool, pending: &mut Pending) -> bool {
    let p = m.payload.as_slice();
    match m.method.as_str() {
        "WebcastChatMessage" => {
            if let Ok(c) = pb::ChatMessage::decode(p) {
                let mut parts = Vec::new();
                if !c.content.is_empty() {
                    parts.push(Part::Text(c.content.clone()));
                }
                parts.extend(
                    c.emotes
                        .iter()
                        .filter_map(|e| e.emote.as_ref().and_then(emote_part)),
                );
                if !parts.is_empty() {
                    send_chat(
                        ctx,
                        ChatMsg {
                            platform: Platform::TikTok,
                            user: user_of(c.user.as_ref()),
                            text: c.content,
                            parts,
                            speech: Speech::Off,
                        },
                        silent,
                    );
                }
            }
        }
        "WebcastEmoteChatMessage" => {
            if let Ok(c) = pb::EmoteChatMessage::decode(p) {
                let parts: Vec<Part> = c.emote_list.iter().filter_map(emote_part).collect();
                if !parts.is_empty() {
                    send_chat(
                        ctx,
                        ChatMsg {
                            platform: Platform::TikTok,
                            user: user_of(c.user.as_ref()),
                            text: String::new(),
                            parts,
                            speech: Speech::Off,
                        },
                        silent,
                    );
                }
            }
        }
        "WebcastMemberMessage" => {
            if !silent {
                if let Ok(c) = pb::MemberMessage::decode(p) {
                    ctx.hub.emit(AppEvent::Member {
                        user: user_of(c.user.as_ref()),
                    });
                }
            }
        }
        "WebcastRoomUserSeqMessage" => {
            if let Ok(c) = pb::RoomUserSeqMessage::decode(p) {
                pending.patch.viewers = Some(c.total.max(0) as u64);
                pending.patch.top = Some(
                    c.ranks
                        .iter()
                        .take(3)
                        .filter_map(|r| r.user.as_ref())
                        .map(|u| user_of(Some(u)))
                        .collect(),
                );
                pending.dirty = true;
            }
        }
        "WebcastLikeMessage" => {
            if let Ok(c) = pb::LikeMessage::decode(p) {
                if c.total > 0 {
                    pending.patch.likes = Some(c.total as u64);
                    pending.dirty = true;
                }
            }
        }
        "WebcastGiftMessage" => {
            if let Ok(c) = pb::GiftMessage::decode(p) {
                let gift_type = c.gift.as_ref().map(|g| g.gift_type).unwrap_or(0);
                // Hadiah beruntun (type 1) baru ditampilkan saat streak selesai.
                if gift_type == 1 && c.repeat_end == 0 {
                    return false;
                }
                if !silent {
                    let g = c.gift.as_ref();
                    let name = g
                        .map(|g| g.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| "Gift".into());
                    let amount = [c.repeat_count, c.combo_count, 1]
                        .into_iter()
                        .find(|n| *n > 0)
                        .unwrap_or(1) as u32;
                    ctx.hub.activity(Activity {
                        platform: Platform::TikTok,
                        user: user_of(c.user.as_ref()),
                        kind: ActivityKind::Gift {
                            name,
                            amount,
                            image: first_url(g.and_then(|g| g.image.as_ref())),
                        },
                        text: String::new(),
                        parts: Vec::new(),
                    });
                }
            }
        }
        "WebcastSocialMessage" => {
            if !silent {
                if let Ok(c) = pb::SocialMessage::decode(p) {
                    let key = c
                        .common
                        .as_ref()
                        .and_then(|c| c.display_text.as_ref())
                        .map(|t| t.key.to_lowercase())
                        .unwrap_or_default();
                    let kind = if key.contains("follow") {
                        Some(ActivityKind::Follow)
                    } else if key.contains("share") {
                        Some(ActivityKind::Share)
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        ctx.hub.activity(Activity {
                            platform: Platform::TikTok,
                            user: user_of(c.user.as_ref()),
                            kind,
                            text: String::new(),
                            parts: Vec::new(),
                        });
                    }
                }
            }
        }
        "WebcastControlMessage" => {
            if let Ok(c) = pb::ControlMessage::decode(p) {
                if c.action == pb::CONTROL_STREAM_ENDED || c.action == pb::CONTROL_STREAM_SUSPENDED
                {
                    return true;
                }
            }
        }
        _ => {}
    }
    false
}

fn handle_result(ctx: &Ctx, fr: &pb::FetchResult, silent_all: bool, pending: &mut Pending) -> bool {
    let mut ended = false;
    for m in &fr.messages {
        if dispatch(ctx, m, silent_all || m.is_history, pending) {
            ended = true;
        }
    }
    ended
}

fn flush(ctx: &Ctx, pending: &mut Pending) {
    if pending.dirty {
        pending.dirty = false;
        let patch = std::mem::take(&mut pending.patch);
        ctx.hub.emit(AppEvent::Stats {
            id: ctx.id.clone(),
            patch,
        });
    }
}

/// Mengembalikan (ack yang perlu dikirim, siaran berakhir?).
fn on_frame(
    ctx: &Ctx,
    bytes: &[u8],
    pending: &mut Pending,
) -> Result<(Option<Message>, bool), String> {
    let f = pb::PushFrame::decode(bytes).map_err(|e| e.to_string())?;
    if f.payload_encoding != "pb" || f.payload.is_empty() || f.payload_type != "msg" {
        return Ok((None, false));
    }
    let payload = gunzip_if_needed(&f.payload)?;
    let fr = pb::FetchResult::decode(payload.as_slice()).map_err(|e| e.to_string())?;
    let ack = (fr.need_ack && f.log_id != 0 && !fr.internal_ext.is_empty())
        .then(|| frame("ack", fr.internal_ext.clone().into_bytes(), f.log_id));
    let ended = handle_result(ctx, &fr, false, pending);
    Ok((ack, ended))
}

enum End {
    Stopped,
    StreamEnded,
    Dropped(String),
}

async fn serve(ctx: &mut Ctx, mut s: Session) -> End {
    let mut pending = Pending::default();
    let initial = std::mem::take(&mut s.initial);
    let ended = handle_result(ctx, &initial, true, &mut pending);
    flush(ctx, &mut pending);
    if ended {
        return End::StreamEnded;
    }

    let enter = pb::ImEnterRoom {
        room_id: s.room_id,
        live_id: 12,
        identity: "audience".into(),
        enter_unique_id: fastrand::i64(1..i64::MAX),
        filter_welcome_msg: "0".into(),
        ..Default::default()
    };
    if let Err(e) =
        s.ws.send(frame("im_enter_room", enter.encode_to_vec(), 0))
            .await
    {
        return End::Dropped(e.to_string());
    }

    let mut heartbeat = tokio::time::interval(Duration::from_secs(10));
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await;
    let mut flusher = tokio::time::interval(Duration::from_secs(1));
    flusher.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut seq: i64 = 1;
    let mut last_rx = Instant::now();

    loop {
        tokio::select! {
            _ = ctx.wait_stop() => {
                let _ = s.ws.close(None).await;
                return End::Stopped;
            }
            _ = flusher.tick() => flush(ctx, &mut pending),
            _ = heartbeat.tick() => {
                if last_rx.elapsed() > Duration::from_secs(75) {
                    return End::Dropped("tidak ada data dari TikTok".into());
                }
                let hb = pb::HeartBeat { room_id: s.room_id, send_packet_seq_id: seq };
                seq += 1;
                if let Err(e) = s.ws.send(frame("hb", hb.encode_to_vec(), 0)).await {
                    return End::Dropped(e.to_string());
                }
            }
            msg = s.ws.next() => match msg {
                Some(Ok(Message::Binary(bytes))) => {
                    last_rx = Instant::now();
                    match on_frame(ctx, &bytes, &mut pending) {
                        Ok((ack, ended)) => {
                            if let Some(ack) = ack {
                                if let Err(e) = s.ws.send(ack).await {
                                    return End::Dropped(e.to_string());
                                }
                            }
                            if ended {
                                flush(ctx, &mut pending);
                                let _ = s.ws.close(None).await;
                                return End::StreamEnded;
                            }
                        }
                        Err(_) => {} // satu pesan rusak tidak boleh memutus koneksi
                    }
                }
                Some(Ok(Message::Close(_))) | None => return End::Dropped("server menutup koneksi".into()),
                Some(Ok(_)) => last_rx = Instant::now(),
                Some(Err(e)) => return End::Dropped(e.to_string()),
            }
        }
    }
}

/// Jalankan konektor TikTok sampai berhenti. `None` = gagal sebelum terhubung (error sudah dilaporkan).
pub async fn run(mut ctx: Ctx, user: String) -> Option<String> {
    let label = format!("@{user}");
    let mut announced = false;
    let mut attempt = 0u32;
    let mut reason: String;

    loop {
        if ctx.stopped() {
            return if announced {
                Some("diputuskan".into())
            } else {
                ctx.hub.emit(AppEvent::Connected(Err("Dibatalkan.".into())));
                None
            };
        }
        let hub = ctx.hub.clone();
        let cfg = hub.snapshot();
        let opened = tokio::select! {
            r = open(&hub, &user, &cfg) => r,
            _ = ctx.wait_stop() => continue,
        };
        match opened {
            Ok(session) => {
                if !announced {
                    announced = true;
                    ctx.hub.emit(AppEvent::Connected(Ok(SourceInfo {
                        id: ctx.id.clone(),
                        platform: Platform::TikTok,
                        label: label.clone(),
                    })));
                }
                let started = Instant::now();
                match serve(&mut ctx, session).await {
                    End::Stopped => return Some("diputuskan".into()),
                    End::StreamEnded => return Some("LIVE TikTok selesai".into()),
                    End::Dropped(r) => {
                        if started.elapsed() > Duration::from_secs(60) {
                            attempt = 0;
                        }
                        reason = r;
                    }
                }
            }
            Err(e) => {
                if !announced {
                    ctx.hub.emit(AppEvent::Connected(Err(e)));
                    return None;
                }
                if e.contains(OFFLINE) {
                    return Some("LIVE TikTok selesai".into());
                }
                reason = e;
            }
        }
        attempt += 1;
        if attempt > MAX_RETRIES {
            return Some(format!("TikTok terputus: {reason}"));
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
    fn usernames() {
        assert_eq!(clean_username("@budi.01").unwrap(), "budi.01");
        assert_eq!(
            clean_username("https://www.tiktok.com/@budi_01/live").unwrap(),
            "budi_01"
        );
        assert_eq!(clean_username("  budi  ").unwrap(), "budi");
        assert!(clean_username("bud i!").is_err());
    }

    #[test]
    fn sigi_parsing() {
        let live = r#"<html><script id="SIGI_STATE" type="application/json">{"LiveRoom":{"liveRoomUserInfo":{"user":{"roomId":"7300000000000000001","status":2},"liveRoom":{"status":2}}}}</script></html>"#;
        match parse_sigi(live).unwrap() {
            Lookup::Live(id) => assert_eq!(id, "7300000000000000001"),
            _ => panic!("harusnya live"),
        }
        let off = r#"<script id="SIGI_STATE" type="application/json">{"LiveRoom":{"liveRoomUserInfo":{"user":{"roomId":"","status":4}}}}</script>"#;
        assert!(matches!(parse_sigi(off).unwrap(), Lookup::Offline));
        assert!(parse_sigi("<html></html>").is_err());
    }

    #[test]
    fn websocket_url_contains_signature_parts() {
        let mut fr = pb::FetchResult::default();
        fr.push_server = "wss://webcast-ws.example.com/webcast/im/ws_proxy/".into();
        fr.internal_ext = "a:b|c".into();
        fr.cursor = "cur1".into();
        fr.route_params.insert("sig".into(), "xyz".into());
        let url = ws_url("123", &fr).unwrap();
        assert!(url.starts_with("wss://webcast-ws.example.com/webcast/im/ws_proxy/?"));
        assert!(url.contains("room_id=123"));
        assert!(url.contains("cursor=cur1"));
        assert!(url.contains("sig=xyz"));
        assert!(url.contains("compress=gzip"));
        assert!(url.ends_with("&version_code=270000"));
    }

    #[test]
    fn gzip_detection() {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(b"halo dunia").unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(gunzip_if_needed(&gz).unwrap(), b"halo dunia");
        assert_eq!(gunzip_if_needed(b"plain").unwrap(), b"plain");
    }
}
