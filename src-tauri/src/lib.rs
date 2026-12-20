pub mod dates;
pub mod excel;
pub mod exporter;
pub mod imaging;
pub mod matcher;
pub mod photos;
pub mod state;

use dates::{DateCounts, DateStatus, DateTemplateOption};
use exporter::{ExportOptions, ExportPreview, BUILTIN_PH_BYTES, BUILTIN_PH_NAME};
use serde::Serialize;
use state::{
    normalize_name, AppState, CoreData, MatchCounts, MatchEntry, MatchKind, PhotoEntry,
    PlaceholderState, PlaceholderUpload, Suggestion,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchProgressPayload {
    done: usize,
    total: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZipProgressPayload {
    done: usize,
    total: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshotDto {
    pub app_version: String,
    pub rev: u64,
    pub excel_file_name: String,
    pub excel_file_path: String,
    pub excel_base: String,
    pub sheets: Vec<String>,
    pub active_sheet: String,
    pub headers: Vec<String>,
    pub name_col: usize,
    pub date_col: Option<usize>,
    pub date_template: String,
    pub swap_day_month: bool,
    pub total_rows: usize,
    pub photo_count: usize,
    pub photo_root_name: String,
    pub photo_root_path: String,
    pub webp_count: usize,
    pub thumb_gen: u64,
    pub counts: MatchCounts,
    pub todo_rows: usize,
    pub date_counts: DateCounts,
    pub date_suspect_swap: bool,
    pub img_col: String,
    pub merge_path: String,
    pub merge_dir: String,
    pub auto_save_warning: Option<String>,
    pub auto_save_notes: Vec<String>,
    pub match_ms: Option<u64>,
    pub scan_dup_count: usize,
    pub scan_skipped: usize,
    pub ph: PlaceholderState,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PhotoViewDto {
    id: u32,
    file_name: String,
    base: String,
    rel: String,
    full_path: String,
    ext: String,
}

impl From<&PhotoEntry> for PhotoViewDto {
    fn from(p: &PhotoEntry) -> Self {
        Self {
            id: p.id,
            file_name: p.file_name.clone(),
            base: p.base.clone(),
            rel: p.rel.clone(),
            full_path: p.full_path.clone(),
            ext: p.ext.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RowItemDto {
    row_index: usize,
    name: String,
    match_kind: Option<MatchKind>,
    score: f64,
    photo: Option<PhotoViewDto>,
    date_original: String,
    date_formatted: String,
    date_status: DateStatus,
    has_manual_fix: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RowsPageDto {
    total_filtered: usize,
    page: usize,
    pages: usize,
    thumb_gen: u64,
    has_date_col: bool,
    rows: Vec<RowItemDto>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AllDataPageDto {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    total_filtered: usize,
    page: usize,
    pages: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExtraPhotosDto {
    total: usize,
    items: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PickerItemDto {
    id: u32,
    file_name: String,
    rel: String,
    full_path: String,
    used_by_row: Option<usize>,
    is_current: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PickerPageDto {
    total: usize,
    thumb_gen: u64,
    items: Vec<PickerItemDto>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LightboxItemDto {
    row_index: usize,
    name: String,
    photo_id: u32,
    file_name: String,
    rel: String,
    full_path: String,
    kind: MatchKind,
    score: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportDoneDto {
    saved_path: String,
    notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZipDoneDto {
    saved_path: String,
    file_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProblemTsvDto {
    count: usize,
    text: String,
}

fn recompute_dates_in_place(d: &mut CoreData) {
    if let Some(dc) = d.date_col {
        let raw_vals: Vec<String> = d
            .rows
            .iter()
            .map(|r| r.get(dc).cloned().unwrap_or_default())
            .collect();
        let is_xl: Vec<bool> = d
            .row_is_excel_date
            .iter()
            .map(|flags| flags.get(dc).copied().unwrap_or(false))
            .collect();
        let res = dates::process_date_column(
            &raw_vals,
            &is_xl,
            &d.date_template,
            d.swap_day_month,
            &d.manual_date_edits,
        );
        d.date_rows = res.rows;
        d.date_counts = res.counts;
        d.date_suspect_swap = res.suspect_swap;
    } else {
        d.date_rows.clear();
        d.date_counts = DateCounts::default();
        d.date_suspect_swap = false;
    }
}

fn finalize_matches_in_place(d: &mut CoreData, mut matches: Vec<MatchEntry>) {
    // 1. Apply user manual photo overrides
    let manual_edits: Vec<(usize, Option<u32>)> = d
        .manual_photo_edits
        .iter()
        .map(|(&ri, &pid)| (ri, pid))
        .collect();
    for (ri, opt_pid) in manual_edits {
        if ri >= matches.len() {
            continue;
        }
        match opt_pid {
            Some(pid) if d.photo_by_id(pid).is_some() => {
                for (i, m) in matches.iter_mut().enumerate() {
                    if i != ri && m.photo_id == Some(pid) {
                        *m = MatchEntry::default();
                    }
                }
                matches[ri] = MatchEntry {
                    photo_id: Some(pid),
                    kind: Some(MatchKind::Manual),
                    score: 0.0,
                };
            }
            Some(_) => {
                // Stale photo id from previous folder
                d.manual_photo_edits.remove(&ri);
            }
            None => {
                matches[ri] = MatchEntry::default();
            }
        }
    }

    // 2. Mark stray non-student rows (only name cell filled, all other cells empty) as Ignored
    for ri in 0..matches.len() {
        if matches[ri].photo_id.is_none()
            && !d.manual_photo_edits.contains_key(&ri)
            && d.is_ignorable_row(ri)
        {
            matches[ri] = MatchEntry {
                photo_id: None,
                kind: Some(MatchKind::Ignored),
                score: 0.0,
            };
        }
    }

    d.matches = matches;
}

fn auto_save_merge_sync(state: &AppState) -> (Option<String>, Vec<String>) {
    let _save_guard = state.save_lock.lock().unwrap_or_else(|e| e.into_inner());
    let payload = {
        let d = state.read_data();
        if d.excel_file_path.is_empty() || d.rows.is_empty() || d.photos.is_empty() {
            None
        } else {
            Some((
                PathBuf::from(&d.excel_file_path),
                d.excel_base.clone(),
                d.active_sheet.clone(),
                d.sheet_names.len(),
                d.headers.clone(),
                d.effective_rows(),
                d.matches.clone(),
                d.photos.clone(),
                d.ph.clone(),
                d.img_col.clone(),
            ))
        }
    };

    let Some((
        excel_path,
        excel_base,
        active_sheet,
        sheet_count,
        headers,
        rows,
        matches,
        photos,
        ph,
        img_col,
    )) = payload
    else {
        let mut d = state.write_data();
        d.merge_path.clear();
        d.merge_dir.clear();
        d.last_auto_save_warning = None;
        d.last_auto_save_notes.clear();
        return (None, Vec::new());
    };

    match exporter::auto_write_merge_file(
        &excel_path,
        &excel_base,
        &active_sheet,
        sheet_count,
        &headers,
        &rows,
        &matches,
        &photos,
        &ph,
        &img_col,
    ) {
        Ok(res) => {
            let mut d = state.write_data();
            d.merge_path = res.merge_path;
            d.merge_dir = res.out_dir;
            d.last_auto_save_warning = None;
            d.last_auto_save_notes = res.notes.clone();
            (None, res.notes)
        }
        Err(err) => {
            let mut d = state.write_data();
            d.last_auto_save_warning = Some(err.clone());
            d.last_auto_save_notes.clear();
            (Some(err), Vec::new())
        }
    }
}

async fn auto_save_merge_async(state: &Arc<AppState>) -> (Option<String>, Vec<String>) {
    let st = Arc::clone(state);
    tauri::async_runtime::spawn_blocking(move || auto_save_merge_sync(&st))
        .await
        .unwrap_or_else(|e| (Some(format!("Gagal menyimpan hasil otomatis: {}", e)), Vec::new()))
}

fn build_snapshot(
    state: &AppState,
    match_ms: Option<u64>,
    auto_save_warning: Option<String>,
    auto_save_notes: Vec<String>,
    scan_dup_count: usize,
    scan_skipped: usize,
) -> SyncSnapshotDto {
    let rev = state.next_snapshot_rev();
    let d = state.read_data();
    let counts = d.counts();
    let todo_rows = d.todo_count();
    SyncSnapshotDto {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        rev,
        excel_file_name: d.excel_file_name.clone(),
        excel_file_path: d.excel_file_path.clone(),
        excel_base: d.excel_base.clone(),
        sheets: d.sheet_names.clone(),
        active_sheet: d.active_sheet.clone(),
        headers: d.headers.clone(),
        name_col: d.name_col,
        date_col: d.date_col,
        date_template: d.date_template.clone(),
        swap_day_month: d.swap_day_month,
        total_rows: d.rows.len(),
        photo_count: d.photos.len(),
        photo_root_name: d.photo_root_name.clone(),
        photo_root_path: d.photo_root_path.clone(),
        webp_count: d.webp_count,
        thumb_gen: state.current_thumb_gen(),
        counts,
        todo_rows,
        date_counts: d.date_counts.clone(),
        date_suspect_swap: d.date_suspect_swap,
        img_col: d.img_col.clone(),
        merge_path: d.merge_path.clone(),
        merge_dir: d.merge_dir.clone(),
        auto_save_warning,
        auto_save_notes,
        match_ms,
        scan_dup_count,
        scan_skipped,
        ph: d.ph.clone(),
    }
}

async fn run_matching_and_auto_save(
    app: &AppHandle,
    state: &Arc<AppState>,
    scan_dup_count: usize,
    scan_skipped: usize,
) -> SyncSnapshotDto {
    let run_id = state.next_run_id();
    let (row_norms, photos) = {
        let mut d = state.write_data();
        recompute_dates_in_place(&mut d);
        (d.row_norm.clone(), d.photos.clone())
    };

    let match_ms = if row_norms.is_empty() || photos.is_empty() {
        let mut d = state.write_data();
        if state.current_run_id() == run_id {
            let empty = vec![MatchEntry::default(); d.rows.len()];
            finalize_matches_in_place(&mut d, empty);
        }
        None
    } else {
        let app_clone = app.clone();
        let t0 = Instant::now();
        let matches = tauri::async_runtime::spawn_blocking(move || {
            matcher::run_matching(&row_norms, &photos, |done, total| {
                let _ = app_clone.emit("match-progress", MatchProgressPayload { done, total });
            })
        })
        .await
        .unwrap_or_default();
        let elapsed_ms = t0.elapsed().as_millis() as u64;

        let mut d = state.write_data();
        if state.current_run_id() == run_id && d.rows.len() == matches.len() {
            finalize_matches_in_place(&mut d, matches);
        }
        if d.rows.len() > 250 {
            Some(elapsed_ms)
        } else {
            None
        }
    };

    let (warn, notes) = if state.current_run_id() == run_id {
        auto_save_merge_async(state).await
    } else {
        let d = state.read_data();
        (d.last_auto_save_warning.clone(), d.last_auto_save_notes.clone())
    };
    build_snapshot(state, match_ms, warn, notes, scan_dup_count, scan_skipped)
}

fn pick_initial_sheet_index(sheets: &[Vec<Vec<String>>]) -> Option<usize> {
    sheets
        .iter()
        .position(|aoa| aoa.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).count() >= 2)
        .or_else(|| sheets.iter().position(|aoa| !aoa.is_empty()))
}

fn apply_sheet_to_core(
    d: &mut CoreData,
    sheet_name: String,
    aoa: Vec<Vec<String>>,
    flags: Vec<Vec<bool>>,
) {
    let data = excel::apply_sheet_aoa_with_dates(aoa, flags);
    d.active_sheet = sheet_name;
    d.headers = data.headers;
    d.rows = data.rows;
    d.row_is_excel_date = data.row_is_excel_date;
    d.row_norm = data.row_norm;
    d.name_col = data.name_col;
    d.date_col = data.date_col;
    d.date_col_disabled_by_user = false;
    d.swap_day_month = false;
    d.manual_date_edits.clear();
    d.manual_photo_edits.clear();
    d.matches = vec![MatchEntry::default(); d.rows.len()];
}

async fn load_excel_path_inner(
    app: &AppHandle,
    state: &Arc<AppState>,
    path_str: String,
) -> Result<SyncSnapshotDto, String> {
    let path = PathBuf::from(&path_str);
    let parsed = tauri::async_runtime::spawn_blocking(move || excel::parse_excel_file(&path))
        .await
        .map_err(|e| format!("Gagal memproses file data: {}", e))??;

    let Some(first_idx) = pick_initial_sheet_index(&parsed.sheets) else {
        return Err("File ini kosong — tidak ada baris data di sheet mana pun.".to_string());
    };
    let first_sheet_name = parsed.sheet_names[first_idx].clone();
    let first_aoa = parsed.sheets[first_idx].clone();
    let first_flags = parsed
        .sheet_is_excel_date
        .get(first_idx)
        .cloned()
        .unwrap_or_default();

    {
        let mut d = state.write_data();
        d.excel_file_name = parsed.file_name;
        d.excel_file_path = parsed.file_path;
        d.excel_base = parsed.excel_base;
        d.sheet_names = parsed.sheet_names;
        d.raw_sheets = parsed.sheets;
        d.raw_sheet_dates = parsed.sheet_is_excel_date;
        apply_sheet_to_core(&mut d, first_sheet_name, first_aoa, first_flags);
    }

    Ok(run_matching_and_auto_save(app, state, 0, 0).await)
}

fn apply_photo_scan_to_state(
    state: &AppState,
    scan: photos::ScanResult,
    source_paths: Option<Vec<PathBuf>>,
    clear_manual_photos: bool,
) -> Result<(usize, usize), String> {
    if scan.photos.is_empty() {
        let skip_note = if scan.skipped > 0 {
            format!(" ({} file dilewati, formatnya tidak didukung)", scan.skipped)
        } else {
            String::new()
        };
        return Err(format!(
            "Tidak ada file foto yang ditemukan{}. Pilih folder atau file gambar lain.",
            skip_note
        ));
    }

    state.bump_thumb_gen();
    let dup_count = scan.dup_count;
    let skipped = scan.skipped;

    {
        let mut d = state.write_data();
        d.dummy_photos.clear();
        if clear_manual_photos {
            d.manual_photo_edits.clear();
        }
        if let Some(sp) = source_paths {
            d.photo_source_paths = sp;
        }
        d.set_photos(scan.photos, scan.root_name, scan.root_path, scan.webp_count);
    }

    Ok((dup_count, skipped))
}

async fn load_photos_inner(
    app: &AppHandle,
    state: &Arc<AppState>,
    paths: Vec<PathBuf>,
) -> Result<SyncSnapshotDto, String> {
    let paths_for_scan = paths.clone();
    let scan = tauri::async_runtime::spawn_blocking(move || photos::scan_photo_paths(&paths_for_scan))
        .await
        .map_err(|e| format!("Gagal memindai folder foto: {}", e))?;

    let (dup_count, skipped) = apply_photo_scan_to_state(state, scan, Some(paths), true)?;
    Ok(run_matching_and_auto_save(app, state, dup_count, skipped).await)
}

#[tauri::command]
fn get_date_templates() -> Vec<DateTemplateOption> {
    dates::date_templates()
}

#[tauri::command]
async fn pick_excel_dialog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<SyncSnapshotDto>, String> {
    let app_for_dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Pilih file Excel, CSV, atau TXT")
            .add_filter("Data Excel & Teks", &["xlsx", "xls", "xlsm", "csv", "txt"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Path file tidak valid: {}", e))?;
    let path_str = photos::strip_windows_verbatim(&path);
    let dto = load_excel_path_inner(&app, &state, path_str).await?;
    Ok(Some(dto))
}

#[tauri::command]
async fn load_excel_path(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<SyncSnapshotDto, String> {
    load_excel_path_inner(&app, &state, path).await
}

fn resolve_sheet_index(sheet_names: &[String], target: &str) -> Option<usize> {
    if let Some(i) = sheet_names.iter().position(|n| n == target) {
        return Some(i);
    }
    let norm_target: Vec<&str> = target.split_whitespace().collect();
    sheet_names
        .iter()
        .position(|n| n.split_whitespace().collect::<Vec<_>>() == norm_target)
}

#[tauri::command]
async fn select_sheet(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    sheet_name: String,
) -> Result<SyncSnapshotDto, String> {
    {
        let mut d = state.write_data();
        let idx = resolve_sheet_index(&d.sheet_names, &sheet_name)
            .ok_or_else(|| "Sheet tersebut tidak ditemukan di file ini.".to_string())?;
        let exact_name = d.sheet_names[idx].clone();
        let aoa = d.raw_sheets[idx].clone();
        let flags = d.raw_sheet_dates.get(idx).cloned().unwrap_or_default();
        apply_sheet_to_core(&mut d, exact_name, aoa, flags);
    }

    Ok(run_matching_and_auto_save(&app, &state, 0, 0).await)
}

#[tauri::command]
async fn set_columns(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name_col: usize,
    date_col: Option<usize>,
) -> Result<SyncSnapshotDto, String> {
    let name_changed = {
        let mut d = state.write_data();
        if !d.headers.is_empty() && name_col >= d.headers.len() {
            return Err("Kolom nama tidak ditemukan.".to_string());
        }
        if let Some(dc) = date_col {
            if !d.headers.is_empty() && dc >= d.headers.len() {
                return Err("Kolom tanggal tidak ditemukan.".to_string());
            }
        }
        let nc_changed = d.name_col != name_col;
        let dc_changed = d.date_col != date_col;
        d.name_col = name_col;
        d.date_col = date_col;
        d.date_col_disabled_by_user = date_col.is_none();
        if nc_changed {
            d.manual_photo_edits.clear();
            d.row_norm = d
                .rows
                .iter()
                .map(|r| normalize_name(r.get(name_col).map(|s| s.as_str()).unwrap_or("")))
                .collect();
        }
        if dc_changed {
            d.manual_date_edits.clear();
            d.swap_day_month = false;
        }
        recompute_dates_in_place(&mut d);
        nc_changed
    };

    if name_changed {
        Ok(run_matching_and_auto_save(&app, &state, 0, 0).await)
    } else {
        let (warn, notes) = auto_save_merge_async(&state).await;
        Ok(build_snapshot(&state, None, warn, notes, 0, 0))
    }
}

#[tauri::command]
async fn set_date_options(
    state: State<'_, Arc<AppState>>,
    template: String,
    swap_day_month: bool,
) -> Result<SyncSnapshotDto, String> {
    {
        let mut d = state.write_data();
        d.date_template = template;
        d.swap_day_month = swap_day_month;
        recompute_dates_in_place(&mut d);
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(build_snapshot(&state, None, warn, notes, 0, 0))
}

#[tauri::command]
async fn edit_row_date(
    state: State<'_, Arc<AppState>>,
    row_index: usize,
    text: Option<String>,
) -> Result<SyncSnapshotDto, String> {
    {
        let mut d = state.write_data();
        if row_index >= d.rows.len() {
            return Err("Baris data tidak ditemukan.".to_string());
        }
        if d.date_col.is_none() {
            return Err("Kolom tanggal belum dipilih. Atur lewat tombol Kolom.".to_string());
        }
        match text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            Some(val) => {
                if !d.date_template.trim().is_empty() && dates::parse_date(&val).is_none() {
                    return Err(
                        "Format tanggal belum dikenali. Contoh: 21-08-2000 atau 21 Agustus 2000."
                            .to_string(),
                    );
                }
                d.manual_date_edits.insert(row_index, val);
            }
            None => {
                d.manual_date_edits.remove(&row_index);
            }
        }
        recompute_dates_in_place(&mut d);
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(build_snapshot(&state, None, warn, notes, 0, 0))
}

#[tauri::command]
async fn assign_photo(
    state: State<'_, Arc<AppState>>,
    row_index: usize,
    photo_id: Option<u32>,
) -> Result<SyncSnapshotDto, String> {
    {
        let mut d = state.write_data();
        let core = &mut *d;
        if row_index >= core.matches.len() {
            return Err("Baris data tidak ditemukan.".to_string());
        }
        if let Some(pid) = photo_id {
            if core.photo_by_id(pid).is_none() {
                return Err("Foto tidak ditemukan.".to_string());
            }
            for (i, m) in core.matches.iter_mut().enumerate() {
                if i != row_index && m.photo_id == Some(pid) {
                    *m = MatchEntry::default();
                    if core.manual_photo_edits.get(&i) == Some(&Some(pid)) {
                        core.manual_photo_edits.remove(&i);
                    }
                }
            }
            core.matches[row_index] = MatchEntry {
                photo_id: Some(pid),
                kind: Some(MatchKind::Manual),
                score: 0.0,
            };
            core.manual_photo_edits.insert(row_index, Some(pid));
        } else {
            core.matches[row_index] = MatchEntry::default();
            core.manual_photo_edits.insert(row_index, None);
        }
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(build_snapshot(&state, None, warn, notes, 0, 0))
}

#[tauri::command]
async fn reset_row_edits(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    row_index: usize,
) -> Result<SyncSnapshotDto, String> {
    let had_photo_edit = {
        let mut d = state.write_data();
        if row_index >= d.rows.len() {
            return Err("Baris data tidak ditemukan.".to_string());
        }
        let pe = d.manual_photo_edits.remove(&row_index).is_some();
        d.manual_date_edits.remove(&row_index);
        recompute_dates_in_place(&mut d);
        pe
    };
    if had_photo_edit {
        Ok(run_matching_and_auto_save(&app, &state, 0, 0).await)
    } else {
        let (warn, notes) = auto_save_merge_async(&state).await;
        Ok(build_snapshot(&state, None, warn, notes, 0, 0))
    }
}

#[tauri::command]
async fn set_img_col(
    state: State<'_, Arc<AppState>>,
    img_col: String,
) -> Result<SyncSnapshotDto, String> {
    {
        let mut d = state.write_data();
        let trimmed = img_col.trim();
        d.img_col = if trimmed.is_empty() || trimmed == "@" {
            "@Foto".to_string()
        } else if trimmed.starts_with('@') {
            trimmed.to_string()
        } else {
            format!("@{}", trimmed)
        };
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(build_snapshot(&state, None, warn, notes, 0, 0))
}

#[tauri::command]
async fn rerun_auto_merge(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<SyncSnapshotDto, String> {
    let (
        excel_path,
        prev_sheet,
        prev_name_hdr,
        prev_date_hdr,
        prev_date_disabled,
        prev_swap,
        prev_manual_dates,
        prev_manual_date_by_name,
        prev_row_count,
        photo_source_paths,
        photo_root_path,
        prev_manual_photo_paths,
        prev_manual_photo_by_name,
    ) = {
        let d = state.read_data();
        let name_hdr = d.headers.get(d.name_col).cloned();
        let date_hdr = d.date_col.and_then(|c| d.headers.get(c).cloned());
        let mut norm_counts: HashMap<&str, usize> = HashMap::new();
        for rn in &d.row_norm {
            if !rn.is_empty() {
                *norm_counts.entry(rn.as_str()).or_insert(0) += 1;
            }
        }
        let mut mp_paths: HashMap<usize, Option<String>> = HashMap::new();
        let mut mp_by_name: HashMap<String, Option<String>> = HashMap::new();
        for (&ri, &opt_pid) in &d.manual_photo_edits {
            let mapped = match opt_pid {
                Some(pid) => d.photo_by_id(pid).map(|p| p.full_path.to_lowercase()),
                None => None,
            };
            if opt_pid.is_some() && mapped.is_none() {
                continue;
            }
            mp_paths.insert(ri, mapped.clone());
            if let Some(rn) = d.row_norm.get(ri) {
                if !rn.is_empty() && norm_counts.get(rn.as_str()).copied() == Some(1) {
                    mp_by_name.insert(rn.clone(), mapped);
                }
            }
        }
        let mut md_by_name: HashMap<String, String> = HashMap::new();
        for (&ri, val) in &d.manual_date_edits {
            if let Some(rn) = d.row_norm.get(ri) {
                if !rn.is_empty() && norm_counts.get(rn.as_str()).copied() == Some(1) {
                    md_by_name.insert(rn.clone(), val.clone());
                }
            }
        }
        (
            d.excel_file_path.clone(),
            d.active_sheet.clone(),
            name_hdr,
            date_hdr,
            d.date_col_disabled_by_user,
            d.swap_day_month,
            d.manual_date_edits.clone(),
            md_by_name,
            d.rows.len(),
            d.photo_source_paths.clone(),
            d.photo_root_path.clone(),
            mp_paths,
            mp_by_name,
        )
    };

    let mut dropped_edits = 0usize;

    // 1. Reload Excel from disk if path exists
    if !excel_path.is_empty() && Path::new(&excel_path).is_file() {
        let p = PathBuf::from(&excel_path);
        let parsed = tauri::async_runtime::spawn_blocking(move || excel::parse_excel_file(&p))
            .await
            .map_err(|e| format!("Gagal membaca ulang file data: {}", e))??;

        let idx = resolve_sheet_index(&parsed.sheet_names, &prev_sheet).unwrap_or(0);
        let sheet_name = parsed.sheet_names[idx].clone();
        let aoa = parsed.sheets[idx].clone();
        let flags = parsed
            .sheet_is_excel_date
            .get(idx)
            .cloned()
            .unwrap_or_default();

        let mut d = state.write_data();
        d.excel_file_name = parsed.file_name;
        d.excel_file_path = parsed.file_path;
        d.excel_base = parsed.excel_base;
        d.sheet_names = parsed.sheet_names;
        d.raw_sheets = parsed.sheets;
        d.raw_sheet_dates = parsed.sheet_is_excel_date;
        apply_sheet_to_core(&mut d, sheet_name, aoa, flags);

        // Preserve user-picked columns if same headers still exist (including explicit "None" for date_col!)
        if let Some(ref nh) = prev_name_hdr {
            if let Some(ci) = d.headers.iter().position(|h| h == nh) {
                if ci != d.name_col {
                    d.name_col = ci;
                    d.row_norm = d
                        .rows
                        .iter()
                        .map(|r| normalize_name(r.get(ci).map(|s| s.as_str()).unwrap_or("")))
                        .collect();
                }
            }
        }
        if prev_date_disabled {
            d.date_col = None;
            d.date_col_disabled_by_user = true;
        } else if let Some(ref dh) = prev_date_hdr {
            if let Some(ci) = d.headers.iter().position(|h| h == dh) {
                d.date_col = Some(ci);
                d.date_col_disabled_by_user = false;
            }
        }
        d.swap_day_month = prev_swap;
        if d.rows.len() == prev_row_count {
            d.manual_date_edits = prev_manual_dates;
        } else if !prev_manual_date_by_name.is_empty() || !prev_manual_dates.is_empty() {
            let mut restored_dates = 0usize;
            {
                let d_ref = &mut *d;
                let mut new_counts: HashMap<&str, usize> = HashMap::new();
                for rn in &d_ref.row_norm {
                    if !rn.is_empty() {
                        *new_counts.entry(rn.as_str()).or_insert(0) += 1;
                    }
                }
                for (ri, rn) in d_ref.row_norm.iter().enumerate() {
                    if new_counts.get(rn.as_str()).copied() == Some(1) {
                        if let Some(val) = prev_manual_date_by_name.get(rn) {
                            d_ref.manual_date_edits.insert(ri, val.clone());
                            restored_dates += 1;
                        }
                    }
                }
            }
            dropped_edits += prev_manual_dates.len().saturating_sub(restored_dates);
        }
    }

    // 2. Rescan original photo sources (preserves exact folder OR individual selected files!)
    let mut dup_count = 0usize;
    let mut skipped = 0usize;
    let rescan_paths: Vec<PathBuf> = if !photo_source_paths.is_empty() {
        photo_source_paths
            .into_iter()
            .filter(|p| p.exists())
            .collect()
    } else if !photo_root_path.is_empty() && Path::new(&photo_root_path).is_dir() {
        vec![PathBuf::from(&photo_root_path)]
    } else {
        Vec::new()
    };
    if !rescan_paths.is_empty() {
        let scan = tauri::async_runtime::spawn_blocking(move || photos::scan_photo_paths(&rescan_paths))
            .await
            .map_err(|e| format!("Gagal memindai ulang folder foto: {}", e))?;
        if !scan.photos.is_empty() {
            let (dc, sk) = apply_photo_scan_to_state(&state, scan, None, true)?;
            dup_count = dc;
            skipped = sk;
        }
    }

    // 3. Remap manual photo edits by canonical full path (and by unique normalized name if rows shifted)
    {
        let mut d = state.write_data();
        if !prev_manual_photo_paths.is_empty() {
            let mut by_path: HashMap<String, u32> = HashMap::new();
            for p in &d.photos {
                by_path.insert(p.full_path.to_lowercase(), p.id);
            }
            if d.rows.len() == prev_row_count {
                let mut restored_photos = 0usize;
                for (ri, opt_path) in &prev_manual_photo_paths {
                    match opt_path {
                        Some(lp) => {
                            if let Some(&new_id) = by_path.get(lp) {
                                d.manual_photo_edits.insert(*ri, Some(new_id));
                                restored_photos += 1;
                            }
                        }
                        None => {
                            d.manual_photo_edits.insert(*ri, None);
                            restored_photos += 1;
                        }
                    }
                }
                dropped_edits += prev_manual_photo_paths.len().saturating_sub(restored_photos);
            } else {
                let mut restored_photos = 0usize;
                {
                    let d_ref = &mut *d;
                    let mut new_counts: HashMap<&str, usize> = HashMap::new();
                    for rn in &d_ref.row_norm {
                        if !rn.is_empty() {
                            *new_counts.entry(rn.as_str()).or_insert(0) += 1;
                        }
                    }
                    for (ri, rn) in d_ref.row_norm.iter().enumerate() {
                        if new_counts.get(rn.as_str()).copied() == Some(1) {
                            if let Some(opt_path) = prev_manual_photo_by_name.get(rn) {
                                match opt_path {
                                    Some(lp) => {
                                        if let Some(&new_id) = by_path.get(lp) {
                                            d_ref.manual_photo_edits.insert(ri, Some(new_id));
                                            restored_photos += 1;
                                        }
                                    }
                                    None => {
                                        d_ref.manual_photo_edits.insert(ri, None);
                                        restored_photos += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                dropped_edits += prev_manual_photo_paths.len().saturating_sub(restored_photos);
            }
        }
    }

    let mut snap = run_matching_and_auto_save(&app, &state, dup_count, skipped).await;
    if dropped_edits > 0 {
        snap.auto_save_notes.push(format!(
            "{} editan manual tidak dapat dipulihkan karena baris/foto berubah.",
            dropped_edits
        ));
    }
    Ok(snap)
}

#[tauri::command]
fn open_merge_folder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let (merge_path, merge_dir) = {
        let d = state.read_data();
        (d.merge_path.clone(), d.merge_dir.clone())
    };
    exporter::open_path_in_explorer(&merge_path, &merge_dir)
}

#[tauri::command]
async fn pick_photo_folder_dialog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<SyncSnapshotDto>, String> {
    let app_for_dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Pilih folder foto")
            .blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("Dialog folder gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Path folder tidak valid: {}", e))?;
    let dto = load_photos_inner(&app, &state, vec![path]).await?;
    Ok(Some(dto))
}

#[tauri::command]
async fn pick_photo_files_dialog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<SyncSnapshotDto>, String> {
    let app_for_dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Pilih file foto")
            .add_filter("Gambar", photos::IMG_EXT)
            .blocking_pick_files()
    })
    .await
    .map_err(|e| format!("Dialog file gagal dibuka: {}", e))?;

    let Some(fps) = picked else {
        return Ok(None);
    };
    if fps.is_empty() {
        return Ok(None);
    }
    let mut paths = Vec::with_capacity(fps.len());
    for fp in fps {
        if let Ok(p) = fp.into_path() {
            paths.push(p);
        }
    }
    let dto = load_photos_inner(&app, &state, paths).await?;
    Ok(Some(dto))
}

#[tauri::command]
async fn load_photos_from_paths(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
) -> Result<SyncSnapshotDto, String> {
    let pbufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    load_photos_inner(&app, &state, pbufs).await
}

fn row_matches_filter(
    d: &CoreData,
    ri: usize,
    mode: &str,
    q_norm: &str,
    q_low: &str,
) -> bool {
    let m = d.matches.get(ri);
    let pid = m.and_then(|x| x.photo_id);
    let kind = m.and_then(|x| x.kind);
    let dr = d.date_rows.get(ri);
    let dstatus = dr.map(|x| x.status).unwrap_or(DateStatus::None);
    let date_needs_check =
        matches!(dstatus, DateStatus::Ragu | DateStatus::Gagal | DateStatus::Curiga);

    let keep = match mode {
        "todo" => {
            kind != Some(MatchKind::Ignored)
                && (kind == Some(MatchKind::Similar) || pid.is_none() || date_needs_check)
        }
        "ok" => matches!(kind, Some(MatchKind::Exact | MatchKind::Manual)),
        "similar" => kind == Some(MatchKind::Similar),
        "miss" => pid.is_none() && kind != Some(MatchKind::Ignored),
        "date" => kind != Some(MatchKind::Ignored) && date_needs_check,
        _ => true,
    };
    if !keep {
        return false;
    }

    if !q_low.is_empty() {
        let rn = d.row_norm.get(ri).map(|s| s.as_str()).unwrap_or("");
        let name_hit = !q_norm.is_empty() && rn.contains(q_norm);
        let photo_hit = pid
            .and_then(|id| d.photo_by_id(id))
            .map(|p| p.file_name.to_lowercase().contains(q_low))
            .unwrap_or(false);
        let date_hit = dr
            .map(|x| {
                x.original.to_lowercase().contains(q_low)
                    || x.formatted.to_lowercase().contains(q_low)
            })
            .unwrap_or(false);
        if !name_hit && !photo_hit && !date_hit {
            return false;
        }
    }
    true
}

#[tauri::command]
fn query_rows(
    state: State<'_, Arc<AppState>>,
    page: usize,
    page_size: usize,
    mode: String,
    query: String,
) -> RowsPageDto {
    let d = state.read_data();
    let q_norm = normalize_name(&query);
    let q_low = query.trim().to_lowercase();
    let page_size = page_size.clamp(1, 200);
    let has_date_col = d.date_col.is_some();

    let mut filtered = Vec::new();
    for ri in 0..d.rows.len() {
        if row_matches_filter(&d, ri, mode.as_str(), &q_norm, &q_low) {
            filtered.push(ri);
        }
    }

    let total_filtered = filtered.len();
    let pages = ((total_filtered + page_size - 1) / page_size).max(1);
    let page = page.clamp(1, pages);
    let start = (page - 1) * page_size;
    let end = (start + page_size).min(total_filtered);

    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    for &ri in &filtered[start..end] {
        let name = d
            .rows
            .get(ri)
            .and_then(|r| r.get(d.name_col))
            .cloned()
            .unwrap_or_default();
        let m = d.matches.get(ri);
        let photo = m
            .and_then(|x| x.photo_id)
            .and_then(|id| d.photo_by_id(id))
            .map(PhotoViewDto::from);
        let (date_original, date_formatted, date_status) = match d.date_rows.get(ri) {
            Some(dr) => (dr.original.clone(), dr.formatted.clone(), dr.status),
            None => (String::new(), String::new(), DateStatus::None),
        };
        let has_manual_fix =
            d.manual_photo_edits.contains_key(&ri) || d.manual_date_edits.contains_key(&ri);
        rows.push(RowItemDto {
            row_index: ri,
            name,
            match_kind: m.and_then(|x| x.kind),
            score: m.map(|x| x.score).unwrap_or(0.0),
            photo,
            date_original,
            date_formatted,
            date_status,
            has_manual_fix,
        });
    }

    RowsPageDto {
        total_filtered,
        page,
        pages,
        thumb_gen: state.current_thumb_gen(),
        has_date_col,
        rows,
    }
}

#[tauri::command]
fn get_all_data_table(
    state: State<'_, Arc<AppState>>,
    page: usize,
    page_size: usize,
    query: String,
) -> AllDataPageDto {
    let d = state.read_data();
    let page_size = page_size.clamp(1, 200);
    let q_low = query.trim().to_lowercase();
    let img_col = exporter::resolve_img_col(&d.headers, &d.img_col);
    let mut headers = d.headers.clone();
    headers.push(img_col);

    let eff_rows = d.effective_rows();
    let ph_fallback = if d.ph.enabled {
        if d.ph.source == "upload" {
            d.ph.upload.as_ref().map(|u| u.full_path.clone())
        } else if !d.merge_dir.is_empty() {
            Some(photos::strip_windows_verbatim(
                &Path::new(&d.merge_dir).join(BUILTIN_PH_NAME),
            ))
        } else {
            Some(BUILTIN_PH_NAME.to_string())
        }
    } else {
        None
    };

    let mut all_rows: Vec<Vec<String>> = Vec::new();
    for (ri, r) in eff_rows.into_iter().enumerate() {
        let m = d.matches.get(ri);
        if m.and_then(|x| x.kind) == Some(MatchKind::Ignored) {
            continue;
        }
        let mut row = r;
        while row.len() < d.headers.len() {
            row.push(String::new());
        }
        let foto_val = m
            .and_then(|x| x.photo_id)
            .and_then(|id| d.photo_by_id(id))
            .map(|p| p.full_path.clone())
            .or_else(|| ph_fallback.clone())
            .unwrap_or_default();
        row.push(foto_val);

        if !q_low.is_empty() && !row.iter().any(|c| c.to_lowercase().contains(&q_low)) {
            continue;
        }
        all_rows.push(row);
    }

    let total_filtered = all_rows.len();
    let pages = ((total_filtered + page_size - 1) / page_size).max(1);
    let page = page.clamp(1, pages);
    let start = (page - 1) * page_size;
    let end = (start + page_size).min(total_filtered);

    AllDataPageDto {
        headers,
        rows: all_rows[start..end].to_vec(),
        total_filtered,
        page,
        pages,
    }
}

#[tauri::command]
async fn get_suggestions(
    state: State<'_, Arc<AppState>>,
    row_indices: Vec<usize>,
) -> Result<HashMap<usize, Vec<Suggestion>>, String> {
    let (targets, photos, used_ids) = {
        let d = state.read_data();
        let mut used = HashSet::new();
        for m in &d.matches {
            if let Some(pid) = m.photo_id {
                used.insert(pid);
            }
        }
        let mut targets = Vec::new();
        for ri in row_indices {
            let m = d.matches.get(ri);
            if m.and_then(|x| x.photo_id).is_none()
                && m.and_then(|x| x.kind) != Some(MatchKind::Ignored)
            {
                if let Some(rn) = d.row_norm.get(ri) {
                    if !rn.is_empty() {
                        targets.push((ri, rn.clone()));
                    }
                }
            }
        }
        (targets, d.photos.clone(), used)
    };

    if targets.is_empty() || photos.is_empty() {
        return Ok(HashMap::new());
    }

    tauri::async_runtime::spawn_blocking(move || {
        matcher::suggestions_for_rows(&targets, &photos, &used_ids)
    })
    .await
    .map_err(|e| format!("Gagal menghitung saran: {}", e))
}

#[tauri::command]
fn get_extra_photos(state: State<'_, Arc<AppState>>, limit: usize) -> ExtraPhotosDto {
    let d = state.read_data();
    let mut used = HashSet::new();
    for m in &d.matches {
        if let Some(pid) = m.photo_id {
            used.insert(pid);
        }
    }
    let mut total = 0usize;
    let mut items = Vec::new();
    for p in &d.photos {
        if !used.contains(&p.id) {
            total += 1;
            if items.len() < limit {
                items.push(p.rel.clone());
            }
        }
    }
    ExtraPhotosDto { total, items }
}

#[tauri::command]
fn query_picker_photos(
    state: State<'_, Arc<AppState>>,
    row_index: usize,
    query: String,
    limit: usize,
) -> PickerPageDto {
    let d = state.read_data();
    let q = normalize_name(&query);
    let q_lower = query.trim().to_lowercase();
    let mut used_by: HashMap<u32, usize> = HashMap::new();
    for (i, m) in d.matches.iter().enumerate() {
        if let Some(pid) = m.photo_id {
            used_by.insert(pid, i);
        }
    }
    let current_pid = d.matches.get(row_index).and_then(|m| m.photo_id);
    let mut total = 0usize;
    let mut items = Vec::new();
    for p in &d.photos {
        if !q.is_empty()
            && !p.norm.contains(&q)
            && !p.rel.to_lowercase().contains(&q_lower)
            && !p.file_name.to_lowercase().contains(&q_lower)
        {
            continue;
        }
        total += 1;
        if items.len() < limit {
            let used_row = used_by.get(&p.id).copied().filter(|&r| r != row_index);
            items.push(PickerItemDto {
                id: p.id,
                file_name: p.file_name.clone(),
                rel: p.rel.clone(),
                full_path: p.full_path.clone(),
                used_by_row: used_row,
                is_current: current_pid == Some(p.id),
            });
        }
    }

    PickerPageDto {
        total,
        thumb_gen: state.current_thumb_gen(),
        items,
    }
}

#[tauri::command]
fn get_lightbox_list(
    state: State<'_, Arc<AppState>>,
    mode: Option<String>,
    query: Option<String>,
) -> Vec<LightboxItemDto> {
    let d = state.read_data();
    let eff_mode = mode.unwrap_or_else(|| "all".to_string());
    let eff_query = query.unwrap_or_default();
    let q_norm = normalize_name(&eff_query);
    let q_low = eff_query.trim().to_lowercase();
    let mut out = Vec::new();
    for (ri, m) in d.matches.iter().enumerate() {
        if !row_matches_filter(&d, ri, eff_mode.as_str(), &q_norm, &q_low) {
            continue;
        }
        let Some(pid) = m.photo_id else {
            continue;
        };
        let Some(p) = d.photo_by_id(pid) else {
            continue;
        };
        let name = d
            .rows
            .get(ri)
            .and_then(|r| r.get(d.name_col))
            .cloned()
            .unwrap_or_default();
        out.push(LightboxItemDto {
            row_index: ri,
            name,
            photo_id: p.id,
            file_name: p.file_name.clone(),
            rel: p.rel.clone(),
            full_path: p.full_path.clone(),
            kind: m.kind.unwrap_or(MatchKind::Manual),
            score: m.score,
        });
    }
    out
}

#[tauri::command]
async fn set_placeholder_config(
    state: State<'_, Arc<AppState>>,
    enabled: bool,
    source: String,
) -> Result<SyncSnapshotDto, String> {
    {
        let mut d = state.write_data();
        d.ph.enabled = enabled;
        d.ph.source = if source == "upload" {
            "upload".to_string()
        } else {
            "builtin".to_string()
        };
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(build_snapshot(&state, None, warn, notes, 0, 0))
}

fn validate_placeholder_file(path: &Path) -> Result<(PlaceholderUpload, Option<Vec<u8>>), String> {
    let full_path = match fs::canonicalize(path) {
        Ok(c) => photos::strip_windows_verbatim(&c),
        Err(_) => photos::strip_windows_verbatim(path),
    };
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "pengganti.jpg".to_string());
    let size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size_bytes == 0 {
        return Err("File gambar kosong (0 byte). Pilih gambar lain.".to_string());
    }
    let (width, height) = imaging::read_image_dimensions(path).unwrap_or((0, 0));
    let thumb = imaging::render_resized_jpeg(path, 168, 70).ok();
    let has_thumb = thumb.is_some();
    let ext = photos::ext_of(&name);
    let allow_no_thumb = ext == "psd" || ((ext == "tif" || ext == "tiff") && width > 0);
    if !has_thumb && !allow_no_thumb {
        return Err(
            "Gambar tidak bisa dibaca. File mungkin rusak — coba gambar lain.".to_string(),
        );
    }
    Ok((
        PlaceholderUpload {
            full_path,
            name,
            width,
            height,
            size_bytes,
            has_thumb,
        },
        thumb,
    ))
}

#[tauri::command]
async fn pick_placeholder_image(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<SyncSnapshotDto>, String> {
    let app_for_dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Pilih gambar pengganti")
            .add_filter("Gambar", photos::IMG_EXT)
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("Dialog gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Path gambar tidak valid: {}", e))?;

    let (upload, thumb_bytes) =
        tauri::async_runtime::spawn_blocking(move || validate_placeholder_file(&path))
            .await
            .map_err(|e| format!("Gagal membaca gambar: {}", e))??;

    if let Ok(mut slot) = state.custom_ph_thumb.lock() {
        *slot = thumb_bytes;
    }
    {
        let mut d = state.write_data();
        d.ph.upload = Some(upload);
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(Some(build_snapshot(&state, None, warn, notes, 0, 0)))
}

#[tauri::command]
async fn clear_placeholder_image(
    state: State<'_, Arc<AppState>>,
) -> Result<SyncSnapshotDto, String> {
    if let Ok(mut slot) = state.custom_ph_thumb.lock() {
        *slot = None;
    }
    {
        let mut d = state.write_data();
        d.ph.upload = None;
    }
    let (warn, notes) = auto_save_merge_async(&state).await;
    Ok(build_snapshot(&state, None, warn, notes, 0, 0))
}

#[tauri::command]
async fn save_builtin_template_dialog(app: AppHandle) -> Result<Option<String>, String> {
    let app_for_dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Simpan template foto kosong")
            .set_file_name(BUILTIN_PH_NAME)
            .add_filter("Gambar JPEG", &["jpg", "jpeg"])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog simpan gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Lokasi simpan tidak valid: {}", e))?;
    let dest = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        fs::write(&dest, BUILTIN_PH_BYTES)
            .map_err(|e| format!("Gagal menyimpan template: {}", e))
    })
    .await
    .map_err(|e| format!("Gagal menyimpan template: {}", e))??;

    Ok(Some(photos::strip_windows_verbatim(&path)))
}

#[tauri::command]
async fn save_custom_placeholder_copy_dialog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<String>, String> {
    let upload = {
        let d = state.read_data();
        d.ph.upload.clone()
    }
    .ok_or_else(|| "Belum ada gambar pengganti yang dipilih.".to_string())?;

    let app_for_dialog = app.clone();
    let default_name = upload.name.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Simpan salinan foto pengganti")
            .set_file_name(&default_name)
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog simpan gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Lokasi simpan tidak valid: {}", e))?;
    let src = PathBuf::from(&upload.full_path);
    let dest = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        fs::copy(&src, &dest).map_err(|e| format!("Gagal menyalin gambar: {}", e))
    })
    .await
    .map_err(|e| format!("Gagal menyalin gambar: {}", e))??;

    Ok(Some(photos::strip_windows_verbatim(&path)))
}

#[tauri::command]
fn preview_output(state: State<'_, Arc<AppState>>, opts: ExportOptions) -> ExportPreview {
    let d = state.read_data();
    let rows = d.effective_rows();
    exporter::preview_export(&d.headers, &rows, &d.matches, &d.photos, &d.ph, &opts)
}

#[tauri::command]
async fn export_data_merge_dialog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    opts: ExportOptions,
) -> Result<Option<ExportDoneDto>, String> {
    let fmt = if opts.fmt == "csv" { "csv" } else { "txt" };
    let default_name = format!("{}.{}", exporter::safe_file_name(&opts.out_name, 80), fmt);
    let initial_dir = {
        let d = state.read_data();
        if !d.merge_dir.is_empty() && Path::new(&d.merge_dir).is_dir() {
            Some(PathBuf::from(&d.merge_dir))
        } else if !d.excel_file_path.is_empty() {
            Path::new(&d.excel_file_path)
                .parent()
                .map(|p| p.to_path_buf())
        } else {
            None
        }
    };

    let app_for_dialog = app.clone();
    let fmt_owned = fmt.to_string();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut builder = app_for_dialog
            .dialog()
            .file()
            .set_title("Simpan salinan file Data Merge InDesign")
            .set_file_name(&default_name);
        if fmt_owned == "csv" {
            builder = builder.add_filter("Data Merge CSV", &["csv"]);
        } else {
            builder = builder.add_filter("Data Merge Unicode Text", &["txt"]);
        }
        if let Some(dir) = initial_dir {
            if dir.is_dir() {
                builder = builder.set_directory(dir);
            }
        }
        builder.blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog simpan gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let dest = fp
        .into_path()
        .map_err(|e| format!("Lokasi simpan tidak valid: {}", e))?;

    let (headers, rows, matches, photos, ph) = {
        let d = state.read_data();
        (
            d.headers.clone(),
            d.effective_rows(),
            d.matches.clone(),
            d.photos.clone(),
            d.ph.clone(),
        )
    };

    let dest_for_write = dest.clone();
    let notes = tauri::async_runtime::spawn_blocking(move || {
        exporter::write_data_merge_to_disk(
            &dest_for_write,
            &headers,
            &rows,
            &matches,
            &photos,
            &ph,
            &opts,
        )
    })
    .await
    .map_err(|e| format!("Gagal menyimpan Data Merge: {}", e))??;

    Ok(Some(ExportDoneDto {
        saved_path: photos::strip_windows_verbatim(&dest),
        notes,
    }))
}

#[tauri::command]
async fn export_zip_dialog(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    opts: ExportOptions,
) -> Result<Option<ZipDoneDto>, String> {
    let default_name = format!("{}.zip", exporter::safe_file_name(&opts.out_name, 64));
    let initial_dir = {
        let d = state.read_data();
        if !d.excel_file_path.is_empty() {
            Path::new(&d.excel_file_path)
                .parent()
                .map(|p| p.to_path_buf())
        } else {
            None
        }
    };

    let app_for_dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut builder = app_for_dialog
            .dialog()
            .file()
            .set_title("Simpan paket lengkap ZIP (File + Foto)")
            .set_file_name(&default_name)
            .add_filter("Arsip ZIP", &["zip"]);
        if let Some(dir) = initial_dir {
            if dir.is_dir() {
                builder = builder.set_directory(dir);
            }
        }
        builder.blocking_save_file()
    })
    .await
    .map_err(|e| format!("Dialog simpan ZIP gagal dibuka: {}", e))?;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let dest = fp
        .into_path()
        .map_err(|e| format!("Lokasi simpan ZIP tidak valid: {}", e))?;

    let (headers, rows, matches, photos, ph) = {
        let d = state.read_data();
        (
            d.headers.clone(),
            d.effective_rows(),
            d.matches.clone(),
            d.photos.clone(),
            d.ph.clone(),
        )
    };

    let dest_for_write = dest.clone();
    let app_emit = app.clone();
    let file_count = tauri::async_runtime::spawn_blocking(move || {
        exporter::write_streaming_zip_to_disk(
            &dest_for_write,
            &headers,
            &rows,
            &matches,
            &photos,
            &ph,
            &opts,
            |done, total| {
                let _ = app_emit.emit("zip-progress", ZipProgressPayload { done, total });
            },
        )
    })
    .await
    .map_err(|e| format!("Gagal membuat paket ZIP: {}", e))??;

    Ok(Some(ZipDoneDto {
        saved_path: photos::strip_windows_verbatim(&dest),
        file_count,
    }))
}

#[tauri::command]
fn get_problem_rows_tsv(state: State<'_, Arc<AppState>>) -> Option<ProblemTsvDto> {
    let d = state.read_data();
    exporter::build_problem_rows_tsv_with_dates(
        &d.rows,
        d.name_col,
        &d.matches,
        &d.photos,
        &d.date_rows,
    )
    .map(|(count, text)| ProblemTsvDto { count, text })
}

#[tauri::command]
fn reset_all(state: State<'_, Arc<AppState>>) -> SyncSnapshotDto {
    state.next_run_id();
    state.bump_thumb_gen();
    if let Ok(mut slot) = state.custom_ph_thumb.lock() {
        *slot = None;
    }
    {
        let mut d = state.write_data();
        d.reset();
    }
    build_snapshot(&state, None, None, Vec::new(), 0, 0)
}

fn respond_jpeg(bytes: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "image/jpeg")
        .header("Cache-Control", "no-store")
        .body(bytes)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn respond_not_found() -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header("Content-Type", "text/plain")
        .body(b"not found".to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn install_crash_log_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(base) = std::env::var("LOCALAPPDATA") {
            let log_dir = PathBuf::from(base).join("DatDetDot");
            let _ = fs::create_dir_all(&log_dir);
            let log_path = log_dir.join("crash.log");
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let entry = format!("[{}] DatDetDot panic: {}\r\n", ts, info);
            if let Ok(mut f) = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
            {
                use std::io::Write;
                let _ = f.write_all(entry.as_bytes());
            }
        }
        prev(info);
    }));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_crash_log_hook();
    let app_state = Arc::new(AppState::new());
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .register_asynchronous_uri_scheme_protocol("datdetdot", |ctx, request, responder| {
            let state = ctx.app_handle().state::<Arc<AppState>>().inner().clone();
            let path = request.uri().path().to_string();

            tauri::async_runtime::spawn(async move {
                let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
                match segments.as_slice() {
                    ["custom-ph"] => {
                        let bytes = state.custom_ph_thumb.lock().ok().and_then(|g| g.clone());
                        if let Some(b) = bytes {
                            responder.respond(respond_jpeg(b));
                        } else {
                            responder.respond(respond_not_found());
                        }
                    }
                    ["thumb", id_str] | ["preview", id_str] => {
                        let is_preview = segments[0] == "preview";
                        let Ok(id) = id_str.parse::<u32>() else {
                            responder.respond(respond_not_found());
                            return;
                        };
                        let gen_before = state.current_thumb_gen();

                        if !is_preview {
                            if let Ok(mut tc) = state.thumb_cache.lock() {
                                if let Some(b) = tc.get(&id) {
                                    responder.respond(respond_jpeg(b.clone()));
                                    return;
                                }
                            }
                        } else if let Ok(mut pc) = state.preview_cache.lock() {
                            if let Some(b) = pc.get(&id) {
                                responder.respond(respond_jpeg(b.clone()));
                                return;
                            }
                        }

                        let full_path = {
                            let d = state.read_data();
                            d.photo_by_id(id).map(|p| p.full_path.clone())
                        };
                        let Some(fpath) = full_path else {
                            responder.respond(respond_not_found());
                            return;
                        };

                        let Ok(_permit) = state.decode_sem.clone().acquire_owned().await else {
                            responder.respond(respond_not_found());
                            return;
                        };
                        if state.current_thumb_gen() != gen_before {
                            responder.respond(respond_not_found());
                            return;
                        }

                        let max_side = if is_preview { 1200 } else { 168 };
                        let quality = if is_preview { 80 } else { 65 };
                        let rendered = tauri::async_runtime::spawn_blocking(move || {
                            imaging::render_resized_jpeg(Path::new(&fpath), max_side, quality)
                        })
                        .await;

                        match rendered {
                            Ok(Ok(bytes)) => {
                                if state.current_thumb_gen() == gen_before {
                                    if is_preview {
                                        if let Ok(mut pc) = state.preview_cache.lock() {
                                            pc.put(id, bytes.clone());
                                        }
                                    } else if let Ok(mut tc) = state.thumb_cache.lock() {
                                        tc.put(id, bytes.clone());
                                    }
                                }
                                responder.respond(respond_jpeg(bytes));
                            }
                            _ => responder.respond(respond_not_found()),
                        }
                    }
                    _ => responder.respond(respond_not_found()),
                }
            });
        })
        .invoke_handler(tauri::generate_handler![
            get_date_templates,
            pick_excel_dialog,
            load_excel_path,
            select_sheet,
            set_columns,
            set_date_options,
            edit_row_date,
            assign_photo,
            reset_row_edits,
            set_img_col,
            rerun_auto_merge,
            open_merge_folder,
            pick_photo_folder_dialog,
            pick_photo_files_dialog,
            load_photos_from_paths,
            query_rows,
            get_all_data_table,
            get_suggestions,
            get_extra_photos,
            query_picker_photos,
            get_lightbox_list,
            set_placeholder_config,
            pick_placeholder_image,
            clear_placeholder_image,
            save_builtin_template_dialog,
            save_custom_placeholder_copy_dialog,
            preview_output,
            export_data_merge_dialog,
            export_zip_dialog,
            get_problem_rows_tsv,
            reset_all,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DatDetDot");
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{tempdir, NamedTempFile};

    #[test]
    fn test_empty_photo_scan_preserves_existing_photos_and_matches() {
        let st = AppState::new();
        {
            let mut d = st.write_data();
            d.set_photos(
                vec![PhotoEntry {
                    id: 1,
                    file_name: "Ahmad.jpg".into(),
                    base: "Ahmad".into(),
                    rel: "Foto/Ahmad.jpg".into(),
                    full_path: r"D:\Foto\Ahmad.jpg".into(),
                    norm: "ahmad".into(),
                    ext: "jpg".into(),
                    size: 100,
                    modified: 0,
                }],
                "Foto".into(),
                r"D:\Foto".into(),
                0,
            );
            d.matches = vec![MatchEntry {
                photo_id: Some(1),
                kind: Some(MatchKind::Exact),
                score: 1.0,
            }];
        }
        let empty = photos::ScanResult {
            photos: Vec::new(),
            root_name: String::new(),
            root_path: String::new(),
            dup_count: 0,
            skipped: 1,
            webp_count: 0,
        };
        assert!(apply_photo_scan_to_state(&st, empty, None, true).is_err());
        let d = st.read_data();
        assert_eq!(
            d.photos.len(),
            1,
            "existing photos must NOT be wiped on empty scan"
        );
        assert_eq!(d.matches[0].photo_id, Some(1));
    }

    #[test]
    fn test_validate_placeholder_rejects_zero_byte_tif() {
        let tmp = NamedTempFile::with_suffix(".tif").unwrap();
        fs::write(tmp.path(), b"").unwrap();
        assert!(
            validate_placeholder_file(tmp.path()).is_err(),
            "0-byte .tif must be rejected"
        );
    }

    #[test]
    fn test_v2_pipeline_dates_ignored_rows_manual_edits_and_auto_save() {
        let dir = tempdir().unwrap();
        let photo_dir = dir.path().join("Foto");
        fs::create_dir_all(&photo_dir).unwrap();
        fs::write(photo_dir.join("Muhammad Rizky.jpg"), b"jpg1").unwrap();
        fs::write(photo_dir.join("Siti Aminah.jpg"), b"jpg2").unwrap();

        let mut book = umya_spreadsheet::new_file();
        let sheet = book.get_sheet_by_name_mut("Sheet1").unwrap();
        sheet.get_cell_mut("A1").set_value("No");
        sheet.get_cell_mut("B1").set_value("Nama Siswa");
        sheet.get_cell_mut("C1").set_value("Tanggal Lahir");

        sheet.get_cell_mut("A2").set_value("1");
        sheet.get_cell_mut("B2").set_value("Muhd. Rizky");
        sheet.get_cell_mut("C2").set_value("Makassar, 21-08-2008");

        sheet.get_cell_mut("A3").set_value("2");
        sheet.get_cell_mut("B3").set_value("Siti Aminah");
        sheet.get_cell_mut("C3").set_value("25/09/2008");

        // Stray non-student footnote row (only Nama Siswa column filled)
        sheet.get_cell_mut("B4").set_value("Catatan: Data Tahun 2026");

        let excel_path = dir.path().join("Kelas 9B.xlsx");
        umya_spreadsheet::writer::xlsx::write(&book, &excel_path).unwrap();

        let st = AppState::new();
        let parsed = excel::parse_excel_file(&excel_path).unwrap();
        let scan = photos::scan_photo_paths(&[photo_dir]);
        apply_photo_scan_to_state(&st, scan, None, true).unwrap();

        {
            let mut d = st.write_data();
            d.excel_file_name = parsed.file_name;
            d.excel_file_path = parsed.file_path;
            d.excel_base = parsed.excel_base;
            d.sheet_names = parsed.sheet_names;
            d.date_template = "{d} {bulan} {yyyy}".to_string();
            apply_sheet_to_core(
                &mut d,
                "Sheet1".to_string(),
                parsed.sheets[0].clone(),
                parsed.sheet_is_excel_date[0].clone(),
            );
            let m = matcher::run_matching(&d.row_norm, &d.photos, |_, _| {});
            finalize_matches_in_place(&mut d, m);
            recompute_dates_in_place(&mut d);
        }

        let (warn, _) = auto_save_merge_sync(&st);
        assert!(warn.is_none(), "auto_save failed: {:?}", warn);

        let snap = build_snapshot(&st, None, warn, Vec::new(), 0, 0);
        assert_eq!(snap.date_col, Some(2));
        assert_eq!(snap.counts.matched, 2);
        assert_eq!(snap.counts.ignored, 1);
        assert_eq!(snap.counts.miss, 0);
        assert!(Path::new(&snap.merge_path).is_file());

        // Decode UTF-16LE BOM and verify formatted date & skipped ignored row
        let raw_bytes = fs::read(&snap.merge_path).unwrap();
        assert_eq!(&raw_bytes[0..2], &[0xFF, 0xFE]);
        let units: Vec<u16> = raw_bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let text = String::from_utf16(&units).unwrap();
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines.len(), 3, "header + 2 students only (footnote skipped)");
        assert!(lines[1].contains("Makassar, 21 Agustus 2008"));
        assert!(lines[1].contains("Muhammad Rizky.jpg"));
        assert!(lines[2].contains("25 September 2008"));
        assert!(!text.contains("Catatan: Data Tahun 2026"));
    }

    #[test]
    fn test_resolve_sheet_index_handles_double_and_trailing_spaces() {
        let sheets = vec![
            "XIII 5".to_string(),
            "XIII  6".to_string(),
            "XIII  8".to_string(),
            "XIII 9 ".to_string(),
        ];
        assert_eq!(resolve_sheet_index(&sheets, "XIII  8"), Some(2));
        assert_eq!(resolve_sheet_index(&sheets, "XIII 8"), Some(2));
        assert_eq!(resolve_sheet_index(&sheets, "XIII 9"), Some(3));
        assert_eq!(resolve_sheet_index(&sheets, "Tidak Ada"), None);
    }

    #[test]
    fn test_pick_initial_sheet_skips_blank_sheet1_and_handles_all_empty() {
        let sheets = vec![
            vec![],
            vec![vec!["   ".into()]],
            vec![vec!["Nama".into()], vec!["Budi".into()]],
        ];
        assert_eq!(pick_initial_sheet_index(&sheets), Some(2));
        let all_empty: Vec<Vec<Vec<String>>> = vec![vec![], vec![]];
        assert_eq!(pick_initial_sheet_index(&all_empty), None);
    }

    #[test]
    fn test_concurrent_8_threads_auto_save_never_fails_or_corrupts() {
        let dir = tempdir().unwrap();
        let excel_path = dir.path().join("Stress.xlsx");
        fs::write(&excel_path, b"dummy").unwrap();

        let st = Arc::new(AppState::new());
        {
            let mut d = st.write_data();
            d.excel_file_name = "Stress.xlsx".into();
            d.excel_file_path = photos::strip_windows_verbatim(&excel_path);
            d.excel_base = "Stress".into();
            d.sheet_names = vec!["Sheet1".into()];
            d.active_sheet = "Sheet1".into();
            d.headers = vec!["Nama".into()];
            d.rows = vec![vec!["Ahmad".into()], vec!["Budi".into()]];
            d.set_photos(
                vec![PhotoEntry {
                    id: 1,
                    file_name: "Ahmad.jpg".into(),
                    base: "Ahmad".into(),
                    rel: "Foto/Ahmad.jpg".into(),
                    full_path: r"D:\Foto\Ahmad.jpg".into(),
                    norm: "ahmad".into(),
                    ext: "jpg".into(),
                    size: 100,
                    modified: 0,
                }],
                "Foto".into(),
                r"D:\Foto".into(),
                0,
            );
            d.matches = vec![
                MatchEntry {
                    photo_id: Some(1),
                    kind: Some(MatchKind::Exact),
                    score: 1.0,
                },
                MatchEntry::default(),
            ];
        }

        let mut handles = Vec::new();
        for _ in 0..8 {
            let st_c = Arc::clone(&st);
            handles.push(std::thread::spawn(move || {
                for _ in 0..5 {
                    let (warn, _) = auto_save_merge_sync(&st_c);
                    assert!(warn.is_none(), "Concurrent auto_save failed: {:?}", warn);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let mp = st.read_data().merge_path.clone();
        let bytes = fs::read(&mp).unwrap();
        assert_eq!(&bytes[0..2], &[0xFF, 0xFE], "UTF-16LE BOM intact after 40 concurrent writes");
    }

    #[test]
    fn test_todo_count_deduplicates_row_with_both_photo_and_date_issue() {
        let mut d = CoreData::default();
        d.rows = vec![
            vec!["A".into()],
            vec!["B".into()],
            vec!["C".into()],
            vec!["D".into()],
        ];
        d.matches = vec![
            MatchEntry { photo_id: None, kind: None, score: 0.0 }, // miss + date fail -> count 1!
            MatchEntry { photo_id: Some(1), kind: Some(MatchKind::Similar), score: 0.8 }, // similar only -> 1
            MatchEntry { photo_id: Some(2), kind: Some(MatchKind::Exact), score: 1.0 }, // ok + date curiga -> 1
            MatchEntry { photo_id: None, kind: Some(MatchKind::Ignored), score: 0.0 }, // ignored -> 0
        ];
        d.date_rows = vec![
            dates::DateRowResult { original: "x".into(), formatted: "x".into(), status: DateStatus::Gagal },
            dates::DateRowResult { original: "y".into(), formatted: "y".into(), status: DateStatus::Ok },
            dates::DateRowResult { original: "z".into(), formatted: "z".into(), status: DateStatus::Curiga },
            dates::DateRowResult { original: "w".into(), formatted: "w".into(), status: DateStatus::Gagal },
        ];
        assert_eq!(d.todo_count(), 3);
    }

    #[test]
    fn test_row_matches_filter_matches_todo_and_lightbox_search() {
        let mut d = CoreData::default();
        d.headers = vec!["Nama".into()];
        d.name_col = 0;
        d.rows = vec![
            vec!["Ahmad Fauzi".into()],
            vec!["Siti Aminah".into()],
        ];
        d.row_norm = vec![normalize_name("Ahmad Fauzi"), normalize_name("Siti Aminah")];
        d.set_photos(
            vec![PhotoEntry {
                id: 1,
                file_name: "Ahmad.jpg".into(),
                base: "Ahmad".into(),
                rel: "Foto/Ahmad.jpg".into(),
                full_path: r"D:\Foto\Ahmad.jpg".into(),
                norm: "ahmad".into(),
                ext: "jpg".into(),
                size: 100,
                modified: 0,
            }],
            "Foto".into(),
            r"D:\Foto".into(),
            0,
        );
        d.matches = vec![
            MatchEntry { photo_id: Some(1), kind: Some(MatchKind::Similar), score: 0.85 },
            MatchEntry { photo_id: None, kind: None, score: 0.0 },
        ];
        assert!(row_matches_filter(&d, 0, "similar", "", ""));
        assert!(!row_matches_filter(&d, 1, "similar", "", ""));
        assert!(row_matches_filter(&d, 1, "miss", "siti", "siti"));
        assert!(!row_matches_filter(&d, 0, "all", "siti", "siti"));
    }
}
