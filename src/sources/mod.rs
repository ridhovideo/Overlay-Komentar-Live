//! Konektor sumber LIVE (TikTok, YouTube, Twitch) dan pengelolanya.

pub mod tiktok;
mod tiktok_proto;
pub mod twitch;
pub mod youtube;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

use crate::events::*;
use crate::hub::Hub;

/// Konteks yang diterima setiap konektor.
#[derive(Clone)]
pub struct Ctx {
    pub hub: Arc<Hub>,
    pub id: String,
    pub stop: watch::Receiver<bool>,
}

impl Ctx {
    pub fn stopped(&self) -> bool {
        *self.stop.borrow()
    }

    /// Selesai bila pengguna meminta berhenti.
    pub async fn wait_stop(&mut self) {
        loop {
            if *self.stop.borrow() {
                return;
            }
            if self.stop.changed().await.is_err() {
                return;
            }
        }
    }

    /// Tidur; mengembalikan true bila diminta berhenti selama menunggu.
    pub async fn sleep(&mut self, d: Duration) -> bool {
        tokio::select! {
            _ = tokio::time::sleep(d) => false,
            _ = self.wait_stop() => true,
        }
    }
}

/// Jeda sebelum mencoba menyambung ulang (3, 6, 12, 24, 30 detik).
pub fn backoff(attempt: u32) -> Duration {
    Duration::from_secs((3u64 << attempt.min(3)).min(30))
}

pub const MAX_RETRIES: u32 = 6;

pub enum Target {
    TikTok(String),
    YouTube(youtube::YtTarget),
    Twitch(String),
}

pub fn parse_target(platform: Platform, input: &str) -> Result<(String, Target), String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Isi dulu username / URL / ID-nya.".into());
    }
    match platform {
        Platform::TikTok => {
            let u = tiktok::clean_username(input)?;
            Ok((format!("tiktok:{}", u.to_lowercase()), Target::TikTok(u)))
        }
        Platform::YouTube => {
            let t = youtube::parse(input)?;
            Ok((format!("youtube:{}", t.key()), Target::YouTube(t)))
        }
        Platform::Twitch => {
            let c = twitch::clean_channel(input)?;
            Ok((format!("twitch:{c}"), Target::Twitch(c)))
        }
    }
}

pub struct Manager {
    hub: Arc<Hub>,
    running: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
}

impl Manager {
    pub fn new(hub: Arc<Hub>) -> Self {
        Self {
            hub,
            running: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn connect(&self, platform: Platform, input: String) {
        let (id, target) = match parse_target(platform, &input) {
            Ok(v) => v,
            Err(e) => {
                self.hub.emit(AppEvent::Connected(Err(e)));
                return;
            }
        };
        let (tx, rx) = watch::channel(false);
        {
            let mut running = self.running.lock().unwrap();
            if running.contains_key(&id) {
                drop(running);
                self.hub.emit(AppEvent::Connected(Err(format!(
                    "{} ini sudah terhubung.",
                    platform.name()
                ))));
                return;
            }
            running.insert(id.clone(), tx);
        }
        let ctx = Ctx {
            hub: self.hub.clone(),
            id: id.clone(),
            stop: rx,
        };
        let running = self.running.clone();
        tokio::spawn(async move {
            let hub = ctx.hub.clone();
            // Konektor dijalankan di task terpisah: bila ia panic, aplikasi tetap hidup
            // dan sumbernya dibersihkan (tidak ada "sumber hantu").
            let job = tokio::spawn(async move {
                match target {
                    Target::TikTok(user) => tiktok::run(ctx, user).await,
                    Target::YouTube(t) => youtube::run(ctx, t).await,
                    Target::Twitch(channel) => twitch::run(ctx, channel).await,
                }
            });
            let ended = match job.await {
                Ok(ended) => ended,
                Err(_) => {
                    hub.emit(AppEvent::Connected(Err(
                        "Terjadi kesalahan internal pada konektor.".into(),
                    )));
                    Some("kesalahan internal pada konektor".to_string())
                }
            };
            running.lock().unwrap().remove(&id);
            if let Some(reason) = ended {
                hub.emit(AppEvent::SourceEnded { id, reason });
            }
        });
    }

    pub fn disconnect(&self, id: &str) {
        if let Some(tx) = self.running.lock().unwrap().get(id) {
            let _ = tx.send(true);
        }
    }

    pub fn disconnect_all(&self) {
        for tx in self.running.lock().unwrap().values() {
            let _ = tx.send(true);
        }
    }
}
