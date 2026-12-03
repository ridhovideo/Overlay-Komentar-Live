//! Menempelkan ikon + info versi ke file .exe (Windows) supaya terlihat di
//! Explorer, taskbar, dan Start Menu. Bila gagal, build tetap lanjut (hanya tanpa ikon).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Live Chat Overlay");
        res.set("FileDescription", "Live Chat Overlay");
        res.set("CompanyName", "ridho_video");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Gagal menempel ikon ke .exe: {e}");
        }
    }
}
