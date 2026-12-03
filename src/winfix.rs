//! Perbaikan khusus Windows untuk jendela tanpa bingkai.
//!
//! Masalah: winit memberi jendela tanpa bingkai gaya `WS_CAPTION`. Di Windows 10
//! gambar panel lalu bergeser (±8 px ke kanan, ±31 px ke bawah) dari kotak jendela
//! sebenarnya, sehingga klik/hover meleset dari tombol. Melepas `WS_CAPTION`
//! membuat gambar dan kursor pas lagi.
//!
//! Winit bisa memasang ulang gaya itu saat pengaturan jendela berubah
//! (mis. "Selalu di atas"), jadi `ensure()` dipanggil tiap frame — murah, hanya
//! membaca satu angka dan baru mengubah bila gayanya muncul kembali.

#[cfg(windows)]
mod imp {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const GWL_STYLE: i32 = -16;
    /// WS_BORDER | WS_DLGFRAME
    const WS_CAPTION: i32 = 0x00C0_0000;
    /// SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED
    const SWP_REFRESH_FRAME: u32 = 0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020;

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
        fn SetWindowLongW(hwnd: isize, index: i32, value: i32) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    pub struct Frameless {
        hwnd: Option<isize>,
    }

    impl Frameless {
        pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
            let hwnd = cc.window_handle().ok().and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            });
            let this = Self { hwnd };
            this.ensure();
            this
        }

        /// Lepas `WS_CAPTION` bila (kembali) terpasang.
        pub fn ensure(&self) {
            let Some(hwnd) = self.hwnd else { return };
            // SAFETY: `hwnd` adalah handle jendela milik proses ini; fungsi Win32
            // di bawah hanya membaca/mengubah gaya jendela itu.
            unsafe {
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                if style & WS_CAPTION != 0 {
                    SetWindowLongW(hwnd, GWL_STYLE, style & !WS_CAPTION);
                    SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP_REFRESH_FRAME);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Frameless;

    impl Frameless {
        pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
            Self
        }
        pub fn ensure(&self) {}
    }
}

pub use imp::Frameless;
