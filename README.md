# DatDetDot Desktop v2.2 (Windows · Rust Native)

Software desktop Windows ultra-ringan berbasis **Rust (Tauri v2)** untuk memasangkan nama pada file Excel/CSV/TXT dengan kumpulan foto di folder beserta subfoldernya, merapikan format tanggal lahir Indonesia, lalu **otomatis menyimpan** file **Data Merge** (`_merge.txt`, UTF-16LE BOM, alamat foto asli Windows `D:\...`) siap pakai untuk **Adobe InDesign**.

## Alur Kerja 2 Klik (Langsung Jadi)

1. **Pilih file data** (`.xlsx`, `.xls`, `.xlsm`, `.csv`, `.txt`) — klik atau seret langsung ke aplikasi.
2. **Pilih folder foto** (`JPG`, `PNG`, `TIF`, `PSD`, `WEBP`, `JFIF`, otomatis pindai subfolder & abaikan `hasil_merge`/sampah `__MACOSX`/`._*`).
3. **Selesai!** DatDetDot langsung mencocokkan nama dan otomatis menyimpan `<nama>_merge.txt` di folder **`hasil_merge`** di sebelah file Excel-mu. Klik **`Buka hasil`** untuk langsung membuka file di Windows Explorer.

Setiap perbaikan manual (ganti foto, edit tanggal, ubah format tanggal, tukar hari↔bulan, atau aktifkan foto pengganti) **otomatis menulis ulang** `_merge.txt` tanpa perlu klik simpan berkali-kali.

## Hasil Build (2 Folder Terpisah)

Setelah menjalankan `.\build-windows.ps1`:

- **`dist-windows/portable/DatDetDot.exe`** — Versi **Portable** (1 file `.exe` standalone, langsung klik tanpa install).
- **`dist-windows/installer/DatDetDot-Setup.exe`** — Versi **Installer** (NSIS Setup standar Windows, membuat shortcut Desktop & Start Menu serta mengecek WebView2 otomatis).

> **Catatan SmartScreen:** Karena `.exe` ini belum memakai sertifikat *code-signing* berbayar, saat pertama kali dibuka di PC lain Windows SmartScreen mungkin menampilkan peringatan. Klik **More info → Run anyway** untuk menjalankannya.

## Fitur Utama v2.2

- **Tampilan ringkas & konfirmasi cepat**: setelah Excel dan folder foto dipilih, panel input otomatis meringkas menjadi 1 baris agar tabel lebih lega; tersedia tombol 1-klik **`✓ Benar`** di baris `Cek foto` dan di Lightbox (`Lepas`, navigasi sesuai filter/pencarian, dan pintasan `Ctrl+F`).
- **Auto-save aman & deteksi file terkunci**: menulis `_merge.txt` secara atomik (`.tmp` + *rename*) dengan alamat foto asli Windows (`D:\...`) dalam UTF-16LE BOM; melewati penulisan ulang `foto-kosong.jpg` jika identik agar aman saat file sedang dipratinjau/read-only.
- **Anti bentrok nama panjang & dukungan format lengkap**: *hash* unik untuk nama file/sheet sangat panjang, aman terhadap nama *reserved* Windows (`CON`/`NUL`/`COM1`), dukungan `.jfif` WhatsApp, dan banner peringatan `WEBP` dengan tombol 1-klik **`Buat paket ZIP`**.
- **Perapi tanggal lahir Indonesia & detektor bug Excel US**:
  - Auto-deteksi kolom tanggal lahir (memprioritaskan kolom mandiri `Tanggal Lahir` dibanding `Tempat, Tanggal Lahir`), termasuk `numFmtId=14` dan singkatan `Agst`/`Septb`/`Oktb`/`Nopb`/`Desb`.
  - 7 template format (`21 Agustus 2000`, `21 AGUSTUS 2000`, `21 Agt 2000`, `21-Agt-2000`, `21-08-2000`, `21/08/2000`, atau `(tidak dirapikan)`), tetap mempertahankan nama kota di depan (`Makassar, 21-08-2000` → `Makassar, 21 Agustus 2000`).
  - Mendeteksi pola **hari↔bulan tertukar** akibat Excel locale US (toleran terhadap 1–2 sel teks ambigu) + tombol centang **Tukar hari↔bulan** → `DITUKAR`, **Edit tanggal** & **Reset** per baris.
- **Pencocokan nama Indonesia lebih pintar**: otomatis mengenali gelar akademik (`Dr`, `Prof`, `S.Pd`, `S.Kom`, `M.Pd`, dll.), variasi ejaan (`Muhd`/`Mohd`/`Mohammad` ↔ `Muhammad`, `Achmad` ↔ `Ahmad`), nomor urut depan (`02 Citra.jpg`), typo ringan, serta menyaring baris catatan kosong (`Diabaikan`) agar tidak ikut masuk ke `_merge.txt` atau hitungan perlu dicek.
- **Cek cepat & UI gelap nyaman**: chip filter ringkas (`Semua`, `Cocok`, `Cek foto`, `Tanpa foto`, `Tgl cek`), centang **`Perlu dicek saja`**, **`↻ Proses ulang`** (mempertahankan editan manual & pilihan kolom tanggal kosong), modal **`Semua data`**, Lightbox zoom/pan/pinch, overlay seret-lepas seluruh jendela, dan maskot EyeTracker.
- **Opsi lanjutan (rapi di drawer)**: foto pengganti (`foto-kosong.jpg` 4000×6000 px tertanam atau gambar sendiri), ganti nama kolom `@Foto`, **Simpan paket lengkap ZIP lintas PC** (folder datar + sanitasi nama + konversi WEBP/BMP/GIF/JFIF → JPG secara *streaming*), simpan salinan di lokasi lain, dan salin daftar bermasalah (termasuk tanggal `CURIGA`/`RAGU`/`GAGAL`) ke clipboard.
- **Ringan, tahan banting & 100% Offline**: backend Rust native dengan batas 3 dekode gambar paralel, LRU cache, serta *panic guard* (`catch_unwind` + log di `%LOCALAPPDATA%\DatDetDot\crash.log`) agar tidak mudah *force close*.

## Cara Build Ulang (Windows)

Pastikan Rust (`cargo`), Visual Studio Build Tools (MSVC), dan Node.js sudah terpasang, lalu jalankan:

```powershell
npm install
powershell -ExecutionPolicy Bypass -File .\build-windows.ps1
```

© DuxyDux 2026
