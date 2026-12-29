<h1 align="center">
<a href="https://github.com/vndarkblue/beatmap-backup">
<img src="src/renderer/src/assets/logo.png" alt="Logo" width="256" height="256">
</a>

Beatmap Backup

</h1>

<div align="center">

[![Release](https://img.shields.io/github/v/release/vndarkblue/beatmap-backup?label=Release)](https://github.com/vndarkblue/beatmap-backup/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/vndarkblue/beatmap-backup/total?label=Downloads)](https://github.com/vndarkblue/beatmap-backup/releases)
[![CI](https://github.com/vndarkblue/beatmap-backup/actions/workflows/ci.yml/badge.svg)](https://github.com/vndarkblue/beatmap-backup/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey?label=Platform)](#quick-start)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[![electron](https://img.shields.io/badge/Electron-2B2E3A?logo=electron&logoColor=fff)](https://github.com/electron/electron)
[![typescript](https://img.shields.io/badge/TypeScript-3178C6?logo=typescript&logoColor=fff)](https://github.com/microsoft/TypeScript)
[![vue](https://img.shields.io/badge/Vue.js-4FC08D?logo=vuedotjs&logoColor=fff)](https://github.com/vuejs/)
[![Vuetify](https://img.shields.io/badge/Vuetify-1867C0?logo=vuetify&logoColor=fff)](https://github.com/vuetifyjs/vuetify)

<p align="center">
  <a href="README.md">English</a> •
  <a href="README.vi.md">Tiếng Việt</a> •
  <a href="README.ja.md">日本語</a> •
  <b>Bahasa Indonesia</b>
</p>

<p align="center">
  <a href="#quick-start"><b>Instalasi</b></a> •
  <a href="#screenshots">Tangkapan Layar</a> •
  <a href="#development-setup">Pengembangan</a> •
  <a href="#contributing">Kontribusi</a>
</p>

</div>

> [!IMPORTANT]
> Proyek ini sedang ditulis ulang menggunakan **Rust** untuk meningkatkan performa dan menyiapkan dasar bagi fitur mendatang.
>
> Hingga versi baru siap, versi Electron ini berada dalam **mode pemeliharaan** dan **tidak akan mendapat fitur baru**, hanya perbaikan bug. Pengguna pada `v1.3.2+` dapat memperbarui ke versi baru setelah dirilis.

## ℹ️ Tentang <a id="about"></a>

Aplikasi desktop untuk pemain osu! guna mencadangkan dan membagikan koleksi beatmap. Alih-alih menyalin ratusan gigabyte file beatmap, Beatmap Backup menyimpan daftar ID beatmapset (biasanya hanya beberapa ratus kilobyte) lalu mengunduh ulang beatmap dari mirror publik saat Anda memulihkannya.

Penggunaan umum:

- Menginstal ulang Windows, pindah ke komputer baru, atau memulihkan koleksi setelah kerusakan penyimpanan
- Mengirim seluruh koleksi beatmap ke teman dalam satu file berukuran kecil

## 🚀 Mulai Cepat (Untuk Pengguna) <a id="quick-start"></a>

1. **Unduh:** Buka halaman [Releases](https://github.com/vndarkblue/beatmap-backup/releases/latest) dan ambil versi terbaru (Installer `.exe` atau Portable `.zip` untuk Windows, `.AppImage` atau `.deb` untuk Linux).
2. **Jalankan:** Buka aplikasi yang sudah terpasang (atau ekstrak lalu jalankan file eksekusi versi portable).
3. **Verifikasi Direktori osu!:** Di menu **Pengaturan**, pastikan folder osu! Anda sudah terdeteksi dengan benar.
4. **Sinkronkan Pustaka:** Pastikan osu! dalam keadaan tertutup, lalu jalankan sinkronisasi database untuk mengindeks beatmap Anda.

## Persyaratan <a id="requirements"></a>

- Windows 10/11 atau Linux
- osu!stable dan/atau osu!lazer terpasang
- **osu! harus ditutup saat aplikasi membaca pustaka beatmap Anda.** osu!stable mengunci `osu!.db` selama berjalan, sedangkan osu!lazer terus menulis ke `client.realm` saat dimainkan, sehingga hasil pembacaan bisa tidak konsisten. Aplikasi mendeteksi klien yang sedang berjalan dan melewati sinkronisasi untuk mencegah pembacaan data yang rusak. Proses pengunduhan tidak terpengaruh sehingga Anda tetap dapat mengunduh saat osu! terbuka.

---

## ✨ Fitur <a id="features"></a>

- **Filter & Pencarian:** Jelajahi dan saring pustaka beatmap dengan berbagai kriteria
  - **Filter lengkap:** Saring berdasarkan mode permainan, status peringkat, bintang, BPM, durasi lagu, dan statistik (CS/AR/OD/HP)
  - **Ekspor hasil filter:** Ekspor hasil pencarian langsung ke file `.bbak` untuk dibagikan secara selektif
- **Pencadangan:** Ekspor pustaka beatmap menjadi file `.bbak` yang ringkas
  - **Mendukung kedua klien:** Membaca osu!stable (`osu!.db`) dan osu!lazer (`client.realm`)
  - **Filter koleksi:** Pilih koleksi tertentu saja untuk dicadangkan
  - **Beatmap offline:** Ekspor beatmap lokal tanpa ID online menjadi file `.osz`
- **Pemulihan & Pengunduhan:** Unduh ulang beatmap langsung dari mirror publik
  - **Peralihan mirror otomatis:** Rotasi dan pengalihan antar mirror untuk menghindari batas permintaan
  - **Pengelolaan antrean:** Jeda, lanjutkan antar sesi, dan ulangi unduhan yang gagal
  - **Deteksi duplikat:** Lewati beatmap yang sudah ada di pustaka stable atau lazer Anda

## ❓ Cara Kerja <a id="how-it-works"></a>

File cadangan adalah file teks biasa (`.bbak`) berisi satu ID beatmapset per baris dengan beberapa baris komentar di bagian atas. Anda dapat membukanya di editor teks apa pun.

```
# Beatmap Backup File
# Format: One beatmapset ID per line
# Created: 2026-08-28T09:00:00.000Z
# Total beatmaps: 4213
# Source: Stable + Lazer

12345
67890
```

Saat pemulihan, aplikasi membaca daftar tersebut dan mengunduh setiap beatmapset sebagai file `.osz` ke folder pilihan Anda. **Beatmap Backup tidak mengimpor file ke osu! secara otomatis.** Seret file `.osz` ke dalam game atau klik ganda untuk mengimpornya.

## 🖼️ Tangkapan Layar <a id="screenshots"></a>

### Filter Beatmap

![Antarmuka Kriteria Filter](doc/screenshots/filter_criteria.png)

![Antarmuka Hasil Filter](doc/screenshots/filter_results.png)

### Pencadangan

![Antarmuka Pencadangan](doc/screenshots/backup.png)

### Unduh

![Antarmuka Unduh](doc/screenshots/download.png)

### Lanjutkan Unduhan

![Antarmuka Lanjutkan Unduhan](doc/screenshots/download_resume.png)

### Pengaturan

![Antarmuka Pengaturan](doc/screenshots/settings.png)

## 🛠️ Pengaturan Pengembangan (Kontributor) <a id="development-setup"></a>

### Prasyarat

- [Node.js](https://nodejs.org/) (v20 atau lebih baru)
- [npm](https://www.npmjs.com/) (v10 atau lebih baru)
- [osu!](https://osu.ppy.sh/) terpasang (stable dan/atau lazer)

Modul native (`better-sqlite3`, `realm`) dibangun ulang untuk Electron saat instalasi sehingga dibutuhkan toolchain C++: Visual Studio Build Tools di Windows, atau `build-essential` dan `python3` di Linux.

### Membangun dari Kode Sumber (Clone & Jalankan Lokal)

1. Clone repositori:

```bash
git clone https://github.com/vndarkblue/beatmap-backup.git
cd beatmap-backup
npm install
npm run dev
```

### Skrip yang Tersedia

```bash
npm run dev            # Jalankan server pengembangan
npm run build          # Periksa tipe, lalu bangun untuk produksi
npm run build:win      # Bangun untuk Windows
npm run build:linux    # Bangun untuk Linux
npm run check          # Jalankan seluruh rangkaian CI lokal (lint, typecheck, uji dengan cakupan)
npm test               # Jalankan rangkaian pengujian vitest
npm run test:coverage  # Jalankan pengujian vitest dengan laporan cakupan
npm run lint           # Jalankan ESLint
npm run format         # Format kode sumber dengan Prettier
npm run typecheck      # Periksa tipe main, preload, dan renderer
```

### Struktur Proyek

```
beatmap-backup/
├── src/
│   ├── main/                # Proses utama Electron, siklus hidup jendela, pengaman jalur
│   │   └── ipc/             # Penangan IPC per domain (download, database, dll.)
│   ├── preload/             # Context bridge dan API yang diekspos ke renderer
│   ├── renderer/            # Aplikasi Vue 3
│   │   └── src/
│   │       ├── assets/      # CSS global, font Unicode, dan aset statis
│   │       ├── components/  # Komponen Vue (Filter, Backup, Download, Settings, layout)
│   │       │   └── filter/  # Kartu kriteria dan tabel hasil filter beatmap
│   │       ├── composables/ # Composable Vue (antrean unduhan, alur pencadangan)
│   │       ├── i18n/        # Terjemahan multibahasa (en, vi, ja, id)
│   │       └── router.ts    # Konfigurasi Vue Router
│   ├── services/            # Logika aplikasi (proses utama)
│   │   ├── collection/      # Pembacaan koleksi dari collection.db dan lazer
│   │   ├── database/        # Skema SQLite, pengimpor, pengelola sinkronisasi, mesin filter
│   │   └── download/        # Internal antrean unduhan, validator & penjadwal
│   ├── config/              # Konstanta aplikasi, definisi mirror
│   └── utils/               # Utilitas bantu bersama
└── tests/                   # Rangkaian pengujian unit dan integrasi Vitest
```

## 🤝 Kontribusi <a id="contributing"></a>

Kontribusi sangat terbuka!

Untuk panduan lengkap, lihat [`CONTRIBUTING.md`](CONTRIBUTING.md).

## 🙏 Kredit

Aplikasi ini menggunakan API mirror beatmap publik. Terima kasih kepada para pengembang dan pengelola proyek berikut:

- [osu.direct](https://osu.direct/)
- [NeriNyan](https://nerinyan.moe/)
- [Mino (sebelumnya chimu.moe)](https://catboy.best/)
- [Nekoha](https://mirror.nekoha.moe/)
- [BeatConnect](https://beatconnect.io/)

Untuk mengurangi beban pada mirror beatmap, perilaku pengunduhan dibuat konservatif secara default:

- Kondisi mirror diperiksa sebelum digunakan
- Permintaan didistribusikan ke beberapa mirror alih-alih membebani satu endpoint terus-menerus
- Logika coba ulang dan pengalihan berpindah ke mirror lain saat mirror lambat atau sedang tidak aktif
- Alur unduhan menghindari panggilan API berulang yang tidak perlu untuk tugas yang sama

Jika Anda mengelola salah satu mirror di atas dan menemukan pola lalu lintas yang bermasalah, silakan buka issue agar kami dapat segera menyesuaikannya.

## ❗ Penafian

Ini adalah alat tidak resmi dan tidak berafiliasi dengan atau didukung oleh osu! maupun ppy Pty Ltd.

## 📄 Lisensi

Proyek ini dilisensikan di bawah MIT License. Lihat [LICENSE](LICENSE) untuk detailnya.
