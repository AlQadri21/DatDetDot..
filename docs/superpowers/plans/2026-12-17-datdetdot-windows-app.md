# DatDetDot Windows Desktop App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mengubah proyek DatDetDot menjadi software desktop Windows berbasis Tauri v2 + Rust native yang otomatis membaca path absolut Windows untuk Adobe InDesign, anti-FC untuk ribuan foto besar, mempertahankan UI/UX website, serta menghasilkan 2 distribusi terpisah (`dist-windows/portable/DatDetDot.exe` dan `dist-windows/installer/DatDetDot-Setup.exe`).

**Architecture:** Frontend tetap memakai HTML/CSS/JS statis dari website di dalam `ui/` (`frontendDist` Tauri v2, tertanam di binary `.exe` dengan `withGlobalTauri: true` tanpa JS bundler), sedangkan seluruh pekerjaan berat (Excel/CSV, scan folder & path absolut, matching engine, thumbnail/preview on-demand lewat custom URI protocol `datdetdot://`, export UTF-16LE BOM & streaming ZIP) berjalan di backend Rust native (`src-tauri/`) pada *background thread*.

**Tech Stack:** Rust (`rustc`/`cargo`, `x86_64-pc-windows-msvc`), Tauri v2 (`tauri`, `tauri-plugin-dialog`, `@tauri-apps/cli@^2`), `umya-spreadsheet`, `calamine`, `csv`, `encoding_rs`, `walkdir`, `unicode-normalization`, `image`, `kamadak-exif`, `zip`, `lru`, `rayon`, `tokio`, `serde`/`serde_json`, Vanilla JS/CSS/HTML (`ui/`).

**Spec:** [2026-12-17-datdetdot-windows-app-design.md](file:///c:/Users/DuxyDux/Documents/DatDetDot-website/web-sinkron-excel-foto-indesign/docs/superpowers/specs/2026-12-17-datdetdot-windows-app-design.md)

## Global Constraints

- Target platform: Windows 10/11 x64 (`x86_64-pc-windows-msvc`), fokus penuh software Windows (tidak mempertahankan deployment web).
- 100% offline & privat: tidak ada permintaan jaringan eksternal (hapus Abacus JSONP, hapus radio lama, hapus SheetJS CDN).
- UI/UX harus sama dengan website DatDetDot (tema *near-black* `#050505` / `#111111`, masthead + `EyeTracker`, stats bar, tabel paginasi 50 baris, lightbox zoom/pan/pinch, picker manual, *scroll anchoring*, *pixel-grid loader*, tutorial interaktif).
- Default mode kolom `@Foto` adalah **Lengkap (Path Absolut Windows)** terisi otomatis dari path asli file foto di disk; tombol ZIP menghasilkan 1 folder datar tanpa subfolder `Foto/`.
- Memori rendah & anti-FC: WebView tidak pernah memegang byte mentah foto/Excel; dekode gambar dibatasi semaphore maks 3 paralel + LRU cache (250 thumb `168px` JPEG Q65, 3 preview `1200px` JPEG Q80); ZIP ditulis streaming langsung ke disk (`CompressionMethod::Stored`).
- Dua folder output terpisah: `dist-windows/portable/DatDetDot.exe` (1 file standalone tanpa dependensi eksternal) dan `dist-windows/installer/DatDetDot-Setup.exe` (installer NSIS).
- Workspace saat ini belum memiliki repository git (langkah commit bersifat opsional jika user tidak memakai git).

## Review Focus

1. **Prefix verbatim Windows `\\?\` dari `fs::canonicalize()`**: Adobe InDesign menolak path `\\?\D:\Foto\Ahmad.jpg` — `photos.rs` wajib menormalisasi menjadi `D:\Foto\Ahmad.jpg` (dan `\\?\UNC\srv\share` → `\\srv\share`). *(Dipin pada test Task 3)*
2. **File CSV regional Indonesia (pemisah `;`, UTF-8 BOM, atau Windows-1252)**: Excel Windows berbahasa Indonesia sering menyimpan `.csv` dengan `;` — `excel.rs` wajib mendeteksi pemisah `,`/`;` dan encoding non-UTF-8 tanpa rusak. *(Dipin pada test Task 2)*
3. **Nama file foto bersimbol (`#`, `%`, `,`, `"`, Unicode NFD/NFC) atau sangat panjang pada ZIP**: `exporter.rs` wajib menyederhanakan nama file salinan di ZIP ke ASCII pendek unik (`001_Ahmad-Fauzi.jpg`) dan membatasi panjang nama `.txt` agar aman dari batas 260 karakter Windows. *(Dipin pada test Task 6)*
4. **Orientasi EXIF pada foto kamera/HP (portrait tersimpan landscape dengan tag EXIF 6/8)**: `imaging.rs` wajib menerapkan rotasi EXIF agar thumbnail, preview lightbox, dan hasil konversi `.jpg` tidak miring. *(Dipin pada test Task 5)*
5. **File gambar korup / 0-byte atau placeholder custom tidak terbaca**: `imaging.rs` dan `exporter.rs` tidak boleh *panic* atau FC — dekode gagal mengembalikan `Err` bersih (UI menampilkan placeholder inisial; export memberi pesan error terarah). *(Dipin pada test Task 5 & Task 6)*

---

## File Map

| File | Tanggung Jawab |
|---|---|
| `package.json` | Dev dependency `@tauri-apps/cli@^2` & skrip npm build |
| `src-tauri/Cargo.toml`, `build.rs`, `tauri.conf.json`, `capabilities/default.json` | Manifest Rust, konfigurasi Tauri v2, window, protokol, NSIS bundle |
| `src-tauri/icons/*` | Ikon aplikasi Windows (`.ico` & PNG) dari logo mata DatDetDot |
| `src-tauri/assets/foto-kosong.jpg` | Template bawaan 4000×6000 tertanam via `include_bytes!` |
| `src-tauri/src/state.rs` | Model data & `AppState` thread-safe (`RwLock`, LRU cache, cancellation `AtomicU64`) |
| `src-tauri/src/excel.rs` | Parser `.xlsx`/`.xlsm` (`umya-spreadsheet` + fallback `calamine`), `.xls` (`calamine`), `.csv` + deteksi header & kolom nama |
| `src-tauri/src/photos.rs` | Scanner rekursif `walkdir`, normalisasi NFD, `base_name`, strip `\\?\`, deduplikasi |
| `src-tauri/src/matcher.rs` | `similarity`, exact match + global best-first fuzzy match + top-3 suggestions |
| `src-tauri/src/imaging.rs` | Decode gambar + EXIF orientation + resize thumb/preview + konversi JPG + generator potret dummy tutorial |
| `src-tauri/src/exporter.rs` | Resolusi path semua mode, pratinjau, UTF-16LE BOM writer, matriks placeholder, streaming ZIP datar, TSV masalah |
| `src-tauri/src/lib.rs`, `src-tauri/src/main.rs` | Pendaftaran command Tauri, async custom protocol `datdetdot://`, setup state & dialog plugin |
| `ui/index.html`, `ui/css/style.css`, `ui/js/eye-tracker.js`, `ui/js/app.js`, `ui/assets/foto-kosong-thumb.jpg`, `ui/fonts/*` | Frontend identik website terhubung ke command Rust + native drag-drop |
| `build-windows.ps1` | Skrip 1 perintah build Portable & Installer ke `dist-windows/portable/` & `dist-windows/installer/` |
| `README.md` | Dokumentasi software Windows DatDetDot & cara build |

---

### Task 1: Scaffolding Tauri v2, Ikon Aplikasi, Aset Embedded & `state.rs`

**Files:**
- Create: `package.json`
- Create: `src-tauri/Cargo.toml`
- Create: `src-tauri/build.rs`
- Create: `src-tauri/tauri.conf.json`
- Create: `src-tauri/capabilities/default.json`
- Create: `src-tauri/icons/icon.ico`, `32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.png`
- Create: `src-tauri/assets/foto-kosong.jpg` (salin dari `assets/foto-kosong.jpg`)
- Create: `ui/assets/foto-kosong-thumb.jpg` (salin dari `assets/foto-kosong-thumb.jpg`)
- Create: `ui/index.html` (salinan awal dari root `index.html` agar `frontendDist` valid sejak Task 1)
- Create: `src-tauri/src/state.rs`
- Create: `src-tauri/src/main.rs`
- Create: `src-tauri/src/lib.rs` (kerangka minimal yang lolos `cargo check`)

**Interfaces:**
- Produces in `src-tauri/src/state.rs`:
  - `pub struct PhotoEntry { pub id: u32, pub file_name: String, pub base: String, pub rel: String, pub full_path: String, pub norm: String, pub ext: String, pub size: u64, pub modified: u64 }`
  - `pub enum MatchKind { Exact, Similar, Manual }`
  - `pub struct MatchEntry { pub photo_id: Option<u32>, pub kind: Option<MatchKind>, pub score: f64 }`
  - `pub struct PlaceholderUpload { pub full_path: String, pub name: String, pub width: u32, pub height: u32, pub size_bytes: u64 }`
  - `pub struct PlaceholderState { pub enabled: bool, pub source: String, pub upload: Option<PlaceholderUpload> }`
  - `pub struct Suggestion { pub photo_id: u32, pub file_name: String, pub score: f64 }`
  - `pub struct MatchCounts { pub total: usize, pub photos: usize, pub matched: usize, pub similar: usize, pub miss: usize, pub extra: usize }`
  - `pub struct AppState` (dibungkus `Arc` / `RwLock` + `AtomicU64` `run_id`, `thumb_gen`, `LruCache<u32, Vec<u8>>` `thumb_cache` cap 250, `preview_cache` cap 3, `HashMap<u32, Vec<u8>>` `dummy_photos` untuk tutorial, `Arc<tokio::sync::Semaphore>` `decode_sem` cap 3)

- [ ] **Step 1: Siapkan `package.json`, `src-tauri/` manifest, aset embedded, dan generate ikon Windows `.ico` / PNG dari logo DatDetDot**
  - `package.json`: devDependency `@tauri-apps/cli: "^2"`, scripts `dev`, `build`.
  - `src-tauri/Cargo.toml`: `name = "datdetdot"`, `version = "1.0.0"`, `edition = "2021"`, dependencies: `tauri = { version = "2", features = ["protocol-asset"] }`, `tauri-plugin-dialog = "2"`, `tauri-build = "2"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `tokio = { version = "1", features = ["sync", "rt-multi-thread"] }`, `umya-spreadsheet = "2"`, `calamine = "0.26"`, `csv = "1"`, `encoding_rs = "0.8"`, `walkdir = "2"`, `unicode-normalization = "0.1"`, `image = { version = "0.25", default-features = false, features = ["jpeg", "png", "webp", "tiff", "gif", "bmp"] }`, `kamadak-exif = "0.5"`, `zip = { version = "2", default-features = false }`, `lru = "0.12"`, `rayon = "1"`, dev-dependencies: `tempfile = "3"`.
  - `src-tauri/tauri.conf.json`: `productName: "DatDetDot"`, `identifier: "com.duxydux.datdetdot"`, `build.frontendDist: "../ui"`, `app.withGlobalTauri: true`, `app.security.csp` mengizinkan `img-src 'self' http://datdetdot.localhost data: blob:` dan `style-src 'self' 'unsafe-inline'`, window default `1280x820`, `minWidth: 760`, `minHeight: 600`, `dragDropEnabled: true`, `bundle.targets: ["nsis"]`, `bundle.windows.webviewInstallMode: { type: "downloadBootstrapper" }`, `bundle.windows.nsis: { installMode: "currentUser", displayLanguageSelector: false }`.
  - Generate `src-tauri/icons/{icon.ico,32x32.png,128x128.png,128x128@2x.png,icon.png}` menggunakan Python (Pillow atau script PNG/ICO generator murni) sesuai desain favicon DatDetDot (`#050505` rounded bg, `#f5f5f5` body, dua mata vertikal `#050505`).
  - Salin `assets/foto-kosong.jpg` → `src-tauri/assets/foto-kosong.jpg` dan `assets/foto-kosong-thumb.jpg` → `ui/assets/foto-kosong-thumb.jpg`.

- [ ] **Step 2: Install `@tauri-apps/cli` lokal via npm**
  - Run: `npm install`
  - Expected: Exit 0, `node_modules/.bin/tauri.cmd` tersedia.

- [ ] **Step 3: Tulis `src-tauri/src/state.rs`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs` (kerangka minimal)**
  - Implementasikan seluruh struct state dengan `#[derive(Clone, Debug, Serialize, Deserialize)]` dan `#[serde(rename_all = "camelCase")]` untuk tipe yang dikirim ke JS, serta helper `AppState::counts(&self) -> MatchCounts` dan `AppState::reset(&mut self)`.

- [ ] **Step 4: Verifikasi kompilasi awal Rust & Tauri**
  - Run: `cargo check --manifest-path src-tauri/Cargo.toml`
  - Expected: Exit 0 tanpa error kompilasi.

---

### Task 2: Parser Excel & CSV dengan Preservasi Format Tampil (`src-tauri/src/excel.rs`)

**Files:**
- Create: `src-tauri/src/excel.rs`
- Modify: `src-tauri/src/lib.rs` (deklarasi `pub mod excel;`)

**Interfaces:**
- Consumes: `crate::photos::normalize_name` (atau helper `normalize_name` dipindah ke `excel.rs`/`matcher.rs` — taruh `pub fn normalize_name(s: &str) -> String` di `src-tauri/src/state.rs` agar dapat dipakai `excel.rs`, `photos.rs`, dan `matcher.rs` tanpa circular dependency!)
- Produces in `src-tauri/src/excel.rs`:
  - `pub struct SheetData { pub headers: Vec<String>, pub rows: Vec<Vec<String>>, pub row_norm: Vec<String>, pub name_col: usize }`
  - `pub struct ParsedWorkbook { pub file_name: String, pub file_path: String, pub excel_base: String, pub sheet_names: Vec<String>, pub sheets: Vec<Vec<Vec<String>>> }`
  - `pub fn parse_excel_file(path: &Path) -> Result<ParsedWorkbook, String>`
  - `pub fn apply_sheet_aoa(aoa: Vec<Vec<String>>) -> SheetData`
  - `pub fn parse_csv_bytes(bytes: &[u8]) -> Result<Vec<Vec<String>>, String>`

- [ ] **Step 1: Tulis unit test yang gagal di `src-tauri/src/excel.rs`**
  - `test_apply_aoa_does_not_drop_header_when_row1_has_guru_matematika`:
    - Input `[["Nama", "Jabatan"], ["Ahmad Fauzi", "Guru Matematika"]]`
    - Assert `headers == ["Nama", "Jabatan"]`, `rows.len() == 1`, `rows[0][0] == "Ahmad Fauzi"`, `name_col == 0`.
  - `test_apply_aoa_skips_report_title_row`:
    - Input `[["DAFTAR SISWA KELAS 9", ""], ["No", "Nama Siswa", "Kelas"], ["1", "Budi", "9A"]]`
    - Assert `headers == ["No", "Nama Siswa", "Kelas"]`, `rows.len() == 1`, `name_col == 1`.
  - `test_apply_aoa_deduplicates_headers_and_prefers_nama_siswa_over_nama_kelas`:
    - Input `[["Nama Kelas", "Nama Siswa", "", "Nilai", "Nilai"], ["9A", "Dewi", "x", "90", "95"]]`
    - Assert `headers == ["Nama Kelas", "Nama Siswa", "Kolom 3", "Nilai", "Nilai (2)"]`, `name_col == 1`.
  - `test_parse_csv_semicolon_utf8_bom_and_windows1252`:
    - Test 1: `\u{FEFF}No;Nama;Kota\r\n1;Budi;Makassar\r\n` → 2 rows, 3 cols, `"No"` tanpa BOM.
    - Test 2: bytes Windows-1252 (`Caf\xE9`) → terdekode menjadi `"Café"`.
  - `test_parse_xlsx_preserves_formatted_date_and_zero_padded_id`:
    - Buat file `.xlsx` sementara memakai `umya_spreadsheet::new_file()` dengan sel `A1="No"`, `B1="Nama"`, `C1="Tanggal Lahir"`, `A2=1` berformat `"0000"`, `B2="Fatimah"`, `C2=39677` (17 Agt 2008) berformat `"dd/mm/yyyy"`, simpan ke `tempfile`, baca dengan `parse_excel_file`.
    - Assert `rows[0][0] == "0001"` dan `rows[0][2] == "17/08/2008"`.

- [ ] **Step 2: Jalankan test untuk memastikan gagal sebelum implementasi**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml excel`
  - Expected: FAIL (belum diimplementasi).

- [ ] **Step 3: Implementasikan `src-tauri/src/excel.rs`**
  - `.xlsx`/`.xlsm`: baca via `umya_spreadsheet::reader::xlsx::read`, iterasi `max_row` × `max_col` memakai `sheet.get_formatted_value((col, row))`; bila gagal, *fallback* ke `calamine::open_workbook_auto`.
  - `.xls`: baca via `calamine::open_workbook_auto`, format `Data::Float(f)` tanpa `.0` jika `f.fract() == 0.0`, dan `Data::DateTime` menjadi `DD/MM/YYYY`.
  - `.csv`: strip UTF-8 BOM, decode UTF-8 atau fallback `encoding_rs::WINDOWS_1252`, hitung frekuensi `,` vs `;` di baris pertama (di luar tanda kutip) untuk memilih delimiter otomatis, lalu parse dengan `csv::ReaderBuilder::new().has_headers(false).flexible(true)`.
  - `apply_sheet_aoa`: filter baris kosong; hanya cek baris `1..5` sebagai header jika `aoa[0]` **bukan** header valid (misal hanya punya ≤ 1 sel non-kosong atau tidak ada sel cocok pola header, sementara baris `hi` punya ≥ 2 sel dan cocok pola `^(no\.?|nama|siswa|murid|guru|peserta)\b` tanpa digit). Deduplikasi header + skor tebakan `name_col` identik dengan desain website.

- [ ] **Step 4: Jalankan test untuk verifikasi PASS**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml excel`
  - Expected: semua 5 test PASS.

---

### Task 3: Scanner Folder Foto Rekursif & Normalisasi Path Windows (`src-tauri/src/photos.rs`)

**Files:**
- Create: `src-tauri/src/photos.rs`
- Modify: `src-tauri/src/lib.rs` (deklarasi `pub mod photos;`)

**Interfaces:**
- Consumes: `crate::state::{PhotoEntry, normalize_name}`
- Produces in `src-tauri/src/photos.rs`:
  - `pub const IMG_EXT: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff", "gif", "webp", "bmp"];`
  - `pub struct ScanResult { pub photos: Vec<PhotoEntry>, pub root_name: String, pub root_path: String, pub dup_count: usize, pub skipped: usize, pub webp_count: usize }`
  - `pub fn strip_windows_verbatim(path: &Path) -> String`
  - `pub fn base_name(file_name: &str) -> String`
  - `pub fn ext_of(file_name: &str) -> String`
  - `pub fn scan_photo_paths(paths: &[PathBuf]) -> ScanResult`

- [ ] **Step 1: Tulis unit test yang gagal di `src-tauri/src/photos.rs`**
  - `test_strip_windows_verbatim_prefix`:
    - Assert `\\?\D:\Foto\Kelas 9\Ahmad.jpg` → `D:\Foto\Kelas 9\Ahmad.jpg`
    - Assert `\\?\UNC\server\share\Ahmad.jpg` → `\\server\share\Ahmad.jpg`
  - `test_base_name_strips_double_image_extensions`:
    - Assert `base_name("Ahmad.jpg.jpg") == "Ahmad"`, `base_name("Dr. Budi.PNG.jpg") == "Dr. Budi"`.
  - `test_scan_photo_paths_recursive_subfolders_dedupe_and_webp_count`:
    - Buat temp dir `Kelas 9/` berisi `SubA/Ahmad.jpg`, `SubB/Ahmad.jpg`, `Dewi.webp`, `catatan.txt`.
    - Panggil `scan_photo_paths(&[root])`.
    - Assert `photos.len() == 3`, `skipped == 1`, `dup_count == 1`, `webp_count == 1`, semua `full_path` tidak diawali `\\?\` dan benar-benar menunjuk file yang ada, `rel` memakai `/` (mis. `Kelas 9/SubA/Ahmad.jpg`).

- [ ] **Step 2: Jalankan test untuk memastikan gagal**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml photos`
  - Expected: FAIL.

- [ ] **Step 3: Implementasikan `src-tauri/src/photos.rs`**
  - Gunakan `walkdir::WalkDir::new(p).follow_links(false)` untuk folder, dan tangani juga file tunggal yang dipilih langsung.
  - Gunakan `std::fs::canonicalize` bila berhasil lalu `strip_windows_verbatim` agar `full_path` selalu berupa path absolut Windows bersih (`D:\...`).
  - Urutkan `photos` berdasarkan `rel` secara leksikografis, tetapkan `id` mulai dari `1`, hitung `dup_count` (jumlah `norm` unik yang muncul > 1 kali) dan `webp_count` (jumlah file berekstensi `webp` atau `bmp`).

- [ ] **Step 4: Jalankan test untuk verifikasi PASS**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml photos`
  - Expected: semua test PASS.

---

### Task 4: Mesin Pencocokan Native Rust (`src-tauri/src/matcher.rs`)

**Files:**
- Create: `src-tauri/src/matcher.rs`
- Modify: `src-tauri/src/lib.rs` (deklarasi `pub mod matcher;`)

**Interfaces:**
- Consumes: `crate::state::{PhotoEntry, MatchEntry, MatchKind, Suggestion}`
- Produces in `src-tauri/src/matcher.rs`:
  - `pub fn similarity(a: &str, b: &str) -> f64`
  - `pub fn run_matching<F>(row_norms: &[String], photos: &[PhotoEntry], on_progress: F) -> Vec<MatchEntry> where F: Fn(usize, usize) + Sync`
  - `pub fn suggestions_for_row(row_norm: &str, photos: &[PhotoEntry], used_ids: &HashSet<u32>) -> Vec<Suggestion>`

- [ ] **Step 1: Tulis unit test yang gagal di `src-tauri/src/matcher.rs`**
  - `test_similarity_exact_typo_and_titles`:
    - `similarity("dewi lestari", "dewi lestarii") >= 0.90`
    - `similarity("dr bambang sutrisno s pd", "bambang sutrisno") >= 0.85`
    - `similarity("citra lestari", "02 citra lestari") >= 0.85`
  - `test_similarity_single_word_with_numeric_prefix`:
    - `similarity("citra", "02 citra") >= 0.85` (tertangani tanpa merusak skor nama lain yang tidak mirip).
  - `test_similarity_rejects_duplicate_token_and_single_char_false_positive`:
    - `similarity("ahmad ahmad", "ahmad budi") < 0.80`
    - `similarity("m putri", "m aulia putri") < 0.80`
  - `test_run_matching_global_best_first_prevents_match_stealing`:
    - Rows: `["andi pratama", "andi pratama putro"]`, Photos: `["andi pratama putra"]`
    - Assert row 1 (`"andi pratama putro"`, ~94%) yang mendapat foto, bukan dicuri oleh row 0 (`"andi pratama"`, ~86%)!
  - `test_run_matching_large_same_first_letter_beyond_400`:
    - 450 foto berawalan `'a'` + 1 baris typo cocok dengan foto ke-449 (`"ahmad zulfikar"` vs `"ahmad zulfikaar"`). Assert tetap ditemukan!
  - `test_suggestions_for_row_returns_top3_unused_sorted`:
    - Assert hanya mengembalikan foto tak terpakai dengan skor ≥ 0.45, terurut menurun, maks 3 item.

- [ ] **Step 2: Jalankan test untuk memastikan gagal**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml matcher`
  - Expected: FAIL.

- [ ] **Step 3: Implementasikan `src-tauri/src/matcher.rs`**
  - `similarity`: Levenshtein (dengan short-circuit jika beda panjang > 45% * max_len) + aturan subset token yang hanya menghitung token unik panjang ≥ 2 (non-duplikat), plus aturan khusus awalan nomor urut pada foto (`^\d+\s+` dihapus saat perbandingan sekunder sehingga `"02 citra"` vs `"citra"` mendapat skor `0.86` untuk status *Mirip*).
  - `run_matching`:
    1. Pass 1: exact match via `HashMap<&str, Vec<u32>>`.
    2. Pass 2: indeks token (`len >= 3`) + indeks huruf awal (tanpa batas 400, cukup filter beda panjang ≤ 35%) + token setelah strip nomor awal. Kumpulkan seluruh pasangan `(score, row_idx, photo_id)` dengan `score >= 0.80` (paralel dengan `rayon` bila `pending.len() > 200`), urutkan menurun berdasarkan `score`, lalu tetapkan secara *global best-first* sehingga pasangan terbaik selalu menang.

- [ ] **Step 4: Jalankan test untuk verifikasi PASS**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml matcher`
  - Expected: semua 6 test PASS.

---

### Task 5: Pipeline Gambar Berbatas Memori & Orientasi EXIF (`src-tauri/src/imaging.rs`)

**Files:**
- Create: `src-tauri/src/imaging.rs`
- Modify: `src-tauri/src/lib.rs` (deklarasi `pub mod imaging;`)

**Interfaces:**
- Consumes: crate `image`, `kamadak-exif`
- Produces in `src-tauri/src/imaging.rs`:
  - `pub fn render_resized_jpeg(path: &Path, max_side: u32, quality: u8) -> Result<Vec<u8>, String>`
  - `pub fn convert_to_jpeg_bytes(path: &Path, quality: u8) -> Result<Vec<u8>, String>`
  - `pub fn read_image_dimensions(path: &Path) -> Option<(u32, u32)>`
  - `pub fn generate_dummy_portrait_jpeg(name: &str, hue: f32) -> Vec<u8>`

- [ ] **Step 1: Tulis unit test yang gagal di `src-tauri/src/imaging.rs`**
  - `test_render_resized_jpeg_downscales_and_keeps_aspect_ratio`:
    - Buat gambar PNG 800×400 sementara, panggil `render_resized_jpeg(&p, 168, 65)`.
    - Decode hasilnya → assert ukuran 168×84 dan format valid JPEG (`bytes[0..2] == [0xFF, 0xD8]`).
  - `test_convert_webp_to_jpeg_bytes`:
    - Simpan WebP 100×120 sementara, panggil `convert_to_jpeg_bytes(&p, 92)`.
    - Decode hasilnya → assert valid JPEG 100×120.
  - `test_apply_exif_orientation_rotates_90_cw`:
    - Verifikasi helper `apply_orientation(img, 6)` memutar gambar 80×40 menjadi 40×80 (orientasi portrait EXIF tag 6).
  - `test_corrupt_or_zero_byte_image_returns_err_without_panic`:
    - File 0-byte `.jpg` → `render_resized_jpeg` & `convert_to_jpeg_bytes` mengembalikan `Err(_)`, `read_image_dimensions` mengembalikan `None`.

- [ ] **Step 2: Jalankan test untuk memastikan gagal**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml imaging`
  - Expected: FAIL.

- [ ] **Step 3: Implementasikan `src-tauri/src/imaging.rs`**
  - Baca tag EXIF `Orientation` via `kamadak-exif` sebelum mengonversi ke `RgbImage` (rotasi 90/180/270 & flip sesuai standar EXIF 1–8).
  - Gunakan `image::imageops::FilterType::Triangle` untuk thumbnail `168px` (cepat & ringan) dan `CatmullRom` untuk preview `1200px`.
  - Encode JPEG via `image::codecs::jpeg::JpegEncoder::new_with_quality`.
  - `generate_dummy_portrait_jpeg`: gambar siluet oval + latar gradien HSL sesuai `hue` (200×300 JPEG) untuk 11 foto contoh tutorial.

- [ ] **Step 4: Jalankan test untuk verifikasi PASS**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml imaging`
  - Expected: semua 4 test PASS.

---

### Task 6: Exporter Data Merge UTF-16LE & Streaming ZIP Datar (`src-tauri/src/exporter.rs`)

**Files:**
- Create: `src-tauri/src/exporter.rs`
- Modify: `src-tauri/src/lib.rs` (deklarasi `pub mod exporter;`)

**Interfaces:**
- Consumes: `crate::state::{PhotoEntry, MatchEntry, MatchKind, PlaceholderState}`, `crate::imaging::convert_to_jpeg_bytes`
- Produces in `src-tauri/src/exporter.rs`:
  - `pub const BUILTIN_PH_NAME: &str = "foto-kosong.jpg";`
  - `pub const BUILTIN_PH_BYTES: &[u8] = include_bytes!("../assets/foto-kosong.jpg");`
  - `pub struct ExportOptions { pub mode: String, pub sep: String, pub fmt: String, pub prefix: String, pub img_col: String, pub out_name: String }`
  - `pub struct ExportPreview { pub img_col: String, pub samples: Vec<String>, pub ph_path_preview: String, pub warnings: Vec<String> }`
  - `pub fn encode_utf16le_bom(text: &str) -> Vec<u8>`
  - `pub fn sanitize_zip_photo_name(index: usize, base: &str, ext: &str) -> String`
  - `pub fn safe_file_name(s: &str, max_len: usize) -> String`
  - `pub fn preview_export(headers: &[String], rows: &[Vec<String>], matches: &[MatchEntry], photos: &[PhotoEntry], ph: &PlaceholderState, opts: &ExportOptions) -> ExportPreview`
  - `pub fn write_data_merge_to_disk(dest_path: &Path, headers: &[String], rows: &[Vec<String>], matches: &[MatchEntry], photos: &[PhotoEntry], ph: &PlaceholderState, opts: &ExportOptions) -> Result<Vec<String>, String>`
  - `pub fn write_streaming_zip_to_disk<F>(dest_zip: &Path, headers: &[String], rows: &[Vec<String>], matches: &[MatchEntry], photos: &[PhotoEntry], ph: &PlaceholderState, opts: &ExportOptions, on_progress: F) -> Result<usize, String> where F: Fn(usize, usize)`
  - `pub fn build_problem_rows_tsv(rows: &[Vec<String>], name_col: usize, matches: &[MatchEntry], photos: &[PhotoEntry]) -> Option<(usize, String)>`

- [ ] **Step 1: Tulis unit test yang gagal di `src-tauri/src/exporter.rs`**
  - `test_encode_utf16le_bom_and_auto_at_prefix_and_csv_newline_sanitization`:
    - Pastikan `opts.img_col = "Foto"` otomatis menjadi `"@Foto"`.
    - Pastikan sel berisi `"Baris 1\r\nBaris 2"` pada format `csv` dibersihkan baris barunya (tidak memecah record InDesign) dan dibungkus kutip bila ada koma/kutip.
    - Pastikan byte hasil diawali `[0xFF, 0xFE]` (UTF-16LE BOM).
  - `test_write_data_merge_abs_mode_auto_extracts_builtin_placeholder_and_uses_real_full_path`:
    - Simpan ke `temp/hasil.txt` dalam mode `abs` (tanpa prefix override), 1 baris cocok (`D:\Foto\Ahmad.jpg`) + 1 baris belum cocok dengan placeholder `builtin` aktif.
    - Assert `temp/foto-kosong.jpg` benar-benar tercipta di disk, baris 1 `@Foto` = `D:\Foto\Ahmad.jpg`, baris 2 `@Foto` = `<temp>\foto-kosong.jpg`.
  - `test_write_data_merge_abs_with_prefix_override_does_not_auto_extract`:
    - Mode `abs` dengan `prefix = "E:\\Target\\"`: assert `temp/foto-kosong.jpg` TIDAK dibuat, baris 2 `@Foto` = `E:\Target\foto-kosong.jpg`.
  - `test_write_data_merge_rel_mode_auto_copies_placeholder_beside_txt`:
    - Mode `rel` dengan placeholder custom: assert salinan file placeholder dibuat di `temp/` dan `@Foto` = nama file placeholder.
  - `test_streaming_zip_flat_structure_subfolder_collision_webp_conversion_and_zero_missing`:
    - Dua foto bernama sama di subfolder berbeda (`SubA/Ahmad #1.jpg` dan `SubB/Ahmad #1.jpg`) + 1 foto `.webp` + 1 baris pakai placeholder builtin.
    - Jalankan `write_streaming_zip_to_disk`.
    - Buka ZIP hasilnya dengan `zip::ZipArchive`:
      - Assert seluruh file berada dalam 1 folder datar `<pkg>/` (tidak ada subfolder `Foto/`).
      - Assert semua nama file ASCII aman & unik (`001_...jpg`, `002_...jpg`, dst.), foto `.webp` sudah menjadi `.jpg` valid (`0xFF 0xD8`), dan **100% nilai non-kosong di kolom `@Foto` pada `.txt` di dalam ZIP benar-benar ada di dalam arsip ZIP**.
  - `test_problem_rows_tsv_guards_formula_injection`:
    - Nama `"=SUM(A1)"` → diawali `'` (`'=SUM(A1)`).

- [ ] **Step 2: Jalankan test untuk memastikan gagal**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml exporter`
  - Expected: FAIL.

- [ ] **Step 3: Implementasikan `src-tauri/src/exporter.rs`**
  - Terapkan seluruh matriks resolusi path & placeholder sesuai Spec §2 & §5.2.
  - Pada `write_streaming_zip_to_disk`:
    - Buka `zip::ZipWriter::new(std::io::BufWriter::new(File::create(dest_zip)?))`.
    - Gunakan `FileOptions::default().compression_method(zip::CompressionMethod::Stored)` agar tidak mengompresi ulang JPEG/PNG dan tetap super cepat.
    - Untuk `.jpg`/`.jpeg`/`.png`/`.tif`/`.tiff`, salin langsung dengan `std::io::copy(&mut File::open(src)?, &mut zip)?` (konstan RAM ~8 KB per buffer!).
    - Untuk `.webp`/`.bmp`/`.gif`, panggil `convert_to_jpeg_bytes` lalu tulis dengan ekstensi `.jpg`.
    - Pastikan tidak ada path separator (`\`/`/`) pada nilai `@Foto` dalam `.txt` di ZIP, dan batasi panjang nama folder/file `.txt` (maks 60 karakter) agar aman dari batas 260 karakter Windows.

- [ ] **Step 4: Jalankan test untuk verifikasi PASS**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml exporter`
  - Expected: semua 6 test PASS.

---

### Task 7: Integrasi Tauri Command Layer, Protokol Gambar `datdetdot://`, & Frontend Identik Website (`src-tauri/src/lib.rs`, `ui/*`)

**Files:**
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/main.rs`
- Modify: `ui/index.html`
- Create: `ui/css/style.css` (bersih dari dead code radio & override berlapis, visual 100% identik)
- Create: `ui/js/eye-tracker.js` (salin dari `js/eye-tracker.js`)
- Create: `ui/js/app.js` (versi Tauri native memanggil `invoke()` & `datdetdot://`)
- Create: `ui/fonts/*` (unduh & tanam subset WOFF2 `IBM Plex Sans` & `IBM Plex Mono` agar tipografi 100% identik meski offline, atau fallback font sistem bila gagal unduh)
- Delete: file khusus web lama yang sudah digantikan (`index.html` root, `css/`, `js/`, `assets/`, `rust/`, `wasm/`)

**Interfaces:**
- Consumes: seluruh modul Rust (`state`, `excel`, `photos`, `matcher`, `imaging`, `exporter`)
- Produces:
  - Command Tauri lengkap sesuai Spec §5.2 (`pick_excel_dialog`, `load_excel_path`, `select_sheet`, `select_name_column`, `pick_photo_folder_dialog`, `pick_photo_files_dialog`, `load_photos_from_paths`, `query_rows`, `get_suggestions`, `get_extra_photos`, `query_picker_photos`, `assign_photo`, `get_lightbox_list`, `set_placeholder_config`, `pick_placeholder_image`, `clear_placeholder_image`, `save_builtin_template_dialog`, `preview_output`, `export_data_merge_dialog`, `export_zip_dialog`, `get_problem_rows_tsv`, `reset_all`, `load_tutorial_dummy`).
  - Custom async URI protocol `datdetdot` (pada Windows WebView2 Tauri v2 diakses melalui `http://datdetdot.localhost/thumb/{id}?g={gen}`, `http://datdetdot.localhost/preview/{id}?g={gen}`, `http://datdetdot.localhost/custom-ph?t={ts}`, dengan pembatas `decode_sem` maks 3 & LRU cache).

- [ ] **Step 1: Implementasikan seluruh command Tauri & async protocol `datdetdot://` di `src-tauri/src/lib.rs`**
  - Semua operasi I/O (baca Excel, scan folder, matching, dekode gambar, export disk/ZIP) dijalankan via `tauri::async_runtime::spawn_blocking` agar *main UI thread* Windows tidak pernah macet.
  - Gunakan `tauri_plugin_dialog::DialogExt` untuk dialog buka file, buka folder, dan simpan file native Windows.
  - Validasi path & kembalikan pesan error berbahasa Indonesia yang jelas untuk ditampilkan di toast / `showLoadError`.

- [ ] **Step 2: Siapkan `ui/index.html`, `ui/css/style.css`, `ui/js/eye-tracker.js`, dan font lokal**
  - Pertahankan 100% bahasa visual, layout, warna, spacing, animasi `EyeTracker`, lightbox zoom/pan/pinch, picker manual, dan pixel-grid loader.
  - Hapus seluruh sisa CSS radio lama (~174 baris) dan rapikan deklarasi `body` / `.card` / `.btn` / `.masthead` yang bertumpuk tanpa mengubah tampilan akhirnya sedikit pun.
  - Sesuaikan elemen UI desktop:
    - Masthead note: `Offline · Path absolut otomatis`
    - `#minorBar`: isi dengan tombol **Bersihkan / Reset data** (`#btnReset`) + ringkasan folder root absolut.
    - Toolbar filter: tambah tab **Mirip** (`Semua | Mirip | Belum cocok`).
    - Panel Data Merge:
      - Mode default `Lengkap` (`checked`) dengan penjelasan bahwa alamat asli folder foto otomatis dipakai (dan input `#prefixInput` opsional untuk ganti awalan path bila ingin pindah ke PC lain).
      - Tambahkan kotak ringkas **Pratinjau path `@Foto`** (`#pathPreview`) menampilkan 2–3 contoh path nyata + peringatan bila ada file `.webp`.
      - Posisikan tombol primary **Simpan file Data Merge** (dengan path absolut otomatis!) dan **Simpan paket lengkap ZIP (lintas PC)** secara jelas beserta progres ZIP.
    - Hapus komentar radio & pastikan tidak ada `<script>` pihak ketiga eksternal (Abacus JSONP dihapus).

- [ ] **Step 3: Implementasikan `ui/js/app.js` terhubung penuh ke backend Rust**
  - Pindahkan persistensi `localStorage` ke top-level (bukan di dalam `resetAll()`!).
  - Gunakan `window.__TAURI__.core.invoke(...)`, `window.__TAURI__.event.listen("match-progress" | "zip-progress")`, dan `window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(...)` untuk drag-and-drop native Windows (mendeteksi drop Excel vs Folder/File Foto berdasarkan posisi & ekstensi).
  - Gunakan `http://datdetdot.localhost/thumb/{id}?g={gen}` pada `<img loading="lazy">` di tabel & picker, serta `http://datdetdot.localhost/preview/{id}?g={gen}` pada lightbox — dengan fallback SVG inisial (yang sudah di-`esc()`) bila gagal.
  - Pertahankan *scroll anchoring* (`captureRowView`/`restoreRowView`), keyboard shortcuts lightbox (`ArrowLeft/Right`, `+`/`-`/`0`, `Escape`), dan tutorial 14 langkah (dengan konfirmasi sebelum mereset kerja nyata, bebas *race condition*, tanpa auto-download paksa, dan memanggil `tutEye.destroy()` saat ditutup).

- [ ] **Step 4: Hapus file lama versi web di root yang sudah digantikan & verifikasi semua test + kompilasi**
  - Hapus `index.html`, `css/`, `js/`, `assets/`, `rust/`, `wasm/` di root setelah seluruh aset yang dibutuhkan sudah berada di `ui/` dan `src-tauri/`.
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: seluruh unit test Rust PASS (0 failure, 0 warning kritis).

---

### Task 8: Build Pipeline Dual Output (`portable` & `installer`), Dokumentasi & Verifikasi End-to-End

**Files:**
- Create: `build-windows.ps1`
- Modify: `README.md`
- Output (generated): `dist-windows/portable/DatDetDot.exe`
- Output (generated): `dist-windows/installer/DatDetDot-Setup.exe`

**Interfaces:**
- Consumes: `src-tauri/` + `ui/` + `package.json`
- Produces:
  - `dist-windows/portable/DatDetDot.exe`
  - `dist-windows/installer/DatDetDot-Setup.exe`

- [ ] **Step 1: Buat `build-windows.ps1` dan perbarui `README.md`**
  - `build-windows.ps1`:
    1. Menjalankan `cargo test --manifest-path src-tauri/Cargo.toml` (gagal cepat bila test gagal).
    2. Menjalankan `npx tauri build --bundles nsis`.
    3. Membuat ulang folder terpisah `dist-windows/portable/` dan `dist-windows/installer/`.
    4. Menyalin `src-tauri/target/release/datdetdot.exe` → `dist-windows/portable/DatDetDot.exe`.
    5. Menyalin `src-tauri/target/release/bundle/nsis/*-setup.exe` → `dist-windows/installer/DatDetDot-Setup.exe`.
    6. Menampilkan ukuran kedua file dalam MB dan lokasi lengkapnya.
  - Perbarui `README.md`: struktur proyek baru, fitur software Windows, lokasi output `portable/` vs `installer/`, dan cara build ulang (`.\build-windows.ps1`).

- [ ] **Step 2: Jalankan build penuh Windows (`build-windows.ps1`)**
  - Run: `powershell -ExecutionPolicy Bypass -File .\build-windows.ps1`
  - Expected: Exit 0, kedua file `dist-windows/portable/DatDetDot.exe` dan `dist-windows/installer/DatDetDot-Setup.exe` tercipta.

- [ ] **Step 3: Verifikasi End-to-End Portable Standalone & Installer**
  - Salin `dist-windows/portable/DatDetDot.exe` sendirian ke folder temp kosong (tanpa file/folder lain di sekitarnya), jalankan sebentar dan cek prosesnya hidup tanpa crash/missing DLL (lalu tutup bersih).
  - Verifikasi kedua file di `dist-windows/portable/` dan `dist-windows/installer/` memiliki ukuran wajar (~8–25 MB) dan folder terpisah jelas.
  - Verifikasi `cargo test --manifest-path src-tauri/Cargo.toml` seluruhnya hijau.
