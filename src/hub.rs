//! Hub: titik pusat semua kejadian. Konektor mengirim komentar ke sini; hub
//! memutuskan apakah dibaca TTS (filter, bahasa, anti-spam) lalu meneruskan ke UI.
//! Jalur TTS tidak bergantung pada UI, jadi suara tetap jalan walau jendela di-minimize.

use std::collections::HashMap;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use crate::config::{parse_codes, Settings, Shared, TtsSettings};
use crate::events::*;
use crate::tts::filter::{self, Verdict};
use crate::tts::{lang, SpeakJob, SpeechQueue};

#[derive(Default)]
struct Gate {
    by_user: HashMap<String, Instant>,
    recent: HashMap<String, Instant>,
}

impl Gate {
    /// Anti-spam: jeda per pengguna dan teks yang sama berulang.
    fn allow(&mut self, user: &str, text: &str, cooldown: Duration, window: Duration) -> bool {
        let now = Instant::now();
        if self.by_user.len() > 400 || self.recent.len() > 400 {
            let keep = cooldown.max(window) * 2;
            self.by_user.retain(|_, t| now.duration_since(*t) < keep);
            self.recent.retain(|_, t| now.duration_since(*t) < keep);
        }
        if !cooldown.is_zero() {
            if let Some(t) = self.by_user.get(user) {
                if now.duration_since(*t) < cooldown {
                    return false;
                }
            }
        }
        let norm = text.to_lowercase();
        if !window.is_zero() {
            if let Some(t) = self.recent.get(&norm) {
                if now.duration_since(*t) < window {
                    return false;
                }
            }
        }
        self.by_user.insert(user.to_string(), now);
        self.recent.insert(norm, now);
        true
    }
}

pub struct Hub {
    ui: SyncSender<AppEvent>,
    ctx: eframe::egui::Context,
    pub settings: Shared,
    pub queue: Arc<SpeechQueue>,
    pub http: reqwest::Client,
    pub img_limit: Semaphore,
    gate: Mutex<Gate>,
    last_status: Mutex<String>,
}

fn platform_enabled(tts: &TtsSettings, p: Platform) -> bool {
    match p {
        Platform::TikTok => tts.sources.tiktok,
        Platform::YouTube => tts.sources.youtube,
        Platform::Twitch => tts.sources.twitch,
    }
}

/// Nama pengirim yang bersih untuk dibacakan.
fn clean_name(user: &User) -> String {
    let base = if user.nickname.trim().is_empty() {
        &user.username
    } else {
        &user.nickname
    };
    let cleaned: String = filter::strip_emoji(base)
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_' | '.'))
        .collect();
    let cleaned = filter::collapse_ws(&cleaned.replace(['_', '.'], " "));
    let cleaned: String = cleaned.chars().take(24).collect();
    if cleaned.chars().any(|c| c.is_alphanumeric()) {
        cleaned
    } else {
        "Penonton".to_string()
    }
}

impl Hub {
    pub fn new(
        ui: SyncSender<AppEvent>,
        ctx: eframe::egui::Context,
        settings: Shared,
        http: reqwest::Client,
    ) -> Arc<Self> {
        Arc::new(Self {
            ui,
            ctx,
            settings,
            queue: SpeechQueue::new(),
            http,
            img_limit: Semaphore::new(4),
            gate: Mutex::new(Gate::default()),
            last_status: Mutex::new(String::new()),
        })
    }

    /// Kirim ke UI. Permintaan repaint digabung (30 ms) supaya kejadian beruntun tidak boros CPU.
    pub fn emit(&self, ev: AppEvent) {
        let _ = self.ui.try_send(ev);
        self.ctx.request_repaint_after(Duration::from_millis(30));
    }

    pub fn tts_status(&self, text: String) {
        {
            let mut last = self.last_status.lock().unwrap();
            if *last == text {
                return;
            }
            *last = text.clone();
        }
        self.emit(AppEvent::TtsStatus(text));
    }

    pub fn snapshot(&self) -> Settings {
        self.settings.read().map(|s| s.clone()).unwrap_or_default()
    }

    /// Terima komentar baru dari konektor mana pun.
    pub fn chat(&self, mut msg: ChatMsg) {
        let (speech, hide) = self.decide(&msg);
        msg.speech = speech;
        if hide {
            return;
        }
        self.emit(AppEvent::Chat(msg));
    }

    /// Komentar lama (riwayat saat baru tersambung): tampil di overlay, tidak dibaca TTS.
    pub fn chat_silent(&self, mut msg: ChatMsg) {
        msg.speech = Speech::Off;
        self.emit(AppEvent::Chat(msg));
    }

    /// Terima notifikasi (gift, follow, share, ...).
    pub fn activity(&self, act: Activity) {
        {
            let s = self.settings.read().unwrap();
            if s.tts.enabled && s.tts.read_notifications && platform_enabled(&s.tts, act.platform) {
                if let Verdict::Speak(text) = filter::evaluate(&act.sentence(), &s.tts, &s.filter) {
                    self.queue.push(
                        SpeakJob {
                            text,
                            lang: s.tts.default_lang.clone(),
                        },
                        s.tts.queue_max,
                    );
                }
            }
        }
        self.emit(AppEvent::Activity(act));
    }

    /// Putuskan nasib sebuah komentar. Mengembalikan (status, sembunyikan dari overlay?).
    fn decide(&self, msg: &ChatMsg) -> (Speech, bool) {
        let s = self.settings.read().unwrap();
        let tts = &s.tts;
        if !tts.enabled || !platform_enabled(tts, msg.platform) {
            return (Speech::Off, false);
        }
        let hide_filtered = s.filter.enabled && s.filter.hide_from_overlay;

        let text = match filter::evaluate(&msg.text, tts, &s.filter) {
            Verdict::Speak(t) => t,
            Verdict::Skipped(_) => return (Speech::Skipped, false),
            Verdict::Filtered(_) => return (Speech::Filtered, hide_filtered),
        };

        let default_lang = tts.default_lang.trim().to_lowercase();
        let lang = if tts.auto_detect {
            lang::detect(&text, &default_lang, &parse_codes(&tts.detect_langs))
        } else {
            default_lang
        };
        if filter::language_allowed(&lang, &s.filter).is_err() {
            return (Speech::Filtered, hide_filtered);
        }

        let who = if msg.user.username.is_empty() {
            &msg.user.nickname
        } else {
            &msg.user.username
        };
        let user_key = format!("{}:{}", msg.platform.name(), who);
        let allowed = self.gate.lock().unwrap().allow(
            &user_key,
            &text,
            Duration::from_secs(tts.user_cooldown_secs as u64),
            Duration::from_secs(tts.repeat_window_secs as u64),
        );
        if !allowed {
            return (Speech::Skipped, false);
        }

        let spoken = if tts.speak_name {
            format!("{}. {}", clean_name(&msg.user), text)
        } else {
            text
        };
        self.queue
            .push(SpeakJob { text: spoken, lang }, tts.queue_max);
        (Speech::Queued, false)
    }

    /// Tes suara dari pengaturan (tetap bicara walau TTS sedang dimatikan).
    pub fn test_voice(&self, text: &str) {
        let s = self.settings.read().unwrap();
        let text = filter::collapse_ws(text);
        if text.is_empty() {
            return;
        }
        let default_lang = s.tts.default_lang.trim().to_lowercase();
        let lang = if s.tts.auto_detect {
            lang::detect(&text, &default_lang, &parse_codes(&s.tts.detect_langs))
        } else {
            default_lang
        };
        self.queue.push_front(SpeakJob { text, lang });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{sync_channel, Receiver};
    use std::sync::RwLock;

    fn setup(edit: impl FnOnce(&mut Settings)) -> (Arc<Hub>, Receiver<AppEvent>) {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut s = Settings::default();
        s.tts.enabled = true;
        s.tts.user_cooldown_secs = 0;
        s.tts.repeat_window_secs = 0;
        edit(&mut s);
        let (tx, rx) = sync_channel(64);
        let hub = Hub::new(
            tx,
            eframe::egui::Context::default(),
            Arc::new(RwLock::new(s)),
            reqwest::Client::new(),
        );
        (hub, rx)
    }

    fn msg(user: &str, text: &str) -> ChatMsg {
        ChatMsg {
            platform: Platform::TikTok,
            user: User {
                username: user.into(),
                nickname: user.into(),
                avatar: String::new(),
            },
            text: text.into(),
            parts: vec![Part::Text(text.into())],
            speech: Speech::Off,
        }
    }

    fn speech_of(rx: &Receiver<AppEvent>) -> Option<Speech> {
        match rx.try_recv() {
            Ok(AppEvent::Chat(m)) => Some(m.speech),
            _ => None,
        }
    }

    #[tokio::test]
    async fn spoken_filtered_and_skipped() {
        let (hub, rx) = setup(|s| s.filter.words = "judi".into());
        hub.chat(msg("a", "halo semuanya"));
        assert_eq!(speech_of(&rx), Some(Speech::Queued));
        hub.chat(msg("b", "main JUDI online"));
        assert_eq!(speech_of(&rx), Some(Speech::Filtered));
        hub.chat(msg("c", "!perintah"));
        assert_eq!(speech_of(&rx), Some(Speech::Skipped));
        // hanya satu komentar yang masuk antrean suara
        let job = tokio::time::timeout(Duration::from_secs(1), hub.queue.pop())
            .await
            .unwrap();
        assert_eq!(job.text, "halo semuanya");
    }

    #[tokio::test]
    async fn tts_off_and_platform_off() {
        let (hub, rx) = setup(|s| s.tts.enabled = false);
        hub.chat(msg("a", "halo"));
        assert_eq!(speech_of(&rx), Some(Speech::Off));
        let (hub, rx) = setup(|s| s.tts.sources.tiktok = false);
        hub.chat(msg("a", "halo"));
        assert_eq!(speech_of(&rx), Some(Speech::Off));
    }

    #[tokio::test]
    async fn hide_filtered_from_overlay() {
        let (hub, rx) = setup(|s| {
            s.filter.words = "kasar".into();
            s.filter.hide_from_overlay = true;
        });
        hub.chat(msg("a", "kamu kasar"));
        assert!(rx.try_recv().is_err());
        hub.chat(msg("a", "kamu baik"));
        assert_eq!(speech_of(&rx), Some(Speech::Queued));
    }

    #[tokio::test]
    async fn spam_gate_and_language_filter() {
        let (hub, rx) = setup(|s| {
            s.tts.user_cooldown_secs = 30;
            s.tts.repeat_window_secs = 30;
        });
        hub.chat(msg("a", "halo semua"));
        assert_eq!(speech_of(&rx), Some(Speech::Queued));
        hub.chat(msg("a", "pesan kedua"));
        assert_eq!(speech_of(&rx), Some(Speech::Skipped)); // jeda per pengguna
        hub.chat(msg("b", "halo semua"));
        assert_eq!(speech_of(&rx), Some(Speech::Skipped)); // teks sama berulang

        let (hub, rx) = setup(|s| s.filter.block_langs = "ru".into());
        hub.chat(msg("a", "Привет всем, добро пожаловать в эфир"));
        assert_eq!(speech_of(&rx), Some(Speech::Filtered));
        hub.chat(msg("b", "你好大家，欢迎来到直播间"));
        assert_eq!(speech_of(&rx), Some(Speech::Queued));
    }

    #[tokio::test]
    async fn queue_drops_oldest_and_clear_bumps_generation() {
        let (hub, _rx) = setup(|s| s.tts.queue_max = 2);
        for (i, t) in ["satu", "dua", "tiga"].iter().enumerate() {
            hub.chat(msg(&format!("u{i}"), t));
        }
        let first = hub.queue.pop().await;
        assert_eq!(first.text, "dua"); // "satu" terbuang karena antrean maks. 2
        let g = hub.queue.generation();
        hub.queue.clear();
        assert_eq!(hub.queue.generation(), g + 1);
    }
}
