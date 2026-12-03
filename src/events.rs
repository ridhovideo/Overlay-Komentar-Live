//! Tipe data yang dikirim antar thread (konektor -> hub -> UI/TTS).

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Platform {
    TikTok,
    YouTube,
    Twitch,
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::TikTok, Platform::YouTube, Platform::Twitch];

    pub fn name(self) -> &'static str {
        match self {
            Platform::TikTok => "TikTok",
            Platform::YouTube => "YouTube",
            Platform::Twitch => "Twitch",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Platform::TikTok => "Username atau URL TikTok LIVE",
            Platform::YouTube => "URL LIVE, video ID, atau channel ID",
            Platform::Twitch => "Nama channel atau URL Twitch",
        }
    }

    /// Warna badge platform (RGB).
    pub fn color(self) -> [u8; 3] {
        match self {
            Platform::TikTok => [0xfe, 0x2c, 0x55],
            Platform::YouTube => [0xff, 0x00, 0x00],
            Platform::Twitch => [0x91, 0x46, 0xff],
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Debug, Default)]
pub struct User {
    pub username: String,
    pub nickname: String,
    pub avatar: String,
}

impl User {
    pub fn display_name(&self) -> &str {
        if !self.nickname.is_empty() {
            &self.nickname
        } else if !self.username.is_empty() {
            &self.username
        } else {
            "Penonton"
        }
    }
}

#[derive(Clone, Debug)]
pub enum Part {
    Text(String),
    Image { url: String, alt: String },
}

/// Nasib sebuah komentar di jalur TTS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speech {
    /// TTS mati / platform ini tidak dibaca.
    Off,
    /// Masuk antrean suara.
    Queued,
    /// Diblokir filter (kata terlarang, bahasa, dll).
    Filtered,
    /// Tidak dibaca karena alasan lain (spam, perintah, tautan, kosong).
    Skipped,
}

#[derive(Clone, Debug)]
pub struct ChatMsg {
    pub platform: Platform,
    pub user: User,
    pub text: String,
    pub parts: Vec<Part>,
    pub speech: Speech,
}

#[derive(Clone, Debug)]
pub enum ActivityKind {
    Gift {
        name: String,
        amount: u32,
        image: String,
    },
    Share,
    Follow,
    SuperChat {
        amount: String,
        sticker: String,
    },
    Membership,
    Cheer {
        amount: String,
    },
    Subscription,
}

#[derive(Clone, Debug)]
pub struct Activity {
    pub platform: Platform,
    pub user: User,
    pub kind: ActivityKind,
    pub text: String,
    pub parts: Vec<Part>,
}

impl Activity {
    /// Kalimat ringkas, dipakai untuk tampilan dan (opsional) TTS.
    pub fn sentence(&self) -> String {
        let name = self.user.display_name();
        match &self.kind {
            ActivityKind::Gift {
                name: gift, amount, ..
            } => {
                format!("{name} mengirim {gift} ×{amount}")
            }
            ActivityKind::Share => format!("{name} membagikan LIVE"),
            ActivityKind::Follow => format!("{name} mulai mengikuti host"),
            ActivityKind::SuperChat { amount, .. } => {
                format!("{name} mengirim Super Chat {amount}")
            }
            ActivityKind::Membership => format!("{name} menjadi member"),
            ActivityKind::Cheer { amount } => {
                if self.text.is_empty() {
                    format!("{name} mengirim {amount}")
                } else {
                    format!("{name} mengirim {amount} — {}", self.text)
                }
            }
            ActivityKind::Subscription => format!("{name} berlangganan channel"),
        }
    }
}

/// Perubahan statistik; hanya field `Some` yang diterapkan.
#[derive(Clone, Debug, Default)]
pub struct StatsPatch {
    pub viewers: Option<u64>,
    pub likes: Option<u64>,
    pub top: Option<Vec<User>>,
}

#[derive(Clone, Debug)]
pub struct SourceInfo {
    pub id: String,
    pub platform: Platform,
    pub label: String,
}

/// Gambar yang sudah di-decode (RGBA) untuk dijadikan tekstur oleh UI.
pub struct DecodedImage {
    pub url: String,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

pub enum AppEvent {
    Connected(Result<SourceInfo, String>),
    SourceEnded { id: String, reason: String },
    Chat(ChatMsg),
    Activity(Activity),
    Member { user: User },
    Stats { id: String, patch: StatsPatch },
    Notice(String),
    TtsStatus(String),
    Image(DecodedImage),
    ImageFailed(String),
}

/// Perintah dari UI ke runtime.
pub enum Cmd {
    Connect { platform: Platform, target: String },
    Disconnect(String),
    DisconnectAll,
    TestVoice(String),
    ClearSpeech,
    LoadImage(String),
}
