//! Font aksara dunia dimuat SESUAI KEBUTUHAN: font CJK/Arab/Thai/India (puluhan MB)
//! baru dibaca dari sistem saat ada komentar yang memakai aksara itu. Hasilnya RAM kecil
//! untuk penonton yang menulis Latin saja.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Group {
    Han,
    Kana,
    Hangul,
    Arabic,
    Thai,
    Indic,
    Lao,
    Khmer,
    Myanmar,
    Ethiopic,
    Misc,
}

fn group_of(c: char) -> Option<Group> {
    Some(match c as u32 {
        0x3000..=0x303F | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xFF00..=0xFFEF => Group::Han,
        0x3040..=0x30FF | 0x31F0..=0x31FF => Group::Kana,
        0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => Group::Hangul,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => Group::Arabic,
        0x0E00..=0x0E7F => Group::Thai,
        0x0900..=0x0DFF => Group::Indic,
        0x0E80..=0x0EFF => Group::Lao,
        0x1780..=0x17FF => Group::Khmer,
        0x1000..=0x109F => Group::Myanmar,
        0x1200..=0x139F => Group::Ethiopic,
        0x0530..=0x058F | 0x10A0..=0x10FF => Group::Misc,
        _ => return None,
    })
}

fn candidates(g: Group) -> &'static [&'static str] {
    match g {
        Group::Han => &[
            "msyh.ttc",
            "msyh.ttf",
            "simsun.ttc",
            "simhei.ttf",
            "NotoSansCJK-Regular.ttc",
            "PingFang.ttc",
            "wqy-microhei.ttc",
        ],
        Group::Kana => &[
            "YuGothM.ttc",
            "meiryo.ttc",
            "msgothic.ttc",
            "YuGothR.ttc",
            "NotoSansCJK-Regular.ttc",
            "PingFang.ttc",
        ],
        Group::Hangul => &[
            "malgun.ttf",
            "gulim.ttc",
            "NotoSansCJK-Regular.ttc",
            "AppleSDGothicNeo.ttc",
        ],
        Group::Arabic => &[
            "tahoma.ttf",
            "arial.ttf",
            "segoeui.ttf",
            "NotoSansArabic-Regular.ttf",
            "DejaVuSans.ttf",
            "Arial Unicode.ttf",
        ],
        Group::Thai => &[
            "LeelawUI.ttf",
            "leelawad.ttf",
            "tahoma.ttf",
            "NotoSansThai-Regular.ttf",
            "Thonburi.ttc",
        ],
        Group::Indic => &[
            "Nirmala.ttf",
            "Nirmala.ttc",
            "mangal.ttf",
            "NotoSansDevanagari-Regular.ttf",
            "DevanagariSangamMN.ttc",
        ],
        Group::Lao => &["LaoUI.ttf", "NotoSansLao-Regular.ttf"],
        Group::Khmer => &["KhmerUI.ttf", "NotoSansKhmer-Regular.ttf"],
        Group::Myanmar => &["mmrtext.ttf", "NotoSansMyanmar-Regular.ttf"],
        Group::Ethiopic => &["ebrima.ttf", "NotoSansEthiopic-Regular.ttf"],
        Group::Misc => &["segoeui.ttf", "arial.ttf", "DejaVuSans.ttf"],
    }
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(win) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(win).join("Fonts"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
    }
    for d in [
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/truetype/wqy",
        "/usr/share/fonts/noto-cjk",
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ] {
        dirs.push(PathBuf::from(d));
    }
    dirs
}

fn find_font(g: Group) -> Option<PathBuf> {
    let dirs = font_dirs();
    for name in candidates(g) {
        for dir in &dirs {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub struct FontManager {
    defs: FontDefinitions,
    loaded: HashSet<Group>,
}

impl FontManager {
    pub fn new() -> Self {
        Self {
            defs: FontDefinitions::default(),
            loaded: HashSet::new(),
        }
    }

    /// Pastikan font untuk semua aksara di `text` tersedia.
    pub fn ensure(&mut self, ctx: &Context, text: &str) {
        let mut need: Vec<Group> = Vec::new();
        for c in text.chars() {
            if (c as u32) < 0x0530 {
                continue;
            }
            if let Some(g) = group_of(c) {
                if !self.loaded.contains(&g) && !need.contains(&g) {
                    need.push(g);
                }
            }
        }
        if need.is_empty() {
            return;
        }
        let mut added = false;
        for g in need {
            self.loaded.insert(g); // dicoba sekali saja
            let Some(path) = find_font(g) else { continue };
            let name = format!(
                "sys-{}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("font")
            );
            if self.defs.font_data.contains_key(&name) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            self.defs
                .font_data
                .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                self.defs
                    .families
                    .entry(family)
                    .or_default()
                    .push(name.clone());
            }
            added = true;
        }
        if added {
            ctx.set_fonts(self.defs.clone());
        }
    }
}
