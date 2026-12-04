//! Pengaturan aplikasi (disimpan sebagai config.json di samping .exe).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

pub type Shared = Arc<RwLock<Settings>>;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum FilterAction {
    /// Seluruh komentar tidak dibaca bila mengandung kata terlarang.
    SkipComment,
    /// Hanya kata terlarang yang dilewati, sisanya tetap dibaca.
    CensorWord,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct PlatformToggles {
    pub tiktok: bool,
    pub youtube: bool,
    pub twitch: bool,
}

impl Default for PlatformToggles {
    fn default() -> Self {
        Self {
            tiktok: true,
            youtube: true,
            twitch: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum TtsEngine {
    /// Google Translate TTS: ringan, puluhan bahasa, stabil.
    #[default]
    Google,
    /// Suara Google "Standard" lewat ttsfree.com (Indonesia, Melayu, Inggris).
    /// Bahasa lain / bila gagal otomatis memakai Google.
    TtsFree,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct TtsSettings {
    pub enabled: bool,
    /// Mesin suara yang dipakai.
    pub engine: TtsEngine,
    /// Varian suara "Standard" untuk mesin TtsFree: "A".."D".
    pub voice_variant: String,
    /// Deteksi bahasa tiap komentar (semua bahasa). Bila mati, selalu pakai bahasa utama.
    pub auto_detect: bool,
    /// Kode bahasa utama/cadangan, mis. "id", "ms", "en". Suara selalu dari Google.
    pub default_lang: String,
    /// Batasi deteksi hanya ke bahasa ini (kode dipisah koma). Kosong = semua bahasa.
    pub detect_langs: String,
    pub volume: f32,
    pub speak_name: bool,
    pub max_chars: usize,
    pub queue_max: usize,
    pub user_cooldown_secs: u32,
    pub repeat_window_secs: u32,
    pub sources: PlatformToggles,
    pub read_notifications: bool,
    pub strip_emoji: bool,
    pub strip_urls: bool,
    pub skip_commands: bool,
    pub collapse_repeats: bool,
}

impl Default for TtsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            engine: TtsEngine::default(),
            voice_variant: "A".into(),
            auto_detect: true,
            default_lang: "id".into(),
            detect_langs: String::new(),
            volume: 0.9,
            speak_name: false,
            max_chars: 160,
            queue_max: 15,
            user_cooldown_secs: 4,
            repeat_window_secs: 30,
            sources: PlatformToggles::default(),
            read_notifications: false,
            strip_emoji: true,
            strip_urls: true,
            skip_commands: true,
            collapse_repeats: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct FilterSettings {
    pub enabled: bool,
    /// Satu kata/frasa per baris.
    pub words: String,
    pub whole_word: bool,
    /// Deteksi variasi: a.n.j.i.n.g, 4nj1ng, huruf berulang.
    pub smart: bool,
    pub action: FilterAction,
    /// Komentar yang terfilter juga disembunyikan dari overlay.
    pub hide_from_overlay: bool,
    /// Hanya baca bahasa ini (kode dipisah koma). Kosong = semua.
    pub only_langs: String,
    /// Jangan baca bahasa ini (kode dipisah koma).
    pub block_langs: String,
    /// Komentar dengan huruf lebih sedikit dari ini tidak dibaca.
    pub min_letters: usize,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            words: String::new(),
            whole_word: false,
            smart: true,
            action: FilterAction::SkipComment,
            hide_from_overlay: false,
            only_langs: String::new(),
            block_langs: String::new(),
            min_letters: 2,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub font_size: f32,
    pub opacity: f32,
    pub always_on_top: bool,
    pub show_avatars: bool,
    pub max_entries: usize,
    /// Ukuran jendela terakhir (lebar, tinggi) — diingat saat dibuka lagi.
    pub window_size: [f32; 2],
    /// Posisi jendela terakhir (kiri-atas, dalam titik layar). `None` = pakai posisi bawaan.
    pub window_pos: Option<[f32; 2]>,
    /// Kunci API sign server Euler Stream (opsional, untuk TikTok).
    pub euler_api_key: String,
    /// Alamat sign server TikTok (ubah bila memakai server sendiri).
    pub sign_api_url: String,
    pub tts: TtsSettings,
    pub filter: FilterSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 16.0,
            opacity: 0.90,
            always_on_top: true,
            show_avatars: true,
            max_entries: 60,
            window_size: [DEFAULT_WINDOW.0, DEFAULT_WINDOW.1],
            window_pos: None,
            euler_api_key: String::new(),
            sign_api_url: "https://api.eulerstream.com".into(),
            tts: TtsSettings::default(),
            filter: FilterSettings::default(),
        }
    }
}

/// Ukuran jendela bawaan & batas terkecil yang boleh dipakai.
pub const DEFAULT_WINDOW: (f32, f32) = (460.0, 780.0);
pub const MIN_WINDOW: (f32, f32) = (180.0, 110.0);

/// Lokasi config.json:
/// 1. Mode portabel — bila sudah ada `config.json` di samping .exe, pakai itu.
/// 2. Terpasang (installer) — `%APPDATA%\LiveChatOverlay\config.json`,
///    folder yang pasti bisa ditulis dan tetap ada saat aplikasi di-update.
pub fn config_path() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let portable = exe_dir.join("config.json");
    if portable.exists() {
        return portable;
    }
    match std::env::var_os("APPDATA") {
        Some(appdata) => PathBuf::from(appdata)
            .join("LiveChatOverlay")
            .join("config.json"),
        None => portable,
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut s: Settings = std::fs::read(config_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let path = config_path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, json);
        }
    }

    /// Jaga nilai tetap masuk akal walau config.json diedit manual.
    pub fn sanitize(&mut self) {
        self.font_size = self.font_size.clamp(10.0, 40.0);
        self.opacity = self.opacity.clamp(0.2, 1.0);
        self.max_entries = self.max_entries.clamp(10, 300);
        self.window_size = [
            self.window_size[0].clamp(MIN_WINDOW.0, 4000.0),
            self.window_size[1].clamp(MIN_WINDOW.1, 4000.0),
        ];
        // Posisi yang tidak masuk akal (NaN / jauh di luar layar) dibuang.
        if let Some([x, y]) = self.window_pos {
            if !x.is_finite() || !y.is_finite() || x.abs() > 20_000.0 || y.abs() > 20_000.0 {
                self.window_pos = None;
            }
        }
        self.tts.volume = self.tts.volume.clamp(0.0, 1.0);
        self.tts.max_chars = self.tts.max_chars.clamp(20, 400);
        self.tts.queue_max = self.tts.queue_max.clamp(1, 100);
        self.tts.voice_variant = match self.tts.voice_variant.trim().to_uppercase().as_str() {
            v @ ("A" | "B" | "C" | "D") => v.to_string(),
            _ => "A".to_string(),
        };
        if self.tts.default_lang.trim().is_empty() {
            self.tts.default_lang = "id".into();
        }
        if self.sign_api_url.trim().is_empty() {
            self.sign_api_url = "https://api.eulerstream.com".into();
        }
    }
}

/// "id, en ,ms" -> ["id","en","ms"]
pub fn parse_codes(csv: &str) -> Vec<String> {
    csv.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}
