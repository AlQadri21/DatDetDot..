use crate::dates::{DateRowResult, DateStatus};
use crate::imaging::convert_to_jpeg_bytes;
use crate::photos::{base_name, ext_of, strip_windows_verbatim};
use crate::state::{MatchEntry, MatchKind, PhotoEntry, PlaceholderState};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const BUILTIN_PH_NAME: &str = "foto-kosong.jpg";
pub const BUILTIN_PH_BYTES: &[u8] = include_bytes!("../assets/foto-kosong.jpg");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    pub mode: String, // "abs" | "rel" | "name"
    pub sep: String,  // "\\" | "/"
    pub fmt: String,  // "txt" | "csv"
    pub prefix: String,
    pub img_col: String,
    pub out_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreview {
    pub img_col: String,
    pub samples: Vec<String>,
    pub ph_path_preview: String,
    pub warnings: Vec<String>,
}

pub fn encode_utf16le_bom(text: &str) -> Vec<u8> {
    let mut buf = Vec::with_capacity(2 + text.len() * 2);
    buf.push(0xFF);
    buf.push(0xFE);
    for unit in text.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn short_hash4(s: &str) -> String {
    let mut h: u32 = 0x811C_9DC5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{:04x}", h & 0xFFFF)
}

pub fn safe_file_name(s: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    let mut prev_dash = false;
    for ch in s.chars() {
        let invalid = matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            || (ch as u32) < 0x20;
        if invalid {
            if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
                prev_space = false;
            }
        } else if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
                prev_dash = false;
            }
        } else {
            out.push(ch);
            prev_space = false;
            prev_dash = false;
        }
    }
    let trimmed = out.trim_matches(|c: char| c.is_whitespace() || c == '.' || c == '-');
    let total_chars = trimmed.chars().count();
    let final_owned: String = if total_chars > max_len && max_len >= 8 {
        let head: String = trimmed.chars().take(max_len - 5).collect();
        let head_clean = head.trim_matches(|c: char| c.is_whitespace() || c == '.' || c == '-');
        format!("{}-{}", head_clean, short_hash4(trimmed))
    } else {
        let truncated: String = trimmed.chars().take(max_len).collect();
        truncated
            .trim_matches(|c: char| c.is_whitespace() || c == '.' || c == '-')
            .to_string()
    };
    if final_owned.is_empty() {
        "data-merge-indesign".to_string()
    } else if is_windows_reserved_name(&final_owned) {
        format!("_{}", final_owned)
    } else {
        final_owned
    }
}

fn needs_jpg_conversion(ext: &str) -> bool {
    matches!(ext.to_lowercase().as_str(), "webp" | "bmp" | "gif" | "jfif")
}

pub fn sanitize_zip_photo_name(index: usize, base: &str, ext: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in base.nfd() {
        let cp = ch as u32;
        if (0x0300..=0x036F).contains(&cp) {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 36 {
            break;
        }
    }
    let clean_slug = slug.trim_matches('-');
    let stem = if clean_slug.is_empty() { "foto" } else { clean_slug };
    let clean_ext = if needs_jpg_conversion(ext) || ext.is_empty() {
        "jpg".to_string()
    } else {
        ext.to_lowercase()
    };
    format!("{:03}_{}.{}", index, stem, clean_ext)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoMergeResult {
    pub merge_path: String,
    pub out_dir: String,
    pub notes: Vec<String>,
}

fn is_ignored(matches: &[MatchEntry], ri: usize) -> bool {
    matches.get(ri).and_then(|m| m.kind) == Some(MatchKind::Ignored)
}

pub fn resolve_img_col(headers: &[String], raw: &str) -> String {
    let trimmed = raw.trim();
    let mut col = if trimmed.is_empty() || trimmed == "@" {
        "@Foto".to_string()
    } else if trimmed.starts_with('@') {
        trimmed.to_string()
    } else {
        format!("@{}", trimmed)
    };
    while headers.iter().any(|h| h.eq_ignore_ascii_case(&col)) {
        col.push('2');
    }
    col
}

fn clean_cell(v: &str, is_csv: bool) -> String {
    let mut cleaned = String::with_capacity(v.len());
    let mut prev_ws_ctrl = false;
    for ch in v.chars() {
        if matches!(ch, '\t' | '\r' | '\n') {
            if !prev_ws_ctrl {
                cleaned.push(' ');
                prev_ws_ctrl = true;
            }
        } else {
            cleaned.push(ch);
            prev_ws_ctrl = false;
        }
    }
    if (is_csv && (cleaned.contains(',') || cleaned.contains('"')))
        || (!is_csv && cleaned.starts_with('"'))
    {
        format!("\"{}\"", cleaned.replace('"', "\"\""))
    } else {
        cleaned
    }
}

fn normalize_sep<'a>(sep: &'a str) -> &'a str {
    if sep == "/" {
        "/"
    } else {
        "\\"
    }
}

fn resolve_matched_photo_path(p: &PhotoEntry, opts: &ExportOptions) -> String {
    let sep = normalize_sep(&opts.sep);
    match opts.mode.as_str() {
        "name" => p.file_name.clone(),
        "rel" => p.rel.replace('/', sep),
        _ => {
            // Default: "abs"
            let prefix = opts.prefix.trim();
            if !prefix.is_empty() {
                let rest = match p.rel.find('/') {
                    Some(idx) => &p.rel[idx + 1..],
                    None => p.rel.as_str(),
                };
                let pfx = prefix.trim_end_matches(|c| c == '\\' || c == '/');
                format!("{}{}{}", pfx, sep, rest.replace('/', sep))
            } else if sep == "/" {
                p.full_path.replace('\\', "/")
            } else {
                p.full_path.clone()
            }
        }
    }
}

fn resolve_placeholder_path(
    ph: &PlaceholderState,
    opts: &ExportOptions,
    save_dir: Option<&Path>,
) -> Option<String> {
    if !ph.enabled {
        return None;
    }
    let sep = normalize_sep(&opts.sep);
    let (is_builtin, ph_name, custom_full_path) = if ph.source == "upload" {
        let up = ph.upload.as_ref()?;
        (false, up.name.as_str(), Some(up.full_path.as_str()))
    } else {
        (true, BUILTIN_PH_NAME, None)
    };

    match opts.mode.as_str() {
        "name" | "rel" => Some(ph_name.to_string()),
        _ => {
            // "abs"
            let prefix = opts.prefix.trim();
            if !prefix.is_empty() {
                let pfx = prefix.trim_end_matches(|c| c == '\\' || c == '/');
                Some(format!("{}{}{}", pfx, sep, ph_name))
            } else if !is_builtin {
                let full = custom_full_path.unwrap_or(ph_name);
                if sep == "/" {
                    Some(full.replace('\\', "/"))
                } else {
                    Some(full.to_string())
                }
            } else if let Some(dir) = save_dir {
                let full = strip_windows_verbatim(&dir.join(BUILTIN_PH_NAME));
                if sep == "/" {
                    Some(full.replace('\\', "/"))
                } else {
                    Some(full)
                }
            } else {
                Some(format!("<folder simpan>{}{}", sep, BUILTIN_PH_NAME))
            }
        }
    }
}

pub fn preview_export(
    headers: &[String],
    rows: &[Vec<String>],
    matches: &[MatchEntry],
    photos: &[PhotoEntry],
    ph: &PlaceholderState,
    opts: &ExportOptions,
) -> ExportPreview {
    let img_col = resolve_img_col(headers, &opts.img_col);
    let by_id: HashMap<u32, &PhotoEntry> = photos.iter().map(|p| (p.id, p)).collect();
    let ph_preview = resolve_placeholder_path(ph, opts, None)
        .unwrap_or_else(|| "(belum dipilih)".to_string());

    let mut samples = Vec::new();
    let mut webp_used = 0usize;
    let mut empty_rows = 0usize;

    for (ri, _) in rows.iter().enumerate() {
        if is_ignored(matches, ri) {
            continue;
        }
        let m = matches.get(ri);
        let p = m.and_then(|x| x.photo_id).and_then(|id| by_id.get(&id).copied());
        if let Some(photo) = p {
            if needs_jpg_conversion(&photo.ext) {
                webp_used += 1;
            }
            if samples.len() < 3 {
                samples.push(resolve_matched_photo_path(photo, opts));
            }
        } else if let Some(ref ph_val) = resolve_placeholder_path(ph, opts, None) {
            if samples.len() < 3 {
                samples.push(ph_val.clone());
            }
        } else {
            empty_rows += 1;
        }
    }

    let mut warnings = Vec::new();
    if webp_used > 0 {
        warnings.push(format!(
            "Ada {} foto berformat WEBP/JFIF/BMP/GIF. InDesign versi lama bisa menolaknya — gunakan paket ZIP agar otomatis dikonversi ke JPG.",
            webp_used
        ));
    }
    if empty_rows > 0 && !ph.enabled {
        warnings.push(format!(
            "{} baris belum punya foto (kolom {} kosong). Aktifkan foto pengganti jika tidak ingin frame kosong.",
            empty_rows, img_col
        ));
    }

    ExportPreview {
        img_col,
        samples,
        ph_path_preview: ph_preview,
        warnings,
    }
}

pub fn write_data_merge_to_disk(
    dest_path: &Path,
    headers: &[String],
    rows: &[Vec<String>],
    matches: &[MatchEntry],
    photos: &[PhotoEntry],
    ph: &PlaceholderState,
    opts: &ExportOptions,
) -> Result<Vec<String>, String> {
    let save_dir = dest_path
        .parent()
        .ok_or_else(|| "Folder tujuan simpan tidak valid.".to_string())?;
    let by_id: HashMap<u32, &PhotoEntry> = photos.iter().map(|p| (p.id, p)).collect();
    let is_csv = opts.fmt == "csv";
    let delim = if is_csv { "," } else { "\t" };
    let img_col = resolve_img_col(headers, &opts.img_col);

    let need_ph = ph.enabled
        && rows.iter().enumerate().any(|(ri, _)| {
            !is_ignored(matches, ri) && matches.get(ri).and_then(|m| m.photo_id).is_none()
        });

    let ph_path_str = resolve_placeholder_path(ph, opts, Some(save_dir));
    let mut notes = Vec::new();

    // Auto-extract/copy placeholder beside saved .txt when needed by the path matrix
    if need_ph && ph_path_str.is_some() {
        let prefix_override = opts.mode == "abs" && !opts.prefix.trim().is_empty();
        if !prefix_override {
            if ph.source != "upload" {
                // Builtin placeholder: auto-extract once; skip rewrite if identical bytes already exist
                // (avoids 1.58 MB rewrite on every click & avoids failing when InDesign previews the file).
                let target = save_dir.join(BUILTIN_PH_NAME);
                let already_same = fs::metadata(&target)
                    .map(|m| m.is_file() && m.len() == BUILTIN_PH_BYTES.len() as u64)
                    .unwrap_or(false)
                    && fs::read(&target).ok().as_deref() == Some(BUILTIN_PH_BYTES);
                if already_same {
                    notes.push(format!("{} sudah tersedia di folder hasil.", BUILTIN_PH_NAME));
                } else {
                    fs::write(&target, BUILTIN_PH_BYTES)
                        .map_err(|e| format!("Gagal menyalin template foto pengganti: {}", e))?;
                    notes.push(format!("Template {} ikut disimpan di sebelah file hasil.", BUILTIN_PH_NAME));
                }
            } else if matches!(opts.mode.as_str(), "rel" | "name") {
                if let Some(up) = &ph.upload {
                    let src = Path::new(&up.full_path);
                    let target = save_dir.join(&up.name);
                    let same_file = fs::canonicalize(src)
                        .ok()
                        .zip(fs::canonicalize(&target).ok())
                        .map(|(a, b)| a == b)
                        .unwrap_or(false);
                    if !same_file {
                        fs::copy(src, &target).map_err(|e| {
                            format!("Gagal menyalin gambar pengganti '{}': {}", up.name, e)
                        })?;
                        notes.push(format!("Salinan {} ikut disimpan di sebelah file hasil.", up.name));
                    }
                }
            }
        }
    }

    let mut lines = Vec::with_capacity(rows.len() + 1);
    let mut hdr_cells: Vec<String> = headers.iter().map(|h| clean_cell(h, is_csv)).collect();
    hdr_cells.push(clean_cell(&img_col, is_csv));
    lines.push(hdr_cells.join(delim));

    for (ri, row) in rows.iter().enumerate() {
        if is_ignored(matches, ri) {
            continue;
        }
        let mut cells: Vec<String> = row.iter().map(|c| clean_cell(c, is_csv)).collect();
        while cells.len() < headers.len() {
            cells.push(String::new());
        }
        let m = matches.get(ri);
        let p = m.and_then(|x| x.photo_id).and_then(|id| by_id.get(&id).copied());
        let foto_val = if let Some(photo) = p {
            resolve_matched_photo_path(photo, opts)
        } else {
            ph_path_str.clone().unwrap_or_default()
        };
        cells.push(clean_cell(&foto_val, is_csv));
        lines.push(cells.join(delim));
    }

    let full_text = lines.join("\r\n");
    let encoded = encode_utf16le_bom(&full_text);

    // Atomic-safe write: write to temp sibling then rename so a crash or disk-full
    // never leaves a half-written 0-byte _merge.txt.
    let map_write_err = |e: io::Error| {
        let raw_os = e.raw_os_error();
        if e.kind() == io::ErrorKind::PermissionDenied || matches!(raw_os, Some(32) | Some(33)) {
            "File hasil tidak bisa ditulis (sedang terbuka di Excel/InDesign?). Tutup dulu file itu, lalu klik Proses ulang."
                .to_string()
        } else {
            format!("Gagal menyimpan file Data Merge: {}", e)
        }
    };
    let tmp_name = format!(
        ".{}.tmp",
        dest_path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "merge".to_string())
    );
    let tmp_path = save_dir.join(tmp_name);
    if fs::write(&tmp_path, &encoded).is_ok() {
        match fs::rename(&tmp_path, dest_path) {
            Ok(()) => {}
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                let raw_os = e.raw_os_error();
                if e.kind() == io::ErrorKind::PermissionDenied
                    || matches!(raw_os, Some(32) | Some(33))
                {
                    return Err(map_write_err(e));
                }
                fs::write(dest_path, &encoded).map_err(map_write_err)?;
            }
        }
    } else {
        let _ = fs::remove_file(&tmp_path);
        fs::write(dest_path, &encoded).map_err(map_write_err)?;
    }

    Ok(notes)
}

pub fn auto_write_merge_file(
    excel_file_path: &Path,
    excel_base: &str,
    active_sheet: &str,
    sheet_count: usize,
    headers: &[String],
    rows: &[Vec<String>],
    matches: &[MatchEntry],
    photos: &[PhotoEntry],
    ph: &PlaceholderState,
    img_col: &str,
) -> Result<AutoMergeResult, String> {
    let excel_dir = excel_file_path
        .parent()
        .ok_or_else(|| "Folder file data tidak valid.".to_string())?;
    let out_dir = excel_dir.join("hasil_merge");
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Gagal membuat folder hasil_merge: {}", e))?;

    let stem = if sheet_count > 1 && !active_sheet.trim().is_empty() {
        format!(
            "{} - {}",
            safe_file_name(excel_base, 48),
            safe_file_name(active_sheet, 40)
        )
    } else {
        safe_file_name(excel_base, 72)
    };
    let dest = out_dir.join(format!("{}_merge.txt", stem));
    let opts = ExportOptions {
        mode: "abs".to_string(),
        sep: "\\".to_string(),
        fmt: "txt".to_string(),
        prefix: String::new(),
        img_col: img_col.to_string(),
        out_name: stem,
    };
    let notes = write_data_merge_to_disk(&dest, headers, rows, matches, photos, ph, &opts)?;
    Ok(AutoMergeResult {
        merge_path: strip_windows_verbatim(&dest),
        out_dir: strip_windows_verbatim(&out_dir),
        notes,
    })
}

pub fn open_path_in_explorer(merge_path: &str, out_dir: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if !merge_path.is_empty() && Path::new(merge_path).is_file() {
            let safe = merge_path.replace('"', "");
            std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", safe))
                .spawn()
                .map_err(|e| format!("Gagal membuka Windows Explorer: {}", e))?;
            return Ok(());
        }
        if !out_dir.is_empty() && Path::new(out_dir).is_dir() {
            std::process::Command::new("explorer.exe")
                .arg(out_dir)
                .spawn()
                .map_err(|e| format!("Gagal membuka folder hasil: {}", e))?;
            return Ok(());
        }
        Err("Belum ada file hasil yang tersimpan.".to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (merge_path, out_dir);
        Err("Fitur buka folder Explorer khusus untuk Windows.".to_string())
    }
}

pub fn write_streaming_zip_to_disk<F>(
    dest_zip: &Path,
    headers: &[String],
    rows: &[Vec<String>],
    matches: &[MatchEntry],
    photos: &[PhotoEntry],
    ph: &PlaceholderState,
    opts: &ExportOptions,
    on_progress: F,
) -> Result<usize, String>
where
    F: Fn(usize, usize),
{
    let by_id: HashMap<u32, &PhotoEntry> = photos.iter().map(|p| (p.id, p)).collect();
    let is_csv = opts.fmt == "csv";
    let delim = if is_csv { "," } else { "\t" };
    let fmt_ext = if is_csv { "csv" } else { "txt" };
    let img_col = resolve_img_col(headers, &opts.img_col);

    let pkg_dir = safe_file_name(&opts.out_name, 42);
    let txt_base = safe_file_name(&opts.out_name, 52);

    // Collect unique matched photos in row order and assign collision-free flat ASCII names
    let mut photo_zip_names: HashMap<u32, String> = HashMap::new();
    let mut used_names: HashSet<String> = HashSet::new();
    let mut ordered_photos: Vec<(&PhotoEntry, String)> = Vec::new();
    let mut seq = 0usize;

    for (ri, _) in rows.iter().enumerate() {
        if is_ignored(matches, ri) {
            continue;
        }
        if let Some(pid) = matches.get(ri).and_then(|m| m.photo_id) {
            if photo_zip_names.contains_key(&pid) {
                continue;
            }
            if let Some(&photo) = by_id.get(&pid) {
                seq += 1;
                let mut zname = sanitize_zip_photo_name(seq, &photo.base, &photo.ext);
                while !used_names.insert(zname.to_lowercase()) {
                    seq += 1;
                    zname = sanitize_zip_photo_name(seq, &photo.base, &photo.ext);
                }
                photo_zip_names.insert(pid, zname.clone());
                ordered_photos.push((photo, zname));
            }
        }
    }

    let need_ph = ph.enabled
        && rows.iter().enumerate().any(|(ri, _)| {
            !is_ignored(matches, ri) && matches.get(ri).and_then(|m| m.photo_id).is_none()
        });

    let ph_zip_name: Option<String> = if need_ph {
        if ph.source == "upload" {
            ph.upload.as_ref().map(|up| {
                let mut zname = sanitize_zip_photo_name(0, &base_name(&up.name), &ext_of(&up.name));
                while !used_names.insert(zname.to_lowercase()) {
                    seq += 1;
                    zname = sanitize_zip_photo_name(seq, &base_name(&up.name), &ext_of(&up.name));
                }
                zname
            })
        } else {
            let mut zname = BUILTIN_PH_NAME.to_string();
            while !used_names.insert(zname.to_lowercase()) {
                seq += 1;
                zname = format!("foto-kosong-{}.jpg", seq);
            }
            Some(zname)
        }
    } else {
        None
    };

    // Build Data Merge file with flat same-folder filenames (zero path separators!)
    let mut lines = Vec::with_capacity(rows.len() + 1);
    let mut hdr_cells: Vec<String> = headers.iter().map(|h| clean_cell(h, is_csv)).collect();
    hdr_cells.push(clean_cell(&img_col, is_csv));
    lines.push(hdr_cells.join(delim));

    for (ri, row) in rows.iter().enumerate() {
        if is_ignored(matches, ri) {
            continue;
        }
        let mut cells: Vec<String> = row.iter().map(|c| clean_cell(c, is_csv)).collect();
        while cells.len() < headers.len() {
            cells.push(String::new());
        }
        let foto_val = if let Some(pid) = matches.get(ri).and_then(|m| m.photo_id) {
            photo_zip_names.get(&pid).cloned().unwrap_or_default()
        } else {
            ph_zip_name.clone().unwrap_or_default()
        };
        cells.push(clean_cell(&foto_val, is_csv));
        lines.push(cells.join(delim));
    }

    let total_items = ordered_photos.len() + usize::from(ph_zip_name.is_some());
    let file = File::create(dest_zip).map_err(|e| format!("Gagal membuat file ZIP: {}", e))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let zip_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    let write_res: Result<usize, String> = (|| {
        // 1. Write Data Merge text file inside <pkg_dir>/
        let txt_entry = format!("{}/{}.{}", pkg_dir, txt_base, fmt_ext);
        zip.start_file(&txt_entry, zip_opts)
            .map_err(|e| format!("Gagal menulis file Data Merge ke ZIP: {}", e))?;
        let encoded = encode_utf16le_bom(&lines.join("\r\n"));
        zip.write_all(&encoded)
            .map_err(|e| format!("Gagal menulis isi Data Merge ke ZIP: {}", e))?;

        // 2. Stream photos one-by-one into <pkg_dir>/ (open/convert BEFORE start_file)
        let mut done = 0usize;
        for (photo, zname) in &ordered_photos {
            let entry_path = format!("{}/{}", pkg_dir, zname);
            let src_path = Path::new(&photo.full_path);
            if needs_jpg_conversion(&photo.ext) {
                let jpg_bytes = convert_to_jpeg_bytes(src_path, 92).map_err(|e| {
                    format!(
                        "Gagal mengonversi '{}' ke JPG untuk ZIP: {}",
                        photo.file_name, e
                    )
                })?;
                zip.start_file(&entry_path, zip_opts)
                    .map_err(|e| format!("Gagal menambahkan '{}' ke ZIP: {}", photo.file_name, e))?;
                zip.write_all(&jpg_bytes)
                    .map_err(|e| format!("Gagal menulis '{}' ke ZIP: {}", zname, e))?;
            } else {
                let mut src = File::open(src_path).map_err(|e| {
                    format!("File foto '{}' tidak bisa dibaca ({}).", photo.full_path, e)
                })?;
                zip.start_file(&entry_path, zip_opts)
                    .map_err(|e| format!("Gagal menambahkan '{}' ke ZIP: {}", photo.file_name, e))?;
                io::copy(&mut src, &mut zip)
                    .map_err(|e| format!("Gagal menyalin '{}' ke ZIP: {}", photo.file_name, e))?;
            }
            done += 1;
            on_progress(done, total_items);
        }

        // 3. Write placeholder into <pkg_dir>/ if used
        if let Some(ref zname) = ph_zip_name {
            let entry_path = format!("{}/{}", pkg_dir, zname);
            if ph.source == "upload" {
                if let Some(up) = &ph.upload {
                    let src_path = Path::new(&up.full_path);
                    let ext = ext_of(&up.name);
                    if needs_jpg_conversion(&ext) {
                        let jpg_bytes = convert_to_jpeg_bytes(src_path, 92)?;
                        zip.start_file(&entry_path, zip_opts)
                            .map_err(|e| format!("Gagal menambahkan foto pengganti ke ZIP: {}", e))?;
                        zip.write_all(&jpg_bytes)
                            .map_err(|e| format!("Gagal menulis foto pengganti ke ZIP: {}", e))?;
                    } else {
                        let mut src = File::open(src_path).map_err(|e| {
                            format!(
                                "File foto pengganti '{}' tidak bisa dibaca ({}).",
                                up.full_path, e
                            )
                        })?;
                        zip.start_file(&entry_path, zip_opts)
                            .map_err(|e| format!("Gagal menambahkan foto pengganti ke ZIP: {}", e))?;
                        io::copy(&mut src, &mut zip)
                            .map_err(|e| format!("Gagal menyalin foto pengganti ke ZIP: {}", e))?;
                    }
                }
            } else {
                zip.start_file(&entry_path, zip_opts)
                    .map_err(|e| format!("Gagal menambahkan foto pengganti ke ZIP: {}", e))?;
                zip.write_all(BUILTIN_PH_BYTES)
                    .map_err(|e| format!("Gagal menulis template ke ZIP: {}", e))?;
            }
            done += 1;
            on_progress(done, total_items);
        }

        Ok(done)
    })();

    match write_res {
        Ok(done) => {
            if let Err(e) = zip.finish() {
                let _ = fs::remove_file(dest_zip);
                return Err(format!("Gagal menyelesaikan arsip ZIP: {}", e));
            }
            Ok(done)
        }
        Err(err) => {
            drop(zip);
            let _ = fs::remove_file(dest_zip);
            Err(err)
        }
    }
}

pub fn build_problem_rows_tsv(
    rows: &[Vec<String>],
    name_col: usize,
    matches: &[MatchEntry],
    photos: &[PhotoEntry],
) -> Option<(usize, String)> {
    build_problem_rows_tsv_with_dates(rows, name_col, matches, photos, &[])
}

pub fn build_problem_rows_tsv_with_dates(
    rows: &[Vec<String>],
    name_col: usize,
    matches: &[MatchEntry],
    photos: &[PhotoEntry],
    date_rows: &[DateRowResult],
) -> Option<(usize, String)> {
    fn tsv_cell(v: &str) -> String {
        let mut s: String = v
            .chars()
            .map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c })
            .collect::<String>()
            .trim()
            .to_string();
        if s.starts_with(['=', '+', '-', '@']) {
            s.insert(0, '\'');
        }
        s
    }

    let by_id: HashMap<u32, &PhotoEntry> = photos.iter().map(|p| (p.id, p)).collect();
    let mut belum = Vec::new();
    let mut mirip = Vec::new();
    let mut tgl_cek = Vec::new();
    let mut tanpa_excel = Vec::new();
    let mut used = HashSet::new();

    for (ri, row) in rows.iter().enumerate() {
        if is_ignored(matches, ri) {
            continue;
        }
        let nama = row
            .get(name_col)
            .map(|s| tsv_cell(s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(nama kosong di Excel)".to_string());
        let m = matches.get(ri);
        if let Some(pid) = m.and_then(|x| x.photo_id) {
            used.insert(pid);
            if m.and_then(|x| x.kind) == Some(MatchKind::Similar) {
                let pct = (m.map(|x| x.score).unwrap_or(0.0) * 100.0).round() as i64;
                let fname = by_id.get(&pid).map(|p| tsv_cell(&p.file_name)).unwrap_or_default();
                mirip.push(format!("{}\tMirip {}%, periksa dulu\t{}", nama, pct, fname));
            }
        } else {
            belum.push(format!("{}\tBelum ada foto\t", nama));
        }

        if let Some(dr) = date_rows.get(ri) {
            let issue = match dr.status {
                DateStatus::Curiga => Some("Tanggal curiga tertukar hari/bulan"),
                DateStatus::Ragu => Some("Tanggal meragukan (periksa tahun/format)"),
                DateStatus::Gagal => Some("Tanggal gagal dibaca"),
                _ => None,
            };
            if let Some(msg) = issue {
                tgl_cek.push(format!("{}\t{}: {}\t", nama, msg, tsv_cell(&dr.original)));
            }
        }
    }

    for p in photos {
        if used.contains(&p.id) {
            continue;
        }
        let nama = if !p.base.trim().is_empty() {
            tsv_cell(&p.base)
        } else {
            tsv_cell(&p.file_name)
        };
        tanpa_excel.push(format!(
            "{}\tAda foto, tapi tidak ada di Excel\t{}",
            nama,
            tsv_cell(&p.file_name)
        ));
    }

    let total = belum.len() + mirip.len() + tgl_cek.len() + tanpa_excel.len();
    if total == 0 {
        return None;
    }

    let mut lines = Vec::with_capacity(total + 1);
    lines.push("Nama\tMasalah\tFoto".to_string());
    lines.extend(belum);
    lines.extend(mirip);
    lines.extend(tgl_cek);
    lines.extend(tanpa_excel);
    Some((total, lines.join("\r\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{MatchKind, PlaceholderUpload};
    use image::{ImageFormat, Rgb, RgbImage};
    use std::fs::{self, File};
    use std::io::Read;
    use tempfile::tempdir;
    use zip::ZipArchive;

    fn decode_utf16le_bom(bytes: &[u8]) -> String {
        assert!(bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE);
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }

    fn default_opts() -> ExportOptions {
        ExportOptions {
            mode: "abs".into(),
            sep: "\\".into(),
            fmt: "txt".into(),
            prefix: String::new(),
            img_col: "@Foto".into(),
            out_name: "data-merge-indesign".into(),
        }
    }

    #[test]
    fn test_encode_utf16le_bom_and_auto_at_prefix_and_csv_newline_sanitization() {
        let dir = tempdir().unwrap();
        let dest = dir.path().join("hasil.csv");
        let mut opts = default_opts();
        opts.fmt = "csv".into();
        opts.img_col = "Foto".into(); // missing '@'
        let headers = vec!["Nama".into(), "Motto".into()];
        let rows = vec![vec!["Ahmad, S.Pd".into(), "Baris 1\r\nBaris 2".into()]];
        let photos = vec![PhotoEntry {
            id: 1,
            file_name: "Ahmad.jpg".into(),
            base: "Ahmad".into(),
            rel: "Foto/Ahmad.jpg".into(),
            full_path: r"D:\Foto\Ahmad.jpg".into(),
            norm: "ahmad".into(),
            ext: "jpg".into(),
            size: 10,
            modified: 0,
        }];
        let matches = vec![MatchEntry {
            photo_id: Some(1),
            kind: Some(MatchKind::Exact),
            score: 1.0,
        }];

        write_data_merge_to_disk(
            &dest,
            &headers,
            &rows,
            &matches,
            &photos,
            &PlaceholderState::default(),
            &opts,
        )
        .unwrap();

        let bytes = fs::read(&dest).unwrap();
        assert_eq!(&bytes[0..2], &[0xFF, 0xFE]);
        let text = decode_utf16le_bom(&bytes);
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "Nama,Motto,@Foto");
        assert_eq!(lines[1], "\"Ahmad, S.Pd\",Baris 1 Baris 2,D:\\Foto\\Ahmad.jpg");
    }

    #[test]
    fn test_write_data_merge_abs_mode_auto_extracts_builtin_placeholder_and_uses_real_full_path() {
        let dir = tempdir().unwrap();
        let dest = dir.path().join("hasil.txt");
        let opts = default_opts();
        let headers = vec!["Nama".into()];
        let rows = vec![vec!["Ahmad".into()], vec!["Rizky".into()]];
        let photos = vec![PhotoEntry {
            id: 1,
            file_name: "Ahmad.jpg".into(),
            base: "Ahmad".into(),
            rel: "Foto/Ahmad.jpg".into(),
            full_path: r"D:\Foto\Ahmad.jpg".into(),
            norm: "ahmad".into(),
            ext: "jpg".into(),
            size: 10,
            modified: 0,
        }];
        let matches = vec![
            MatchEntry {
                photo_id: Some(1),
                kind: Some(MatchKind::Exact),
                score: 1.0,
            },
            MatchEntry::default(),
        ];
        let ph = PlaceholderState {
            enabled: true,
            source: "builtin".into(),
            upload: None,
        };

        write_data_merge_to_disk(&dest, &headers, &rows, &matches, &photos, &ph, &opts).unwrap();

        let extracted = dir.path().join(BUILTIN_PH_NAME);
        assert!(
            extracted.is_file(),
            "foto-kosong.jpg must be auto-extracted beside .txt"
        );
        let text = decode_utf16le_bom(&fs::read(&dest).unwrap());
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[1], "Ahmad\tD:\\Foto\\Ahmad.jpg");
        assert!(lines[2].ends_with(&format!("\t{}", extracted.to_string_lossy())));
    }

    #[test]
    fn test_write_data_merge_abs_with_prefix_override_does_not_auto_extract() {
        let dir = tempdir().unwrap();
        let dest = dir.path().join("hasil.txt");
        let mut opts = default_opts();
        opts.prefix = r"E:\Target\".into();
        let headers = vec!["Nama".into()];
        let rows = vec![vec!["Rizky".into()]];
        let matches = vec![MatchEntry::default()];
        let ph = PlaceholderState {
            enabled: true,
            source: "builtin".into(),
            upload: None,
        };

        write_data_merge_to_disk(&dest, &headers, &rows, &matches, &[], &ph, &opts).unwrap();

        assert!(!dir.path().join(BUILTIN_PH_NAME).exists());
        let text = decode_utf16le_bom(&fs::read(&dest).unwrap());
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[1], r"Rizky	E:\Target\foto-kosong.jpg");
    }

    #[test]
    fn test_write_data_merge_rel_mode_auto_copies_placeholder_beside_txt() {
        let dir = tempdir().unwrap();
        let src_dir = dir.path().join("src");
        let out_dir = dir.path().join("out");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&out_dir).unwrap();
        let custom_src = src_dir.join("kosong-custom.jpg");
        fs::write(&custom_src, b"dummy-custom-jpg").unwrap();

        let dest = out_dir.join("hasil.txt");
        let mut opts = default_opts();
        opts.mode = "rel".into();
        let headers = vec!["Nama".into()];
        let rows = vec![vec!["Rizky".into()]];
        let matches = vec![MatchEntry::default()];
        let ph = PlaceholderState {
            enabled: true,
            source: "upload".into(),
            upload: Some(PlaceholderUpload {
                full_path: custom_src.to_string_lossy().into_owned(),
                name: "kosong-custom.jpg".into(),
                width: 100,
                height: 150,
                size_bytes: 16,
                has_thumb: true,
            }),
        };

        write_data_merge_to_disk(&dest, &headers, &rows, &matches, &[], &ph, &opts).unwrap();

        assert!(out_dir.join("kosong-custom.jpg").is_file());
        let text = decode_utf16le_bom(&fs::read(&dest).unwrap());
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[1], "Rizky\tkosong-custom.jpg");
    }

    #[test]
    fn test_streaming_zip_flat_structure_subfolder_collision_webp_conversion_and_zero_missing() {
        let dir = tempdir().unwrap();
        let sub_a = dir.path().join("SubA");
        let sub_b = dir.path().join("SubB");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        let p1_path = sub_a.join("Ahmad #1.jpg");
        let p2_path = sub_b.join("Ahmad #1.jpg");
        let p3_path = dir.path().join("Dewi (Final).webp");

        RgbImage::from_pixel(30, 30, Rgb([255, 0, 0]))
            .save_with_format(&p1_path, ImageFormat::Jpeg)
            .unwrap();
        RgbImage::from_pixel(30, 30, Rgb([0, 255, 0]))
            .save_with_format(&p2_path, ImageFormat::Jpeg)
            .unwrap();
        RgbImage::from_pixel(30, 30, Rgb([0, 0, 255]))
            .save_with_format(&p3_path, ImageFormat::WebP)
            .unwrap();

        let photos = vec![
            PhotoEntry {
                id: 1,
                file_name: "Ahmad #1.jpg".into(),
                base: "Ahmad #1".into(),
                rel: "Foto/SubA/Ahmad #1.jpg".into(),
                full_path: p1_path.to_string_lossy().into_owned(),
                norm: "ahmad 1".into(),
                ext: "jpg".into(),
                size: 100,
                modified: 0,
            },
            PhotoEntry {
                id: 2,
                file_name: "Ahmad #1.jpg".into(),
                base: "Ahmad #1".into(),
                rel: "Foto/SubB/Ahmad #1.jpg".into(),
                full_path: p2_path.to_string_lossy().into_owned(),
                norm: "ahmad 1".into(),
                ext: "jpg".into(),
                size: 100,
                modified: 0,
            },
            PhotoEntry {
                id: 3,
                file_name: "Dewi (Final).webp".into(),
                base: "Dewi (Final)".into(),
                rel: "Foto/Dewi (Final).webp".into(),
                full_path: p3_path.to_string_lossy().into_owned(),
                norm: "dewi final".into(),
                ext: "webp".into(),
                size: 100,
                modified: 0,
            },
        ];

        let headers = vec!["Nama".into()];
        let rows = vec![
            vec!["Ahmad A".into()],
            vec!["Ahmad B".into()],
            vec!["Dewi".into()],
            vec!["Rizky".into()],
        ];
        let matches = vec![
            MatchEntry {
                photo_id: Some(1),
                kind: Some(MatchKind::Exact),
                score: 1.0,
            },
            MatchEntry {
                photo_id: Some(2),
                kind: Some(MatchKind::Manual),
                score: 0.0,
            },
            MatchEntry {
                photo_id: Some(3),
                kind: Some(MatchKind::Exact),
                score: 1.0,
            },
            MatchEntry::default(),
        ];
        let ph = PlaceholderState {
            enabled: true,
            source: "builtin".into(),
            upload: None,
        };
        let mut opts = default_opts();
        opts.out_name =
            "Untitled spreadsheet - 9 Fatimah az-Zahrah - Sheet1 - sangat panjang sekali nama filenya"
                .into();

        let dest_zip = dir.path().join("paket.zip");
        write_streaming_zip_to_disk(
            &dest_zip,
            &headers,
            &rows,
            &matches,
            &photos,
            &ph,
            &opts,
            |_, _| {},
        )
        .unwrap();

        let mut archive = ZipArchive::new(File::open(&dest_zip).unwrap()).unwrap();
        let mut names = Vec::new();
        let mut txt_name = String::new();
        for i in 0..archive.len() {
            let f = archive.by_index(i).unwrap();
            let nm = f.name().to_string();
            let slashes = nm.matches('/').count();
            assert_eq!(
                slashes, 1,
                "expected flat single-folder zip entry, got: {}",
                nm
            );
            if nm.ends_with(".txt") {
                txt_name = nm.clone();
            }
            names.push(nm);
        }
        assert!(!txt_name.is_empty());
        let pkg_prefix = txt_name.split('/').next().unwrap().to_string();

        let mut txt_bytes = Vec::new();
        archive
            .by_name(&txt_name)
            .unwrap()
            .read_to_end(&mut txt_bytes)
            .unwrap();
        let txt = decode_utf16le_bom(&txt_bytes);
        let lines: Vec<&str> = txt.split("\r\n").collect();
        assert_eq!(lines.len(), 5);

        let mut foto_vals = Vec::new();
        for line in &lines[1..] {
            let cols: Vec<&str> = line.split('\t').collect();
            let fv = cols[1];
            assert!(
                !fv.contains('\\') && !fv.contains('/'),
                "zip @Foto must have no separators: {}",
                fv
            );
            let full_zip_entry = format!("{}/{}", pkg_prefix, fv);
            assert!(
                names.contains(&full_zip_entry),
                "referenced image {} missing from zip entries {:?}",
                full_zip_entry,
                names
            );
            foto_vals.push(fv.to_string());
        }
        assert_ne!(foto_vals[0], foto_vals[1]);
        assert!(foto_vals[2].ends_with(".jpg"));
        let mut dewi_bytes = Vec::new();
        archive
            .by_name(&format!("{}/{}", pkg_prefix, foto_vals[2]))
            .unwrap()
            .read_to_end(&mut dewi_bytes)
            .unwrap();
        assert_eq!(&dewi_bytes[0..2], &[0xFF, 0xD8]);
    }

    #[test]
    fn test_problem_rows_tsv_guards_formula_injection() {
        let rows = vec![vec!["=SUM(A1)".into()]];
        let matches = vec![MatchEntry::default()];
        let (count, tsv) = build_problem_rows_tsv(&rows, 0, &matches, &[]).unwrap();
        assert_eq!(count, 1);
        assert!(tsv.contains("'=SUM(A1)\tBelum ada foto\t"));
    }

    #[test]
    fn test_streaming_zip_returns_clean_error_when_photo_missing_on_disk() {
        let dir = tempdir().unwrap();
        let photos = vec![PhotoEntry {
            id: 1,
            file_name: "Hilang.jpg".into(),
            base: "Hilang".into(),
            rel: "Foto/Hilang.jpg".into(),
            full_path: dir.path().join("tidak-ada.jpg").to_string_lossy().into_owned(),
            norm: "hilang".into(),
            ext: "jpg".into(),
            size: 10,
            modified: 0,
        }];
        let headers = vec!["Nama".into()];
        let rows = vec![vec!["Hilang".into()]];
        let matches = vec![MatchEntry {
            photo_id: Some(1),
            kind: Some(MatchKind::Exact),
            score: 1.0,
        }];
        let dest_zip = dir.path().join("err.zip");
        let res = write_streaming_zip_to_disk(
            &dest_zip,
            &headers,
            &rows,
            &matches,
            &photos,
            &PlaceholderState::default(),
            &default_opts(),
            |_, _| {},
        );
        assert!(res.is_err());
        assert!(!dest_zip.exists(), "partial corrupt zip must be removed on error");
    }

    #[test]
    fn test_streaming_zip_corrupt_webp_cleans_up_partial_file() {
        let dir = tempdir().unwrap();
        let bad_webp = dir.path().join("rusak.webp");
        fs::write(&bad_webp, b"").unwrap();
        let photos = vec![PhotoEntry {
            id: 1,
            file_name: "rusak.webp".into(),
            base: "rusak".into(),
            rel: "Foto/rusak.webp".into(),
            full_path: bad_webp.to_string_lossy().into_owned(),
            norm: "rusak".into(),
            ext: "webp".into(),
            size: 0,
            modified: 0,
        }];
        let headers = vec!["Nama".into()];
        let rows = vec![vec!["Rusak".into()]];
        let matches = vec![MatchEntry {
            photo_id: Some(1),
            kind: Some(MatchKind::Exact),
            score: 1.0,
        }];
        let dest_zip = dir.path().join("bad-webp.zip");
        let res = write_streaming_zip_to_disk(
            &dest_zip,
            &headers,
            &rows,
            &matches,
            &photos,
            &PlaceholderState::default(),
            &default_opts(),
            |_, _| {},
        );
        assert!(res.is_err());
        assert!(!dest_zip.exists(), "partial corrupt zip must be removed when webp fails");
    }

    #[test]
    fn test_auto_write_merge_creates_hasil_merge_and_skips_ignored_rows() {
        let dir = tempdir().unwrap();
        let excel_path = dir.path().join("Kelas 9A.xlsx");
        fs::write(&excel_path, b"dummy").unwrap();

        let headers = vec!["No".into(), "Nama".into(), "Tanggal Lahir".into()];
        let rows = vec![
            vec!["1".into(), "Ahmad".into(), "21 Agustus 2008".into()],
            vec!["".into(), "Catatan: tidak termasuk alumni".into(), "".into()],
            vec!["2".into(), "Rizky".into(), "12 Maret 2008".into()],
        ];
        let photos = vec![PhotoEntry {
            id: 1,
            file_name: "Ahmad.jpg".into(),
            base: "Ahmad".into(),
            rel: "Foto/Ahmad.jpg".into(),
            full_path: r"D:\Foto\Ahmad.jpg".into(),
            norm: "ahmad".into(),
            ext: "jpg".into(),
            size: 10,
            modified: 0,
        }];
        let matches = vec![
            MatchEntry {
                photo_id: Some(1),
                kind: Some(MatchKind::Exact),
                score: 1.0,
            },
            MatchEntry {
                photo_id: None,
                kind: Some(MatchKind::Ignored),
                score: 0.0,
            },
            MatchEntry::default(),
        ];
        let ph = PlaceholderState {
            enabled: true,
            source: "builtin".into(),
            upload: None,
        };

        let res = auto_write_merge_file(
            &excel_path,
            "Kelas 9A",
            "Sheet1",
            1,
            &headers,
            &rows,
            &matches,
            &photos,
            &ph,
            "@",
        )
        .unwrap();

        let merge_path = Path::new(&res.merge_path);
        assert!(merge_path.is_file());
        assert!(res.out_dir.ends_with("hasil_merge"));
        assert!(res.merge_path.ends_with("Kelas 9A_merge.txt"));
        assert!(Path::new(&res.out_dir).join(BUILTIN_PH_NAME).is_file());

        let text = decode_utf16le_bom(&fs::read(merge_path).unwrap());
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines.len(), 3, "header + 2 active rows (ignored row skipped)");
        assert_eq!(lines[0], "No\tNama\tTanggal Lahir\t@Foto");
        assert_eq!(lines[1], "1\tAhmad\t21 Agustus 2008\tD:\\Foto\\Ahmad.jpg");
        assert!(lines[2].starts_with("2\tRizky\t12 Maret 2008\t"));
        assert!(lines[2].ends_with(BUILTIN_PH_NAME));

        // Ignored row must also be omitted from problem TSV
        let (cnt, tsv) = build_problem_rows_tsv(&rows, 1, &matches, &photos).unwrap();
        assert_eq!(cnt, 1);
        assert!(!tsv.contains("Catatan"));
    }

    #[test]
    fn test_streaming_zip_skips_ignored_rows() {
        let dir = tempdir().unwrap();
        let p1 = dir.path().join("Ahmad.jpg");
        RgbImage::from_pixel(20, 20, Rgb([200, 10, 10]))
            .save_with_format(&p1, ImageFormat::Jpeg)
            .unwrap();
        let photos = vec![PhotoEntry {
            id: 1,
            file_name: "Ahmad.jpg".into(),
            base: "Ahmad".into(),
            rel: "Foto/Ahmad.jpg".into(),
            full_path: p1.to_string_lossy().into_owned(),
            norm: "ahmad".into(),
            ext: "jpg".into(),
            size: 100,
            modified: 0,
        }];
        let headers = vec!["No".into(), "Nama".into()];
        let rows = vec![
            vec!["1".into(), "Ahmad".into()],
            vec!["".into(), "Total: 1 siswa".into()],
        ];
        let matches = vec![
            MatchEntry {
                photo_id: Some(1),
                kind: Some(MatchKind::Exact),
                score: 1.0,
            },
            MatchEntry {
                photo_id: None,
                kind: Some(MatchKind::Ignored),
                score: 0.0,
            },
        ];
        let dest_zip = dir.path().join("skip-ignored.zip");
        write_streaming_zip_to_disk(
            &dest_zip,
            &headers,
            &rows,
            &matches,
            &photos,
            &PlaceholderState {
                enabled: true,
                source: "builtin".into(),
                upload: None,
            },
            &default_opts(),
            |_, _| {},
        )
        .unwrap();

        let mut archive = ZipArchive::new(File::open(&dest_zip).unwrap()).unwrap();
        // Should contain only txt + Ahmad photo (no placeholder because ignored row doesn't trigger placeholder)
        assert_eq!(archive.len(), 2);
        let mut txt_name = String::new();
        for i in 0..archive.len() {
            let nm = archive.by_index(i).unwrap().name().to_string();
            if nm.ends_with(".txt") {
                txt_name = nm;
            }
        }
        let mut bytes = Vec::new();
        archive.by_name(&txt_name).unwrap().read_to_end(&mut bytes).unwrap();
        let text = decode_utf16le_bom(&bytes);
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines.len(), 2, "header + 1 active row only");
    }
}
