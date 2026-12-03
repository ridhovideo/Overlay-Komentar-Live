//! Penyesuaian tampilan teks kanan-ke-kiri (Arab, Persia, Urdu, Ibrani).
//! egui menggambar huruf satu per satu dari kiri ke kanan, jadi huruf Arab harus
//! disambung (bentuk presentasi) dan diurutkan secara visual dulu. TTS tetap memakai teks asli.

use std::borrow::Cow;
use std::sync::OnceLock;

use ar_reshaper::ArabicReshaper;
use unicode_bidi::BidiInfo;

fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

fn is_arabic(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

fn reshaper() -> &'static ArabicReshaper {
    static RESHAPER: OnceLock<ArabicReshaper> = OnceLock::new();
    RESHAPER.get_or_init(ArabicReshaper::default)
}

/// Teks siap tampil. Teks tanpa aksara kanan-ke-kiri dikembalikan apa adanya (tanpa alokasi).
pub fn display(text: &str) -> Cow<'_, str> {
    if !text.chars().any(is_rtl) {
        return Cow::Borrowed(text);
    }
    let shaped = if text.chars().any(is_arabic) {
        reshaper().reshape(text)
    } else {
        text.to_string()
    };
    let info = BidiInfo::new(&shaped, None);
    let mut out = String::with_capacity(shaped.len());
    for para in &info.paragraphs {
        out.push_str(&info.reorder_line(para, para.range.clone()));
    }
    Cow::Owned(out)
}

/// Ganti isi `s` dengan versi siap tampil bila perlu.
pub fn apply(s: &mut String) {
    if let Cow::Owned(shaped) = display(s) {
        *s = shaped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_is_untouched() {
        assert!(matches!(display("Halo kak, salam kenal"), Cow::Borrowed(_)));
        assert!(matches!(display("こんにちは 你好 안녕"), Cow::Borrowed(_)));
    }

    #[test]
    fn arabic_is_joined_and_reordered() {
        let shown = display("مرحبا بكم");
        // bentuk presentasi Arab (FE70..FEFF) menggantikan huruf dasar
        assert!(shown.chars().any(|c| matches!(c as u32, 0xFE70..=0xFEFF)));
        assert!(!shown.chars().any(|c| matches!(c as u32, 0x0600..=0x06FF)));
    }

    #[test]
    fn mixed_text_keeps_latin() {
        let shown = display("Halo مرحبا kak");
        assert!(shown.starts_with("Halo "));
        assert!(shown.ends_with(" kak"));
    }

    #[test]
    fn hebrew_is_reordered_only() {
        let shown = display("שלום");
        assert_eq!(shown.chars().count(), 4);
        assert_ne!(shown, "שלום"); // urutan dibalik secara visual
    }
}
