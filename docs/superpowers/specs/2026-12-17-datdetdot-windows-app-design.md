# Desain Software Windows — DatDetDot Desktop (Tauri v2 + Rust Native)

**Tanggal:** 2026-12-17  
**Status:** Draft (menunggu persetujuan pengguna)  
**Target Platform:** Windows 10 / Windows 11 (x64)

---

## 1. Tujuan & Latar Belakang (*Intent & Why*)

Pada versi web DatDetDot sebelumnya, browser melarang website membaca alamat direktori asli di disk pengguna (`D:\Foto\Kelas 9\...`). Akibatnya, file Data Merge hanya dapat menulis path relatif (`FolderFoto\Nama.jpg`). Di lapangan, banyak pengguna pada berbagai perangkat terkena error Adobe InDesign:

> *"The data source references one or more missing images."*

karena file hasil `.txt` tertinggal di folder `Downloads`, ditaruh di dalam folder foto (bukan sejajar), berbeda pemisah path (`\` vs `/`), atau berisi foto `.webp`/nama file bermasalah. Selain itu, memproses ratusan hingga ribuan foto beresolusi tinggi (10–24 MP) serta membungkus ZIP besar di memori JavaScript browser membuat aplikasi berat dan rawan *Force Close* (FC / OOM).

**Solusi:** Mengubah proyek ini secara penuh menjadi **software desktop Windows berbasis Rust (Tauri v2)** yang:
1. Membaca **path absolut asli Windows** (`D:\Foto\Kelas 9\Ahmad Fauzi.jpg`) secara otomatis dari folder/file yang dipilih atau di-*drag-and-drop*.
2. Memindahkan seluruh beban berat (baca Excel/CSV, scan folder foto, pencocokan nama, pembuatan thumbnail/pratinjau, penulisan Data Merge & streaming ZIP) ke **Rust native di background thread** agar ringan, cepat, dan anti-FC meski menangani ribuan foto besar.
3. Mempertahankan **UI/UX 100% konsisten** dengan tampilan website DatDetDot yang sudah ada.
4. Menghasilkan **2 distribusi terpisah dalam folder berbeda**: **Portable** (1 file `.exe` langsung jalan) dan **Installer** (NSIS Setup `.exe`).

---

## 2. Tujuan, Bukan Tujuan, & Anti-Tujuan

### Tujuan (*Goals*)
- **Bebas *Missing Images* di InDesign (Default Path Absolut Otomatis):**
  - Mode default kolom `@Foto` menjadi **Lengkap (Path Absolut)** yang langsung terisi otomatis dari alamat asli file foto di disk (`D:\...\Ahmad.jpg`). Pengguna dapat menyimpan file `.txt`/`.csv` di folder mana pun (`Desktop`, `Downloads`, folder proyek) dan InDesign di komputer tersebut tetap menemukan semua fotonya.
  - Mode **Relatif** dan **Nama file** tetap tersedia bagi pengguna yang membutuhkannya.
  - Mode **Paket Lengkap ZIP** tetap tersedia untuk berbagi lintas komputer, diperbaiki menjadi **struktur 1 folder datar** (`<nama-paket>/data-merge.txt` + foto langsung di folder yang sama, tanpa subfolder `Foto\`, tanpa pemisah path, nama file disanitasi ASCII unik, dan `.webp`/`.bmp`/`.gif` otomatis dikonversi ke `.jpg`).
  - Jika pengguna mengaktifkan **Foto pengganti** pada export *file saja* (matriks resolusi path — *keputusan desain*):
    - **Mode `abs` (tanpa override prefix — default):**
      - *Template bawaan* (`foto-kosong.jpg`, tertanam di binary Rust): otomatis diekstrak ke sebelah file `.txt`/`.csv` yang disimpan, lalu path absolutnya (`<folder-simpan>\foto-kosong.jpg`) ditulis ke `@Foto`. Sebelum lokasi simpan dipilih, pratinjau menampilkan `<folder simpan>\foto-kosong.jpg`.
      - *Gambar sendiri*: path absolut asli gambar tersebut di disk (`D:\...\placeholder.jpg`) langsung ditulis ke `@Foto` tanpa perlu menyalin.
    - **Mode `abs` (dengan `prefixInput` override, mis. menyiapkan file untuk PC lain):**
      - Menulis `<prefixInput><sep><nama-file-placeholder>` ke `@Foto` tanpa auto-ekstrak ke folder simpan; tombol manual *"Simpan template"* / *"Simpan salinan"* tetap tersedia untuk dibawa ke PC tujuan.
    - **Mode `rel` dan `name`:**
      - Menulis `<nama-file-placeholder>` ke `@Foto` **dan** otomatis mengekstrak `foto-kosong.jpg` (atau menyalin gambar placeholder custom bila belum ada di folder simpan) tepat di sebelah file `.txt`/`.csv` yang disimpan, sehingga InDesign tetap langsung menemukannya.
- **Ringan & Anti-FC untuk Ribuan File Besar (Rust Native):**
  - Frontend WebView tidak pernah menyimpan byte mentah file foto maupun workbook Excel; JS hanya memegang metadata ringan (ID, nama, path, skor).
  - Pembuatan thumbnail (`168px` JPEG) dan pratinjau lightbox (`1200px` JPEG) dilakukan *on-demand* di Rust melalui custom URI protocol dengan batas konkurensi ketat (maks 2–4 dekode paralel) dan cache LRU terbatas di RAM, sehingga memori WebView tetap stabil meski folder berisi ribuan foto 24 MP.
  - Pembuatan ZIP dilakukan secara **streaming langsung ke file disk** satu per satu (`CompressionMethod::Stored`), sehingga RAM konstan rendah (< 50 MB) walau total ukuran foto beberapa GB.
- **UI/UX Identik Website + Perbaikan Bug Kritis:**
  - Mempertahankan desain tema *near-black* (`#050505`, charcoal `#111111`), masthead DatDetDot + `EyeTracker`, strip statistik, tabel paginasi 50 baris, lightbox zoom/pan/pinch, picker manual, *scroll anchoring*, *pixel-grid loader*, dan tutorial interaktif.
  - Memperbaiki seluruh bug kritis yang ditemukan saat audit: deteksi header Excel (cek baris 0 sebelum skip), penyimpanan setting `localStorage` keluar dari `resetAll()`, jaminan prefix `@` pada kolom foto, sanitasi baris baru pada CSV, filter tab **Mirip**, tombol **Reset** di `#minorBar`, pratinjau contoh path `@Foto`, peringatan `.webp` pada export *file saja*, konfirmasi sebelum tutorial menimpa kerja asli, dan pembersihan *dead code* (radio lama + Abacus JSONP eksternal).
- **100% Offline & Privat:**
  - Tidak ada permintaan jaringan ke server luar (Abacus JSONP dihapus, SheetJS CDN tidak dipakai lagi, seluruh aset lokal tertanam di binary).
- **Dua Output Build Terpisah:**
  - `dist-windows/portable/DatDetDot.exe` — 1 file `.exe` standalone tanpa installer dan tanpa perlu folder aset pendamping.
  - `dist-windows/installer/DatDetDot-Setup.exe` — Installer NSIS standar Windows (shortcut Desktop & Start Menu, uninstaller, pengecekan WebView2).

### Bukan Tujuan (*Non-Goals*)
- Mempertahankan versi web browser (keputusan pengguna: fokus penuh pada software Windows).
- Build untuk macOS atau Linux.
- Fitur cloud, akun pengguna, telemetri, atau auto-updater jarak jauh.
- Mendesain ulang tampilan UI/UX di luar penyesuaian kecil agar pas sebagai software desktop Windows.
- *Code signing* sertifikat Authenticode berbayar (peringatan SmartScreen pada `.exe` baru tanpa sertifikat merupakan perilaku normal Windows dan didokumentasikan).

### Anti-Tujuan (*Anti-Goals*)
- Aplikasi *Force Close* (FC) atau lonjakan RAM > 500 MB saat memindai 2.000+ foto kamera resolusi penuh atau saat mengekspor ZIP multi-GB.
- File Data Merge yang baru saja disimpan dari aplikasi tetap memicu error *"missing images"* di InDesign pada komputer yang sama.
- File `.exe` di folder `portable/` gagal jalan jika dipindahkan sendirian ke komputer Windows lain (karena bergantung pada file eksternal di luar `.exe`).
- Tampilan desktop terasa berbeda/rusak dibanding website (mis. EyeTracker hilang, zoom lightbox rusak, atau layout bergeser).

---

## 3. Batasan (*Constraints*)

- **Lingkungan target:** Windows 10 (build modern dengan WebView2) & Windows 11 x64 (`x86_64-pc-windows-msvc`).
- **Lingkungan build saat ini:** `rustc` / `cargo`, Visual Studio Build Tools 2022, Microsoft WebView2 Runtime, dan Node.js sudah terpasang di mesin build.
- **Offline-first:** Semua aset frontend (`ui/`), `foto-kosong.jpg` (4000×6000), `foto-kosong-thumb.jpg`, dan font UI (atau fallback font lokal) harus dapat berjalan tanpa koneksi internet.
- **Ikon Aplikasi Windows:** Menggunakan maskot mata DatDetDot (dari SVG favicon yang sudah ada di `index.html`) yang dikonversi ke format `.ico` / PNG resolusi standar Windows untuk ikon `.exe` dan installer.

---

## 4. Pendekatan yang Dipertimbangkan (*Approaches*)

| Pendekatan | Ringkasan | Trade-off | Keputusan |
|---|---|---|---|
| **1. Tauri v2 + Mesin Rust Native Penuh** | Frontend memakai persis HTML/CSS/JS existing di WebView2; seluruh pekerjaan berat (Excel, scan folder, path absolut, matching, thumbnail/preview, export UTF-16LE & ZIP streaming) dikerjakan native di Rust (`src-tauri/`). | Butuh backend Rust lengkap + custom protocol gambar; membutuhkan WebView2 Runtime (sudah bawaan Win 11 & Win 10 modern, dicek otomatis oleh installer). | **Dipilih** — 100% UI sama dengan website, sangat ringan (~10–15 MB), dan paling tahan FC untuk ribuan file besar. |
| **2. Tauri v2 Wrapper Tipis** | Rust hanya dipakai untuk dialog path absolut & simpan file; Excel (SheetJS), dekode gambar, matching, dan ZIP tetap di JS WebView. | Lebih cepat ditulis, tapi masih mewarisi batas memori & risiko FC JS browser pada ribuan foto / ZIP besar. | Ditolak — tidak menjawab kekhawatiran FC saat stress banyak file. |
| **3. GUI Rust Murni (`egui` / `iced` / `Slint`)** | Seluruh UI ditulis ulang dengan widget native Rust tanpa WebView. | Harus menulis ulang 100% layout, animasi EyeTracker, lightbox, dan tutorial dari nol; tampilan tidak akan sama persis dengan website. | Ditolak — bertentangan dengan syarat UI/UX harus sama dengan website. |

---

## 5. Arsitektur & Kontrak Teknis

### 5.1 Struktur Direktori Proyek

```text
web-sinkron-excel-foto-indesign/
├── ui/                             # frontendDist Tauri (tertanam otomatis ke dalam .exe)
│   ├── index.html
│   ├── css/style.css               # CSS bersih (tanpa dead code radio & override berlapis)
│   ├── js/
│   │   ├── app.js                  # UI controller memanggil invoke() Tauri
│   │   └── eye-tracker.js          # Maskot EyeTracker (tidak berubah)
│   └── assets/
│       └── foto-kosong-thumb.jpg   # Thumbnail ringan 200x300 untuk UI
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json             # Konfigurasi window, bundle NSIS, frontendDist: "../ui"
│   ├── build.rs
│   ├── icons/                      # icon.ico & PNG hasil render logo DatDetDot
│   ├── assets/
│   │   └── foto-kosong.jpg         # Template penuh 4000x6000 di-embed via include_bytes!
│   └── src/
│       ├── main.rs
│       ├── lib.rs                  # Setup Tauri, state terkelola, custom protocol, command registry
│       ├── state.rs                # AppState (Arc<RwLock<...>>): workbook path, rows, photos, matches, LRU thumb cache
│       ├── excel.rs                # Parsing .xlsx/.xlsm (umya-spreadsheet, pertahankan format tampil) + .xls (calamine) + .csv (auto-detect ,/;)
│       ├── photos.rs               # Scan folder rekursif (walkdir), dedupe, metadata ringan
│       ├── matcher.rs              # Normalisasi NFD, exact match, global best-first fuzzy match, suggestions
│       ├── imaging.rs              # Decode + EXIF orientasi + resize thumbnail (168px) & preview (1200px) + konversi JPG
│       └── exporter.rs             # Tulis UTF-16LE BOM ke disk & streaming ZIP datar langsung ke disk
├── dist-windows/                   # Hasil build akhir siap distribusi (dibuat oleh build script)
│   ├── portable/
│   │   └── DatDetDot.exe           # Standalone portable 1 file
│   └── installer/
│       └── DatDetDot-Setup.exe     # Installer NSIS Windows
├── build-windows.ps1               # Skrip 1 perintah: build Tauri + salin ke portable/ & installer/
└── docs/superpowers/specs/
    └── 2026-12-17-datdetdot-windows-app-design.md
```

> **Catatan migrasi file lama:** File khusus web yang tidak lagi dipakai (`js/xlsx.full.min.js`, `js/match-wasm.js`, `wasm/match.wasm`, `rust/match_core.rs`) digantikan sepenuhnya oleh backend Rust di `src-tauri/`.

### 5.2 Kontrak Perintah Rust (`#[tauri::command]`) & State

Seluruh data besar tinggal di `AppState` Rust (dibungkus `Mutex`/`RwLock` atau `Arc`), sehingga IPC antara JS ↔ Rust hanya mengirim JSON ringan:

1. **Excel / CSV (Mempertahankan Format Tampil — *keputusan desain*)**
   - Karena seluruh kolom Excel (termasuk `Tanggal Lahir`, `No.`/`NIS` berawalan nol seperti `0001`, persentase, dsb.) langsung dicetak ke InDesign Data Merge, pembacaan harus mempertahankan **teks terformat sesuai tampilan Excel** (setara `raw: false` pada SheetJS di versi web):
     - **`.xlsx` / `.xlsm`**: dibaca memakai **`umya-spreadsheet`** (`get_formatted_value`) agar format tanggal (`17/08/2008`, `17 Agustus 2008`, dll.), angka berawalan nol, dan pemisah ribuan tetap utuh — dengan *fallback* otomatis ke `calamine` bila ada file XML non-standar.
     - **`.xls` (format lama BIFF8)**: dibaca memakai **`calamine`** dengan pemformatan rapi (angka bulat tanpa `.0`, tanggal serial diformat `DD/MM/YYYY`).
     - **`.csv`**: dibaca memakai crate **`csv`** dengan *auto-detect* pemisah koma (`,`) maupun titik koma (`;`, umum dari Excel regional Indonesia) serta dukungan UTF-8 BOM & Windows-1252.
   - `pick_excel_dialog()` → membuka native File Dialog (`.xlsx, .xls, .xlsm, .csv`), lalu langsung memproses file.
   - `load_excel_path(path: String)` → (dipakai oleh dialog maupun *drag-and-drop* native) membaca daftar sheet, memuat sheet pertama, menjalankan deteksi header (cek baris 0 dulu sebelum melewati judul laporan), mengembalikan `{ fileName, filePath, excelBase, sheets, activeSheet, headers, nameCol, totalRows }`.
   - `select_sheet(sheetName: String)` → memuat sheet lain dari file Excel aktif, mengembalikan metadata + memicu ulang pencocokan jika foto sudah ada.
   - `select_name_column(colIndex: usize)` → mengganti kolom nama, memperbarui normalisasi & pencocokan.
2. **Folder & File Foto**
   - `pick_photo_folder_dialog()` → membuka native Folder Dialog (`tauri-plugin-dialog`).
   - `pick_photo_files_dialog()` → membuka native Multi-File Dialog (pengganti *Pilih file foto satu per satu*).
   - `load_photos_from_paths(paths: Vec<String>)` → (dipakai oleh dialog maupun *drag-and-drop* native) memindai file & folder secara rekursif di background thread (`walkdir`), menyaring ekstensi gambar (`jpg, jpeg, png, tif, tiff, gif, webp, bmp`), mendeteksi jumlah file `.webp`/non-standar, deduplikasi, menyimpan `Vec<PhotoEntry>` di `AppState`, mereset cache thumbnail lama, dan mengembalikan ringkasan `{ count, rootName, rootPath, dupCount, skipped, webpCount }`.
3. **Pencocokan & Paginasi Server-Side (Rust-Side)**
   - `run_match()` → menjalankan exact match lalu global best-first fuzzy match di background thread; memancarkan event `match-progress` untuk data besar; mengembalikan ringkasan statistik `{ total, photos, matched, similar, miss, extra, durationMs }`.
   - `query_rows(page: usize, pageSize: usize, mode: "all" | "similar" | "miss", query: String)` → mengembalikan hanya 50 baris untuk halaman aktif (termasuk `photo` metadata & `suggestions` opsional jika belum cocok), sehingga DOM dan JS tidak pernah perlu menyimpan puluhan ribu baris mentah sekaligus!
   - `get_suggestions(rowIndices: Vec<usize>)` → menghitung top-3 saran foto mirip (skor ≥ 0.45) di background thread Rust.
   - `get_extra_photos(limit: usize)` → mengembalikan daftar foto yang belum terpakai.
   - `query_picker_photos(rowIndex: usize, query: String, limit: usize)` → menyaring foto untuk modal Picker manual di Rust.
   - `assign_photo(rowIndex: usize, photoId: Option<u32>)` → memasang/melepas foto manual di `AppState` dan mengembalikan statistik terbaru.
   - `get_lightbox_list()` → mengembalikan daftar indeks baris yang sudah memiliki foto untuk navigasi Lightbox.
4. **Protokol Gambar Ringan (`datdetdot://`)**
   - `datdetdot://thumb/{photoId}` → Rust mendekode & mengecilkan gambar ke maks sisi `168px` (JPEG kualitas 65, orientasi EXIF otomatis diperbaiki) dengan semaphore maks 3 dekode serentak + cache LRU maks ~250 thumbnail (~3 MB RAM).
   - `datdetdot://preview/{photoId}` → Rust mendekode & mengecilkan gambar ke maks sisi `1200px` (JPEG kualitas 80) dengan cache LRU maks 3 gambar terakhir (~1 MB RAM).
   - `datdetdot://custom-ph/thumb` → thumbnail untuk gambar pengganti custom yang dipilih pengguna.
   - Jika format/varian gambar tidak dapat didekode (mis. TIFF CMYK eksotis), protokol mengembalikan status `404` sehingga `<img>` di UI otomatis jatuh ke placeholder inisial SVG tanpa error.
5. **Foto Pengganti (*Placeholder*)**
   - `set_placeholder_config(enabled: bool, source: "builtin" | "upload")`
   - `pick_placeholder_image()` → membuka native Image File Dialog, membaca dimensi gambar di Rust, menyimpan `fullPath` aslinya, mengembalikan `{ name, fullPath, width, height, sizeBytes }`.
   - `clear_placeholder_image()`
   - `save_builtin_template_dialog()` → menyimpan salinan `foto-kosong.jpg` (4000×6000 embedded) via native Save Dialog.
6. **Pratinjau & Export Data Merge**
   - `preview_output(opts: ExportOptions)` → mengembalikan 3–5 contoh path `@Foto` nyata sesuai pengaturan aktif (`abs` / `rel` / `name`, separator, kolom foto, placeholder) + peringatan jika ada file `.webp` atau baris kosong.
   - `export_data_merge_dialog(opts: ExportOptions)` → membuka native Save Dialog (`.txt` / `.csv`), menulis file UTF-16LE BOM langsung ke disk. Mengikuti matriks placeholder pada §2 (auto-ekstrak `foto-kosong.jpg` di sebelah file hasil untuk `abs` default & `rel`/`name`, salin custom placeholder untuk `rel`/`name`, pakai path absolut asli untuk `abs` default custom, dan pakai `<prefix><sep><nama>` tanpa auto-salin saat `prefixInput` diisi).
   - `export_zip_dialog(opts: ExportOptions)` → membuka native Save Dialog (`.zip`), lalu di background thread secara streaming menulis:
     - `<folder-paket>/<nama-file>.txt` (atau `.csv`), dengan isi kolom `@Foto` **hanya nama file datar** (`001_Ahmad-Fauzi.jpg`, dst., tanpa `\` maupun `/`).
     - `<folder-paket>/001_Ahmad-Fauzi.jpg`, dst. (foto disanitasi nama ASCII aman + nomor urut unik; foto `.webp`/`.bmp`/`.gif` otomatis dikonversi ke `.jpg` kualitas 92 saat ditulis ke ZIP; foto JPG/PNG/TIF disalin langsung byte-by-byte dari disk ke stream ZIP tanpa menumpuk di RAM).
     - Memancarkan event `zip-progress` agar tombol ZIP menampilkan progres real-time dan ter-disable selama proses berlangsung.
   - `get_problem_rows_tsv()` → membangun teks TSV 3 kolom (`Nama\tMasalah\tFoto`) dengan sanitasi formula injection untuk tombol *"Salin data yang belum cocok"*.
7. **Tutorial & Reset**
   - `reset_all()` → mengosongkan `AppState`, membatalkan proses berjalan (`AtomicU64` run ID), dan membersihkan cache thumbnail.
   - `load_tutorial_dummy(stage: "excel" | "photos")` → memuat 13 baris guru contoh & 11 foto dummy (dibuat di Rust sebagai JPEG ringan di memori/cache sesi tutorial) agar tutorial 14 langkah berjalan persis seperti di website tanpa menyentuh file asli pengguna dan tanpa memicu auto-download file ke komputer!

### 5.3 Alur Drag-and-Drop Native Windows
Pada Tauri v2, browser `DataTransfer` standar tidak memberikan path disk penuh — melainkan `webview.on_drag_drop_event` (`tauri://drag-drop`) memberikan `paths: Vec<PathBuf>` beserta koordinat posisi jatuh (`position: { x, y }`).
- Frontend memanfaatkan `getCurrentWebview().onDragDropEvent(...)`:
  - Memeriksa apakah posisi kursor berada di atas `#dropExcel` atau `#dropFoto` (berdasarkan `getBoundingClientRect()`), atau mendeteksi otomatis berdasarkan tipe path (file `.xlsx/.xls/.xlsm/.csv` → masuk ke Excel; folder atau file gambar → masuk ke Foto — bahkan jika dijatuhkan di area kartu Sumber Data!).

### 5.4 Detail Perilaku Mode Path di Software Windows
- **Default mode:** `Lengkap (Path Absolut)` (`pm = "abs"`), dengan path absolut diambil otomatis dari setiap foto (`p.fullPath`, contoh: `D:\Foto\Kelas 9\Ahmad Fauzi.jpg`). Input manual `prefixInput` tidak wajib diisi lagi — hanya muncul opsional bila pengguna ingin *mengganti* prefix folder (mis. merakit file di PC A untuk folder di drive lain PC B).
- **Default pemisah:** Windows `\` (dengan opsi `Mac /` tetap tersedia bila pengguna sengaja menyiapkan paket untuk Mac).
- **Default nama kolom foto:** `@Foto` — bila pengguna mengetik tanpa `@` (misal `Foto`), backend otomatis menambahkan `@` di depan saat menulis header output.

---

## 6. Keputusan Pengguna vs Keputusan Builder

### Sudah Diputuskan Pengguna
- Fokus sepenuhnya sebagai **Software Desktop Windows** (tidak mempertahankan versi web).
- Backend menggunakan **Rust** agar ringan dan anti-FC saat memproses banyak file besar.
- **UI/UX harus sama seperti website DatDetDot** yang sudah ada.
- Output dibagi menjadi **2 folder terpisah**: 1 **Portable** dan 1 **Installer**.

### Diserahkan ke Builder (*Left to Builder*)
- Pemilihan versi exact crate Rust (`tauri = "2"`, `tauri-plugin-dialog`, `umya-spreadsheet`, `calamine`, `csv`, `walkdir`, `image`, `zip`, `unicode-normalization`, `lru`, `rayon`, `serde`, `tokio`).
- Detail penyetelan ukuran cache LRU thumbnail & batas thread paralel agar RAM tetap rendah.
- Detail konfigurasi NSIS (`tauri.conf.json` -> `bundle.windows.nsis`) untuk tampilan installer standar (bahasa Inggris/Indonesia, ikon, *installMode*).
- Pengemasan font UI (apakah menanam WOFF2 `IBM Plex Sans`/`IBM Plex Mono` secara lokal di `ui/fonts/` atau fallback sistem — disarankan unduh & tanam subset WOFF2 lokal saat build agar tipografi 100% identik meski offline).
- Unit test Rust (`cargo test`) untuk `excel.rs`, `matcher.rs`, `photos.rs`, dan `exporter.rs`.
