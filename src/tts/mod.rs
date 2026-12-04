//! Mesin TTS: antrean ucapan, sintesis suara (Google / ttsfree) dan pemutar audio.

pub mod filter;
pub mod google;
pub mod lang;
pub mod ttsfree;

use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;

use crate::config::{Shared, TtsEngine, TtsSettings};
use crate::hub::Hub;

pub struct SpeakJob {
    pub text: String,
    /// Kode bahasa hasil deteksi (mis. "id").
    pub lang: String,
}

/// Antrean ucapan dengan batas panjang: bila penuh, yang terlama dibuang
/// supaya suara tidak tertinggal jauh dari komentar yang sedang tampil.
pub struct SpeechQueue {
    q: Mutex<VecDeque<SpeakJob>>,
    notify: Notify,
    generation: AtomicU64,
}

impl SpeechQueue {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            q: Mutex::new(VecDeque::new()),
            notify: Notify::new(),
            generation: AtomicU64::new(0),
        })
    }

    pub fn push(&self, job: SpeakJob, max: usize) {
        {
            let mut q = self.q.lock().unwrap();
            while q.len() >= max.max(1) {
                q.pop_front();
            }
            q.push_back(job);
        }
        self.notify.notify_one();
    }

    pub fn push_front(&self, job: SpeakJob) {
        self.q.lock().unwrap().push_front(job);
        self.notify.notify_one();
    }

    /// Kosongkan antrean dan hentikan suara yang sedang diputar.
    pub fn clear(&self) {
        self.q.lock().unwrap().clear();
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub(crate) async fn pop(&self) -> SpeakJob {
        loop {
            if let Some(job) = self.q.lock().unwrap().pop_front() {
                return job;
            }
            self.notify.notified().await;
        }
    }
}

// ------------------------------------------------------------------ audio

struct AudioClip {
    data: Vec<u8>,
    generation: u64,
}

#[derive(Clone)]
pub struct AudioHandle {
    tx: mpsc::Sender<AudioClip>,
    pending: Arc<AtomicUsize>,
}

impl AudioHandle {
    fn send(&self, clip: AudioClip) {
        self.pending.fetch_add(1, Ordering::SeqCst);
        if self.tx.send(clip).is_err() {
            self.pending.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }
}

/// Thread pemutar audio. Perangkat audio hanya dibuka saat ada suara dan
/// ditutup lagi setelah 20 detik diam (hemat CPU/baterai).
pub fn spawn_audio(
    queue: Arc<SpeechQueue>,
    settings: Shared,
    report: Arc<dyn Fn(String) + Send + Sync>,
) -> AudioHandle {
    let (tx, rx) = mpsc::channel::<AudioClip>();
    let pending = Arc::new(AtomicUsize::new(0));
    let pending_thread = pending.clone();
    std::thread::Builder::new()
        .name("audio".into())
        .spawn(move || audio_loop(rx, queue, settings, pending_thread, report))
        .expect("gagal membuat thread audio");
    AudioHandle { tx, pending }
}

fn audio_loop(
    rx: mpsc::Receiver<AudioClip>,
    queue: Arc<SpeechQueue>,
    settings: Shared,
    pending: Arc<AtomicUsize>,
    report: Arc<dyn Fn(String) + Send + Sync>,
) {
    use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
    let mut device: Option<(OutputStream, OutputStreamHandle)> = None;
    loop {
        let clip = match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                device = None;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        pending.fetch_sub(1, Ordering::SeqCst);
        if clip.generation != queue.generation() {
            continue;
        }
        if device.is_none() {
            match OutputStream::try_default() {
                Ok(d) => device = Some(d),
                Err(e) => {
                    report(format!("Perangkat audio tidak tersedia: {e}"));
                    continue;
                }
            }
        }
        let Some((_, handle)) = device.as_ref() else {
            continue;
        };
        let sink = match Sink::try_new(handle) {
            Ok(s) => s,
            Err(e) => {
                report(format!("Gagal membuka output audio: {e}"));
                device = None;
                continue;
            }
        };
        let volume = settings.read().map(|s| s.tts.volume).unwrap_or(0.9);
        sink.set_volume(volume);
        match Decoder::new(Cursor::new(clip.data)) {
            Ok(src) => sink.append(src),
            Err(e) => {
                report(format!("Audio tidak bisa didecode: {e}"));
                continue;
            }
        }
        while !sink.empty() {
            if clip.generation != queue.generation() {
                sink.stop();
                break;
            }
            sink.set_volume(settings.read().map(|s| s.tts.volume).unwrap_or(volume));
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

// ----------------------------------------------------------------- worker

/// Mengambil ucapan dari antrean, membuat audio (prefetch 2 klip), lalu mengirim ke pemutar.
pub async fn run_worker(hub: Arc<Hub>, audio: AudioHandle) {
    loop {
        let job = hub.queue.pop().await;
        let generation = hub.queue.generation();
        let tts: TtsSettings = hub
            .settings
            .read()
            .map(|s| s.tts.clone())
            .unwrap_or_default();

        // Jangan menyintesis jauh di depan pemutar (hemat jaringan, mudah dibatalkan).
        while audio.pending() >= 2 && generation == hub.queue.generation() {
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        if generation != hub.queue.generation() {
            continue;
        }

        match synthesize(&hub, &tts, &job).await {
            Ok((clips, label)) => {
                if generation == hub.queue.generation() {
                    for data in clips {
                        audio.send(AudioClip { data, generation });
                    }
                }
                hub.tts_status(format!("OK · {label}"));
            }
            Err(e) => hub.tts_status(format!("Gagal: {e}")),
        }
    }
}

async fn synthesize(
    hub: &Hub,
    tts: &TtsSettings,
    job: &SpeakJob,
) -> Result<(Vec<Vec<u8>>, String), String> {
    // Suara Google "Standard" via ttsfree (id/ms/en). Bahasa lain, atau bila gagal,
    // otomatis memakai Google Translate TTS.
    let mut fallback_note = String::new();
    if tts.engine == TtsEngine::TtsFree && ttsfree::supports(&job.lang) {
        match ttsfree::synth(&hub.http, &job.text, &job.lang, &tts.voice_variant).await {
            Ok(clip) => {
                let label = format!("ttsfree · {} · Standard-{}", job.lang, tts.voice_variant);
                return Ok((vec![clip], label));
            }
            Err(e) => fallback_note = format!(" (ttsfree gagal: {e})"),
        }
    }
    let clips = google::synth(&hub.http, &job.text, &job.lang).await?;
    Ok((clips, format!("Google · {}{fallback_note}", job.lang)))
}
