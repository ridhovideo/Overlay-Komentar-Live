//! Runtime async di thread sendiri: jaringan, konektor, TTS. UI tidak pernah menunggu jaringan.

use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::config::Shared;
use crate::events::*;
use crate::hub::Hub;
use crate::sources::Manager;
use crate::tts;

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(2)
        .build()
        .expect("gagal membuat HTTP client")
}

/// Jalankan runtime di thread latar. Mengembalikan pengirim perintah.
pub fn start(
    ctx: eframe::egui::Context,
    settings: Shared,
    ui_tx: SyncSender<AppEvent>,
    demo: bool,
) -> UnboundedSender<Cmd> {
    let (tx, mut rx) = unbounded_channel::<Cmd>();
    std::thread::Builder::new()
        .name("runtime".into())
        .spawn(move || {
            // 1 thread saja: cukup untuk puluhan koneksi, hemat CPU & RAM.
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("gagal membuat runtime");
            rt.block_on(async move {
                let hub = Hub::new(ui_tx, ctx, settings.clone(), http_client());
                let report = {
                    let hub = hub.clone();
                    Arc::new(move |s: String| hub.tts_status(s))
                        as Arc<dyn Fn(String) + Send + Sync>
                };
                let audio = tts::spawn_audio(hub.queue.clone(), settings, report);
                tokio::spawn(tts::run_worker(hub.clone(), audio));
                let manager = Manager::new(hub.clone());
                if demo {
                    tokio::spawn(demo_feed(hub.clone()));
                }

                while let Some(cmd) = rx.recv().await {
                    match cmd {
                        Cmd::Connect { platform, target } => manager.connect(platform, target),
                        Cmd::Disconnect(id) => manager.disconnect(&id),
                        Cmd::DisconnectAll => manager.disconnect_all(),
                        Cmd::TestVoice(text) => hub.test_voice(&text),
                        Cmd::ClearSpeech => hub.queue.clear(),
                        Cmd::LoadImage(url) => {
                            tokio::spawn(crate::images::load(hub.clone(), url));
                        }
                    }
                }
            });
        })
        .expect("gagal membuat thread runtime");
    tx
}

/// Mode contoh (`--demo`): komentar multi-bahasa palsu untuk mencoba tampilan, TTS, dan filter
/// tanpa perlu sedang LIVE.
async fn demo_feed(hub: Arc<Hub>) {
    let id = "demo:contoh".to_string();
    hub.emit(AppEvent::Connected(Ok(SourceInfo {
        id: id.clone(),
        platform: Platform::TikTok,
        label: "@demo (contoh)".into(),
    })));
    let user = |name: &str| User {
        username: name.to_lowercase(),
        nickname: name.into(),
        avatar: String::new(),
    };
    hub.emit(AppEvent::Stats {
        id,
        patch: StatsPatch {
            viewers: Some(1234),
            likes: Some(56_789),
            top: Some(vec![user("Budi"), user("Sari"), user("Tanaka")]),
        },
    });
    let samples: [(&str, &str); 12] = [
        (
            "Budi",
            "Halo kak, salam kenal dari Bandung! Semangat terus ya livenya",
        ),
        (
            "Alex",
            "Hello everyone, thank you so much for the amazing stream tonight",
        ),
        (
            "Aisyah",
            "Selamat malam semua, terima kasih sebab menonton siaran ini",
        ),
        ("Tanaka", "こんにちは！今日の配信ありがとう"),
        ("Omar", "مرحبا بكم في البث المباشر"),
        ("Somchai", "สวัสดีครับทุกคน ยินดีต้อนรับ"),
        ("Ivan", "Привет всем, добро пожаловать в эфир"),
        ("Wei", "大家好，欢迎来到直播间"),
        ("Minjun", "안녕하세요 여러분 반갑습니다"),
        ("Sari", "wkwkwkwkwkwk lucu banget 😂😂😂"),
        ("Bot", "!play lagu terbaru"),
        ("Spammer", "main judi online di sini, cek link bio"),
    ];
    let mut round = 0u32;
    loop {
        for (name, text) in samples {
            hub.chat(ChatMsg {
                platform: Platform::TikTok,
                user: user(name),
                text: text.to_string(),
                parts: vec![Part::Text(text.to_string())],
                speech: Speech::Off,
            });
            tokio::time::sleep(Duration::from_millis(2500)).await;
        }
        round += 1;
        hub.activity(Activity {
            platform: Platform::TikTok,
            user: user("Dermawan"),
            kind: ActivityKind::Gift {
                name: "Rose".into(),
                amount: round,
                image: String::new(),
            },
            text: String::new(),
            parts: Vec::new(),
        });
    }
}
