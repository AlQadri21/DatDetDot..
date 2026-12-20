use crate::dates::{DateCounts, DateRowResult};
use lru::LruCache;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::sync::Semaphore;
use unicode_normalization::UnicodeNormalization;

pub fn normalize_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.nfd() {
        let cp = ch as u32;
        if (0x0300..=0x036F).contains(&cp) {
            continue;
        }
        for lower in ch.to_lowercase() {
            if lower.is_ascii_alphanumeric() {
                out.push(lower);
                prev_space = false;
            } else if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoEntry {
    pub id: u32,
    pub file_name: String,
    pub base: String,
    pub rel: String,
    pub full_path: String,
    pub norm: String,
    pub ext: String,
    pub size: u64,
    pub modified: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchKind {
    Exact,
    Similar,
    Manual,
    Ignored,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchEntry {
    pub photo_id: Option<u32>,
    pub kind: Option<MatchKind>,
    pub score: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceholderUpload {
    pub full_path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub has_thumb: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceholderState {
    pub enabled: bool,
    pub source: String, // "builtin" | "upload"
    pub upload: Option<PlaceholderUpload>,
}

impl Default for PlaceholderState {
    fn default() -> Self {
        Self {
            enabled: false,
            source: "builtin".to_string(),
            upload: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub photo_id: u32,
    pub file_name: String,
    pub score: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchCounts {
    pub total: usize,
    pub photos: usize,
    pub matched: usize,
    pub exact: usize,
    pub similar: usize,
    pub manual: usize,
    pub miss: usize,
    pub ignored: usize,
    pub extra: usize,
}

pub struct CoreData {
    pub excel_file_name: String,
    pub excel_file_path: String,
    pub excel_base: String,
    pub sheet_names: Vec<String>,
    pub raw_sheets: Vec<Vec<Vec<String>>>,
    pub raw_sheet_dates: Vec<Vec<Vec<bool>>>,
    pub active_sheet: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub row_is_excel_date: Vec<Vec<bool>>,
    pub row_norm: Vec<String>,
    pub name_col: usize,
    pub date_col: Option<usize>,
    pub date_col_disabled_by_user: bool,
    pub date_template: String,
    pub swap_day_month: bool,
    pub manual_date_edits: HashMap<usize, String>,
    pub manual_photo_edits: HashMap<usize, Option<u32>>,
    pub date_rows: Vec<DateRowResult>,
    pub date_counts: DateCounts,
    pub date_suspect_swap: bool,
    pub photos: Vec<PhotoEntry>,
    pub photo_index: HashMap<u32, usize>,
    pub photo_root_name: String,
    pub photo_root_path: String,
    pub photo_source_paths: Vec<PathBuf>,
    pub webp_count: usize,
    pub matches: Vec<MatchEntry>,
    pub ph: PlaceholderState,
    pub img_col: String,
    pub merge_path: String,
    pub merge_dir: String,
    pub last_auto_save_warning: Option<String>,
    pub last_auto_save_notes: Vec<String>,
    pub dummy_photos: HashMap<u32, Vec<u8>>,
}

impl Default for CoreData {
    fn default() -> Self {
        Self {
            excel_file_name: String::new(),
            excel_file_path: String::new(),
            excel_base: String::new(),
            sheet_names: Vec::new(),
            raw_sheets: Vec::new(),
            raw_sheet_dates: Vec::new(),
            active_sheet: String::new(),
            headers: Vec::new(),
            rows: Vec::new(),
            row_is_excel_date: Vec::new(),
            row_norm: Vec::new(),
            name_col: 0,
            date_col: None,
            date_col_disabled_by_user: false,
            date_template: String::new(),
            swap_day_month: false,
            manual_date_edits: HashMap::new(),
            manual_photo_edits: HashMap::new(),
            date_rows: Vec::new(),
            date_counts: DateCounts::default(),
            date_suspect_swap: false,
            photos: Vec::new(),
            photo_index: HashMap::new(),
            photo_root_name: String::new(),
            photo_root_path: String::new(),
            photo_source_paths: Vec::new(),
            webp_count: 0,
            matches: Vec::new(),
            ph: PlaceholderState::default(),
            img_col: "@Foto".to_string(),
            merge_path: String::new(),
            merge_dir: String::new(),
            last_auto_save_warning: None,
            last_auto_save_notes: Vec::new(),
            dummy_photos: HashMap::new(),
        }
    }
}

impl CoreData {
    pub fn photo_by_id(&self, id: u32) -> Option<&PhotoEntry> {
        self.photo_index.get(&id).and_then(|&idx| self.photos.get(idx))
    }

    pub fn set_photos(
        &mut self,
        photos: Vec<PhotoEntry>,
        root_name: String,
        root_path: String,
        webp_count: usize,
    ) {
        self.photo_index.clear();
        for (i, p) in photos.iter().enumerate() {
            self.photo_index.insert(p.id, i);
        }
        self.photos = photos;
        self.photo_root_name = root_name;
        self.photo_root_path = root_path;
        self.webp_count = webp_count;
    }

    pub fn is_ignorable_row(&self, ri: usize) -> bool {
        let Some(row) = self.rows.get(ri) else {
            return false;
        };
        if row.len() <= 1 {
            return false;
        }
        row.iter()
            .enumerate()
            .all(|(ci, val)| ci == self.name_col || val.trim().is_empty())
    }

    pub fn counts(&self) -> MatchCounts {
        let mut exact = 0usize;
        let mut similar = 0usize;
        let mut manual = 0usize;
        let mut ignored = 0usize;
        let mut used = HashSet::new();
        for m in &self.matches {
            if let Some(pid) = m.photo_id {
                used.insert(pid);
            }
            match m.kind {
                Some(MatchKind::Exact) => exact += 1,
                Some(MatchKind::Similar) => similar += 1,
                Some(MatchKind::Manual) => manual += 1,
                Some(MatchKind::Ignored) => ignored += 1,
                None => {}
            }
        }
        let matched = exact + similar + manual;
        let miss = self.rows.len().saturating_sub(matched + ignored);
        let extra = self.photos.iter().filter(|p| !used.contains(&p.id)).count();
        MatchCounts {
            total: self.rows.len(),
            photos: self.photos.len(),
            matched,
            exact,
            similar,
            manual,
            miss,
            ignored,
            extra,
        }
    }

    pub fn todo_count(&self) -> usize {
        let mut count = 0usize;
        for ri in 0..self.rows.len() {
            let m = self.matches.get(ri);
            let pid = m.and_then(|x| x.photo_id);
            let kind = m.and_then(|x| x.kind);
            if kind == Some(MatchKind::Ignored) {
                continue;
            }
            let dstatus = self
                .date_rows
                .get(ri)
                .map(|x| x.status)
                .unwrap_or(crate::dates::DateStatus::None);
            let date_needs_check = matches!(
                dstatus,
                crate::dates::DateStatus::Ragu
                    | crate::dates::DateStatus::Gagal
                    | crate::dates::DateStatus::Curiga
            );
            let photo_needs_check = kind == Some(MatchKind::Similar) || pid.is_none();
            if photo_needs_check || date_needs_check {
                count += 1;
            }
        }
        count
    }

    pub fn effective_rows(&self) -> Vec<Vec<String>> {
        let mut out = self.rows.clone();
        if let Some(dcol) = self.date_col {
            for (ri, dr) in self.date_rows.iter().enumerate() {
                if let Some(r) = out.get_mut(ri) {
                    if let Some(cell) = r.get_mut(dcol) {
                        *cell = dr.formatted.clone();
                    }
                }
            }
        }
        out
    }

    pub fn reset(&mut self) {
        let keep_tpl = self.date_template.clone();
        let keep_img_col = self.img_col.clone();
        *self = CoreData::default();
        self.date_template = keep_tpl;
        self.img_col = keep_img_col;
    }
}

pub struct AppState {
    pub data: RwLock<CoreData>,
    pub run_id: AtomicU64,
    pub thumb_gen: AtomicU64,
    pub snapshot_rev: AtomicU64,
    pub save_lock: Mutex<()>,
    pub thumb_cache: Mutex<LruCache<u32, Vec<u8>>>,
    pub preview_cache: Mutex<LruCache<u32, Vec<u8>>>,
    pub custom_ph_thumb: Mutex<Option<Vec<u8>>>,
    pub decode_sem: Arc<Semaphore>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            data: RwLock::new(CoreData::default()),
            run_id: AtomicU64::new(0),
            thumb_gen: AtomicU64::new(1),
            snapshot_rev: AtomicU64::new(0),
            save_lock: Mutex::new(()),
            thumb_cache: Mutex::new(LruCache::new(NonZeroUsize::new(250).unwrap())),
            preview_cache: Mutex::new(LruCache::new(NonZeroUsize::new(3).unwrap())),
            custom_ph_thumb: Mutex::new(None),
            decode_sem: Arc::new(Semaphore::new(3)),
        }
    }

    pub fn read_data(&self) -> RwLockReadGuard<'_, CoreData> {
        self.data.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn write_data(&self) -> RwLockWriteGuard<'_, CoreData> {
        self.data.write().unwrap_or_else(|e| e.into_inner())
    }

    pub fn next_snapshot_rev(&self) -> u64 {
        self.snapshot_rev.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn bump_thumb_gen(&self) -> u64 {
        if let Ok(mut tc) = self.thumb_cache.lock() {
            tc.clear();
        }
        if let Ok(mut pc) = self.preview_cache.lock() {
            pc.clear();
        }
        self.thumb_gen.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn next_run_id(&self) -> u64 {
        self.run_id.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_run_id(&self) -> u64 {
        self.run_id.load(Ordering::SeqCst)
    }

    pub fn current_thumb_gen(&self) -> u64 {
        self.thumb_gen.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_name_strips_diacritics_and_punctuation() {
        assert_eq!(
            normalize_name("Dr. Bambang Sutrisno, S.Pd"),
            "dr bambang sutrisno s pd"
        );
        assert_eq!(normalize_name("  Café   Éléonore  "), "cafe eleonore");
        assert_eq!(normalize_name("02_Citra-Lestari"), "02 citra lestari");
        assert_eq!(normalize_name(""), "");
    }
}
