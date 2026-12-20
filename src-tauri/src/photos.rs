use crate::state::{normalize_name, PhotoEntry};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

pub const IMG_EXT: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "tif", "tiff", "psd", "gif", "webp", "bmp",
];

const MAX_SCAN_PHOTOS: usize = 50_000;
const MAX_SCAN_DEPTH: usize = 12;

fn is_skipped_dir_name(name: &str) -> bool {
    let low = name.to_lowercase();
    matches!(
        low.as_str(),
        "__macosx"
            | "hasil_merge"
            | ".git"
            | "node_modules"
            | "$recycle.bin"
            | "system volume information"
            | ".spotlight-v100"
            | ".trashes"
    )
}

#[derive(Clone, Debug)]
pub struct ScanResult {
    pub photos: Vec<PhotoEntry>,
    pub root_name: String,
    pub root_path: String,
    pub dup_count: usize,
    pub skipped: usize,
    pub webp_count: usize,
}

pub fn strip_windows_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    }
}

pub fn ext_of(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(idx) if idx > 0 => file_name[idx + 1..].to_lowercase(),
        _ => String::new(),
    }
}

pub fn base_name(file_name: &str) -> String {
    let mut b = match file_name.rfind('.') {
        Some(idx) if idx > 0 => &file_name[..idx],
        _ => file_name,
    };
    while let Some(idx) = b.rfind('.') {
        if idx == 0 {
            break;
        }
        let trailing = b[idx + 1..].to_lowercase();
        if IMG_EXT.contains(&trailing.as_str()) {
            b = &b[..idx];
        } else {
            break;
        }
    }
    b.to_string()
}

fn clean_abs_path(p: &Path) -> String {
    match fs::canonicalize(p) {
        Ok(canon) => strip_windows_verbatim(&canon),
        Err(_) => strip_windows_verbatim(p),
    }
}

fn rel_with_forward_slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

pub fn scan_photo_paths(paths: &[PathBuf]) -> ScanResult {
    let mut photos: Vec<PhotoEntry> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut skipped = 0usize;
    let mut webp_count = 0usize;
    let mut first_dir_name = String::new();
    let mut first_dir_path = String::new();

    for input in paths {
        if input.is_dir() {
            let root_name = input
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Folder".to_string());
            if first_dir_name.is_empty() {
                first_dir_name = root_name.clone();
                first_dir_path = clean_abs_path(input);
            }
            let walker = WalkDir::new(input)
                .max_depth(MAX_SCAN_DEPTH)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| {
                    if e.depth() > 0 && e.file_type().is_dir() {
                        let name = e.file_name().to_string_lossy();
                        return !is_skipped_dir_name(&name);
                    }
                    true
                });

            for entry in walker.flatten() {
                if photos.len() >= MAX_SCAN_PHOTOS {
                    break;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                let fpath = entry.path();
                let file_name = match fpath.file_name() {
                    Some(n) => n.to_string_lossy().into_owned(),
                    None => continue,
                };
                if file_name.starts_with("._") {
                    continue;
                }
                let ext = ext_of(&file_name);
                if !IMG_EXT.contains(&ext.as_str()) {
                    skipped += 1;
                    continue;
                }
                let full_path = clean_abs_path(fpath);
                let dedupe_key = full_path.to_lowercase();
                if !seen_keys.insert(dedupe_key) {
                    continue;
                }
                let meta = entry.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);

                let rel = match fpath.strip_prefix(input) {
                    Ok(sub) => format!("{}/{}", root_name, rel_with_forward_slashes(sub)),
                    Err(_) => file_name.clone(),
                };
                if matches!(ext.as_str(), "webp" | "bmp" | "jfif") {
                    webp_count += 1;
                }
                let base = base_name(&file_name);
                let norm = normalize_name(&base);
                photos.push(PhotoEntry {
                    id: 0,
                    file_name,
                    base,
                    rel,
                    full_path,
                    norm,
                    ext,
                    size,
                    modified,
                });
            }
        } else if input.is_file() {
            let file_name = match input.file_name() {
                Some(n) => n.to_string_lossy().into_owned(),
                None => continue,
            };
            let ext = ext_of(&file_name);
            if !IMG_EXT.contains(&ext.as_str()) {
                skipped += 1;
                continue;
            }
            let full_path = clean_abs_path(input);
            let dedupe_key = full_path.to_lowercase();
            if !seen_keys.insert(dedupe_key) {
                continue;
            }
            if first_dir_path.is_empty() {
                if let Some(parent) = input.parent() {
                    first_dir_path = clean_abs_path(parent);
                }
            }
            let meta = fs::metadata(input).ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if matches!(ext.as_str(), "webp" | "bmp" | "jfif") {
                webp_count += 1;
            }
            let base = base_name(&file_name);
            let norm = normalize_name(&base);
            photos.push(PhotoEntry {
                id: 0,
                file_name: file_name.clone(),
                base,
                rel: file_name,
                full_path,
                norm,
                ext,
                size,
                modified,
            });
        }
    }

    photos.sort_by(|a, b| a.rel.cmp(&b.rel));
    for (idx, p) in photos.iter_mut().enumerate() {
        p.id = (idx + 1) as u32;
    }

    let mut norm_counts: HashMap<&str, usize> = HashMap::new();
    for p in &photos {
        *norm_counts.entry(p.norm.as_str()).or_insert(0) += 1;
    }
    let dup_count = norm_counts.values().filter(|&&c| c > 1).count();

    let root_name = if !first_dir_name.is_empty() {
        first_dir_name
    } else if !photos.is_empty() {
        "file pilihan".to_string()
    } else {
        String::new()
    };

    ScanResult {
        photos,
        root_name,
        root_path: first_dir_path,
        dup_count,
        skipped,
        webp_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_strip_windows_verbatim_prefix() {
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\D:\Foto\Kelas 9\Ahmad.jpg")),
            r"D:\Foto\Kelas 9\Ahmad.jpg"
        );
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\UNC\server\share\Ahmad.jpg")),
            r"\\server\share\Ahmad.jpg"
        );
        assert_eq!(
            strip_windows_verbatim(Path::new(r"D:\Foto\Ahmad.jpg")),
            r"D:\Foto\Ahmad.jpg"
        );
    }

    #[test]
    fn test_base_name_strips_double_image_extensions() {
        assert_eq!(base_name("Ahmad.jpg.jpg"), "Ahmad");
        assert_eq!(base_name("Dr. Budi.PNG.jpg"), "Dr. Budi");
        assert_eq!(base_name("NoExt"), "NoExt");
    }

    #[test]
    fn test_scan_photo_paths_recursive_subfolders_dedupe_and_webp_count() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("Kelas 9");
        let sub_a = root.join("SubA");
        let sub_b = root.join("SubB");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        fs::write(sub_a.join("Ahmad.jpg"), b"fakejpg1").unwrap();
        fs::write(sub_b.join("Ahmad.jpg"), b"fakejpg2").unwrap();
        fs::write(root.join("Dewi.webp"), b"fakewebp").unwrap();
        fs::write(root.join("catatan.txt"), b"ignore me").unwrap();

        let res = scan_photo_paths(&[root.clone()]);
        assert_eq!(res.photos.len(), 3);
        assert_eq!(res.skipped, 1);
        assert_eq!(res.dup_count, 1);
        assert_eq!(res.webp_count, 1);
        assert_eq!(res.root_name, "Kelas 9");
        for p in &res.photos {
            assert!(
                !p.full_path.starts_with(r"\\?\"),
                "verbatim prefix leaked: {}",
                p.full_path
            );
            assert!(
                Path::new(&p.full_path).is_file(),
                "missing file: {}",
                p.full_path
            );
        }
        assert!(res.photos.iter().any(|p| p.rel == "Kelas 9/SubA/Ahmad.jpg"));
        assert!(res.photos.iter().any(|p| p.rel == "Kelas 9/SubB/Ahmad.jpg"));
    }

    #[test]
    fn test_scan_supports_psd_and_skips_macosx_junk() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("Foto");
        let mac = root.join("__MACOSX");
        fs::create_dir_all(&mac).unwrap();
        fs::write(root.join("Siti.psd"), b"8BPS").unwrap();
        fs::write(root.join("._Siti.psd"), b"junk").unwrap();
        fs::write(mac.join("Siti.jpg"), b"junk").unwrap();

        let res = scan_photo_paths(&[root]);
        assert_eq!(res.photos.len(), 1);
        assert_eq!(res.photos[0].file_name, "Siti.psd");
        assert_eq!(res.photos[0].ext, "psd");
    }
}
