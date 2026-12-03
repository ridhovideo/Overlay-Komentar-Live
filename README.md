# Live Chat Overlay (Rust)

Overlay komentar **TikTok LIVE, YouTube Live, dan Twitch** yang ditulis ulang **100% dengan Rust**
— tanpa Electron, tanpa Chromium, tanpa Node.js. Ditambah:

- **TTS otomatis**: komentar yang masuk langsung dibacakan, suara dari **Google**.
- **Semua bahasa**: bahasa tiap komentar dikenali otomatis (puluhan bahasa), lalu dibacakan dengan suara bahasa itu.
- **Mode filter**: kata/frasa terlarang, filter bahasa, deteksi variasi (`a.n.j.i.n.g`, `4nj1ng`), anti-spam.
- Tulisan **ridho_video** di kanan bawah overlay.

> Terinspirasi dari proyek *Multi Live Chat Overlay* karya Rizki Fadhillah. Kode di sini ditulis ulang dari nol.

## Download & install

**[⬇ Download versi terbaru](../../releases/latest)** — buka halaman itu, lalu unduh **`LiveChatOverlay-Setup.exe`** di bagian *Assets*.

1. Jalankan `LiveChatOverlay-Setup.exe` → klik **Next** sampai selesai.
2. Aplikasi terpasang **permanen** (Start Menu, opsional ikon Desktop) dan bisa dihapus lewat *Settings → Apps*.
3. Buka **Live Chat Overlay** dari Start Menu.

| File di Releases | Untuk apa |
|---|---|
| `LiveChatOverlay-Setup.exe` | **Disarankan.** Installer permanen. |
| `LiveChatOverlay-Portable.exe` | Tanpa install, langsung jalan (simpan di folder sendiri). |

**Syarat:** Windows 10/11 **64-bit**. Tidak perlu Rust, Node.js, atau apa pun.

> **Windows SmartScreen** mungkin menampilkan peringatan karena aplikasi belum ditandatangani sertifikat berbayar.
> Klik **More info → Run anyway**.

### Update
Setiap pembaruan kode otomatis menjadi **rilis baru** di halaman [Releases](../../releases) (nomor versi naik sendiri).
Untuk memperbarui, unduh `LiveChatOverlay-Setup.exe` terbaru lalu jalankan — versi lama otomatis tertimpa,
**pengaturanmu tetap aman** (disimpan di `%APPDATA%\LiveChatOverlay\config.json`).

## Cara pakai
1. Jalankan **Live Chat Overlay** (menu *Live Chat Overlay (Demo)* di Start Menu untuk mencoba tanpa LIVE).
2. Pilih platform, isi username/URL, klik **Tambah**.
3. Tombol **TTS aktif/mati** di pojok kanan atas menyalakan/mematikan suara.
4. Tombol **Atur** → tab **Tampilan**, **Suara**, **Filter**, **Jaringan**.

### Atur ukuran & posisi panel
- **Seret bagian atas** (area kosong di sebelah tombol) untuk memindahkan panel.
- **Tarik tepi atau sudut mana pun** (kiri, kanan, atas, bawah, 4 sudut) untuk mengecilkan/membesarkan panel sesukamu — bisa sangat kecil.
- Ukuran terakhir **diingat** otomatis saat aplikasi dibuka lagi.
- Pilihan cepat *Kecil / Sedang / Besar* ada di **Atur → Tampilan**.

| Input | Contoh |
|---|---|
| TikTok | `username` atau `https://www.tiktok.com/@username/live` |
| YouTube | URL LIVE, video ID, channel ID (`UC…`), atau `@handle` |
| Twitch | `namachannel` atau `https://twitch.tv/namachannel` |

**Pintasan** (berlaku global): `Ctrl+Shift+X` klik-tembus hidup/mati · `Ctrl+Shift+O` munculkan overlay ke depan.

## TTS & bahasa
- Suara memakai **Google Translate TTS** (online). Butuh internet; tidak ada pilihan karakter suara.
- Bahasa utama (default **Indonesia**) dipakai untuk komentar pendek/ambigu seperti "wkwk". Untuk suara Melayu: pilih **Melayu (ms)** dan matikan *Deteksi bahasa otomatis*.
- "Batasi deteksi ke" meningkatkan akurasi bila penontonmu hanya memakai beberapa bahasa (mis. `id, en, ms`).
- Komentar dibersihkan dulu: emoji, tautan, perintah `!…`, dan huruf berulang dibuang/diringkas.
- Anti-spam: jeda per pengguna, teks sama berulang dilewati, antrean dibatasi (yang terlama dibuang) agar suara tidak tertinggal.
- Riwayat komentar lama saat baru tersambung **tidak** dibacakan.
- Suara tetap jalan walau jendela di-minimize.

## Mode filter
Tab **Filter**: satu kata/frasa per baris. Komentar yang cocok **tidak dibacakan** (tetap tampil dengan tanda *difilter*, atau disembunyikan bila diminta).
- *Lewati seluruh komentar* atau *Sensor kata saja* (kata terlarang dilewati, sisanya dibaca).
- *Deteksi variasi* menangkap `a.n.j.i.n.g`, `4nj1ng`, `anjiiing`.
- Filter bahasa: *Hanya baca* / *Jangan baca* (kode bahasa, mis. `ru, ar`).
- Ada kolom **Uji filter** untuk mencoba kalimat sebelum dipakai.

## Ringan
Satu thread jaringan (async), UI hanya menggambar saat ada kejadian (CPU idle ≈ 0), gambar dikecilkan
dan jumlahnya dibatasi, audio hanya dibuka saat ada suara, font CJK/Arab/Thai/India baru dimuat bila ada komentar yang memakainya.

## config.json
- **Terpasang lewat installer:** `%APPDATA%\LiveChatOverlay\config.json` (aman saat update).
- **Portabel:** buat file `config.json` kosong (`{}`) di samping `.exe` agar pengaturan disimpan di situ.
- Bisa diedit manual (tutup aplikasi dulu).

## Untuk developer
Build manual: pasang Rust (<https://rustup.rs>) + *Build Tools for Visual Studio*, lalu `cargo build --release`.
Rilis dibuat otomatis oleh `.github/workflows/release.yml` setiap push ke `main`: tes → build → installer
(Inno Setup, `installer/LiveChatOverlay.iss`) → GitHub Release. Versi = `major.minor` dari `Cargo.toml` + nomor run.
Naikkan `major.minor` di `Cargo.toml` untuk perubahan besar.

## Batasan yang perlu diketahui
- **TikTok** memakai API tidak resmi dan *sign server* pihak ketiga (Euler Stream). Tanpa API key biasanya bisa tetapi dibatasi;
  bila muncul error 401/402/403/429, buat API key di eulerstream.com dan isi di **Atur → Jaringan**. Jika TikTok/Euler berubah, koneksi bisa gagal.
- **Google TTS** juga tidak resmi; bila Google membatasi/menolak, suara berhenti dan statusnya tampil di **Atur → Suara**.
- Teks **Arab/Ibrani** disambung & diurutkan khusus untuk tampilan; aksara India/Thai tampil tetapi tanpa penyusunan huruf yang sempurna.
- Fitur versi lama berikut **belum** ada: companion Android/HP dan widget Game Bar.
- Belum diuji langsung terhadap siaran LIVE sungguhan di lingkungan pengembangan (tidak ada akses ke TikTok/YouTube/Twitch di sana);
  parser, filter, TTS pipeline, dan UI sudah diuji lewat unit test dan mode `--demo`.
