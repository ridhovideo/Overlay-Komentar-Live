# Live Chat Overlay (Rust)

Overlay komentar **TikTok LIVE, YouTube Live, dan Twitch** yang ditulis ulang **100% dengan Rust**
— tanpa Electron, tanpa Chromium, tanpa Node.js. Ditambah:

- **TTS otomatis**: komentar yang masuk langsung dibacakan, suara dari **Google**.
- **Semua bahasa**: bahasa tiap komentar dikenali otomatis (puluhan bahasa), lalu dibacakan dengan suara bahasa itu.
- **Mode filter**: kata/frasa terlarang, filter bahasa, deteksi variasi (`a.n.j.i.n.g`, `4nj1ng`), anti-spam.
- Tulisan **ridho_video** di kanan bawah overlay.

> Terinspirasi dari proyek *Multi Live Chat Overlay* karya Rizki Fadhillah. Kode di sini ditulis ulang dari nol.

## Cara mendapatkan .exe (pilih salah satu)

**A. Otomatis lewat GitHub (disarankan — tidak perlu install apa pun)**
1. Upload seluruh isi folder ini ke repo GitHub.
2. Buka tab **Actions → Build Windows → Run workflow**.
3. Tunggu selesai, lalu unduh artifact **LiveChatOverlay-windows** (berisi `LiveChatOverlay.exe`).

**B. Build sendiri di Windows**
1. Pasang Rust dari <https://rustup.rs> dan **Build Tools for Visual Studio** (workload *Desktop development with C++*).
2. Klik dua kali `build.bat` → hasilnya `LiveChatOverlay.exe`.

## Cara pakai
1. Jalankan `LiveChatOverlay.exe` (atau `Jalankan-Demo.bat` untuk mencoba tanpa LIVE).
2. Pilih platform, isi username/URL, klik **Tambah**.
3. Tombol **TTS aktif/mati** di pojok kanan atas menyalakan/mematikan suara.
4. Tombol **Atur** → tab **Tampilan**, **Suara**, **Filter**, **Jaringan**.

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
Dibuat otomatis di samping `.exe`. Bisa juga diedit manual (tutup aplikasi dulu).

## Batasan yang perlu diketahui
- **TikTok** memakai API tidak resmi dan *sign server* pihak ketiga (Euler Stream). Tanpa API key biasanya bisa tetapi dibatasi;
  bila muncul error 401/402/403/429, buat API key di eulerstream.com dan isi di **Atur → Jaringan**. Jika TikTok/Euler berubah, koneksi bisa gagal.
- **Google TTS** juga tidak resmi; bila Google membatasi/menolak, suara berhenti dan statusnya tampil di **Atur → Suara**.
- Teks **Arab/Ibrani** disambung & diurutkan khusus untuk tampilan; aksara India/Thai tampil tetapi tanpa penyusunan huruf yang sempurna.
- Fitur versi lama berikut **belum** ada: companion Android/HP dan widget Game Bar.
- Belum diuji langsung terhadap siaran LIVE sungguhan di lingkungan pengembangan (tidak ada akses ke TikTok/YouTube/Twitch di sana);
  parser, filter, TTS pipeline, dan UI sudah diuji lewat unit test dan mode `--demo`.
