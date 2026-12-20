use crate::state::{MatchEntry, MatchKind, PhotoEntry, Suggestion};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

fn lev(a: &[char], b: &[char]) -> usize {
    let a = if a.len() > 64 { &a[..64] } else { a };
    let b = if b.len() > 64 { &b[..64] } else { b };
    let m = a.len();
    let n = b.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut cur = vec![0usize; n + 1];
    for i in 1..=m {
        cur[0] = i;
        for j in 1..=n {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[n]
}

fn lev_sim(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mx = ac.len().max(bc.len()) as f64;
    let diff = (ac.len() as f64 - bc.len() as f64).abs();
    if diff > mx * 0.45 {
        return 0.0;
    }
    1.0 - (lev(&ac, &bc) as f64 / mx)
}

fn strip_leading_number(s: &str) -> &str {
    let mut parts = s.splitn(2, ' ');
    let first = parts.next().unwrap_or("");
    if !first.is_empty() && first.bytes().all(|b| b.is_ascii_digit()) {
        if let Some(rest) = parts.next() {
            let trimmed = rest.trim_start();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    s
}

const TITLES: &[&str] = &[
    "prof", "dr", "drs", "dra", "ir", "hj", "h", "kh", "ust", "ustadz", "spd", "spdi", "spdsd",
    "mpd", "mpdi", "skom", "mkom", "skep", "ssos", "sh", "mh", "se", "mm", "st", "mt", "ssi",
    "msi", "sag", "mag", "amd", "skm", "skg", "drg", "apt", "ns", "gr", "pd", "kom", "sos", "kep",
    "si", "ak", "sd",
];

fn canonical_token(t: &str) -> &str {
    match t {
        "muhd" | "mohd" | "mohammad" | "mohamad" | "muhamad" | "mhd" | "moch" | "mochammad"
        | "mochamamad" | "muh" | "moh" => "muhammad",
        "achmad" => "ahmad",
        _ => t,
    }
}

fn clean_name_for_match(s: &str) -> String {
    let raw: Vec<&str> = s.split(' ').filter(|t| !t.is_empty()).collect();
    if raw.is_empty() {
        return String::new();
    }
    let mut cleaned: Vec<&str> = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let t = raw[i];
        // Handle split degree abbreviations like "s pd", "m pd", "s kom", "s sos", "s ag"
        if matches!(t, "s" | "m" | "a") && i + 1 < raw.len() && TITLES.contains(&raw[i + 1]) {
            i += 2;
            continue;
        }
        if TITLES.contains(&t) {
            i += 1;
            continue;
        }
        cleaned.push(canonical_token(t));
        i += 1;
    }
    if cleaned.is_empty() {
        s.to_string()
    } else {
        cleaned.join(" ")
    }
}

fn meaningful_unique_tokens(s: &str) -> Vec<&str> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in s.split(' ') {
        if t.len() >= 2 && !t.bytes().all(|b| b.is_ascii_digit()) && seen.insert(t) {
            out.push(t);
        }
    }
    out
}

fn similarity_precleaned(a: &str, ca: &str, b: &str, cb: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let mut score = lev_sim(a, b);

    // Indonesian academic title & name alias normalization (Muhammad/Muhd/Mohd, S.Pd, Dr., etc.)
    if ca != a || cb != b {
        if !ca.is_empty() && ca == cb {
            score = score.max(0.94);
        } else {
            let ca_s = strip_leading_number(ca);
            let cb_s = strip_leading_number(cb);
            if !ca_s.is_empty() && ca_s == cb_s {
                score = score.max(0.90);
            } else {
                score = score.max(lev_sim(ca_s, cb_s) * 0.96);
            }
        }
    }

    // Handle leading numeric prefixes like "02 citra" vs "citra"
    let sa = strip_leading_number(a);
    let sb = strip_leading_number(b);
    if (sa.len() != a.len() || sb.len() != b.len()) && !sa.is_empty() && !sb.is_empty() {
        if sa == sb {
            score = score.max(0.88);
        } else if sa.len() >= 3 && sb.len() >= 3 {
            score = score.max(lev_sim(sa, sb) * 0.95);
        }
    }

    // Token subset match (titles, reversed word order, suffix) requiring >= 2 unique
    // non-numeric tokens of length >= 2 so "ahmad ahmad" or "m putri" won't false-positive.
    let ta = meaningful_unique_tokens(ca);
    let tb = meaningful_unique_tokens(cb);
    let (small, big) = if ta.len() <= tb.len() {
        (&ta, &tb)
    } else {
        (&tb, &ta)
    };
    if small.len() >= 2 && small.iter().all(|t| big.contains(t)) {
        score = score.max(if ta.len() == tb.len() { 0.92 } else { 0.86 });
    }

    score
}

pub fn similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let ca = clean_name_for_match(a);
    let cb = clean_name_for_match(b);
    similarity_precleaned(a, &ca, b, &cb)
}

struct CandidateIndex {
    by_token: HashMap<String, Vec<usize>>,
    by_first: HashMap<char, Vec<usize>>,
}

impl CandidateIndex {
    fn build(photos: &[PhotoEntry], photo_cleans: &[String], used_ids: &HashSet<u32>) -> Self {
        let mut by_token: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_first: HashMap<char, Vec<usize>> = HashMap::new();
        for (idx, p) in photos.iter().enumerate() {
            if used_ids.contains(&p.id) || p.norm.is_empty() {
                continue;
            }
            let pc = photo_cleans
                .get(idx)
                .map(|s| s.as_str())
                .unwrap_or(p.norm.as_str());
            let mut seen = HashSet::new();
            for src in [p.norm.as_str(), pc] {
                for t in src.split(' ') {
                    if t.len() >= 3 && seen.insert(t) {
                        by_token.entry(t.to_string()).or_default().push(idx);
                    }
                }
            }
            let mut seen_ch = Vec::with_capacity(3);
            for s in [p.norm.as_str(), strip_leading_number(&p.norm), strip_leading_number(pc)] {
                if let Some(ch) = s.chars().next() {
                    if !seen_ch.contains(&ch) {
                        seen_ch.push(ch);
                        by_first.entry(ch).or_default().push(idx);
                    }
                }
            }
        }
        Self { by_token, by_first }
    }

    fn candidates(
        &self,
        nm: &str,
        nm_clean: &str,
        photos: &[PhotoEntry],
        photo_cleans: &[String],
    ) -> Vec<usize> {
        let mut buckets: Vec<&Vec<usize>> = Vec::new();
        let mut seen_toks: HashSet<&str> = HashSet::new();
        for src in [nm, nm_clean] {
            for t in src.split(' ') {
                if t.len() >= 3 && seen_toks.insert(t) {
                    if let Some(arr) = self.by_token.get(t) {
                        buckets.push(arr);
                    }
                }
            }
        }
        // Prioritize rarest/most-specific tokens first so giant common Indonesian tokens
        // (e.g. 500x "muhammad") don't drown out specific surnames/IDs during 5,000x5,000 runs.
        buckets.sort_unstable_by_key(|b| b.len());

        let mut set = HashSet::new();
        let mut has_specific = false;
        let nm_c_len = nm_clean.chars().count();

        for arr in &buckets {
            if arr.len() <= 80 {
                for &idx in *arr {
                    set.insert(idx);
                }
                has_specific = true;
            } else if !has_specific {
                // Only scan huge buckets when no rarer token matched, and pre-filter by length
                for &idx in *arr {
                    let pc = photo_cleans
                        .get(idx)
                        .map(|s| s.as_str())
                        .unwrap_or(photos[idx].norm.as_str());
                    let p_len = pc.chars().count();
                    let mx = nm_c_len.max(p_len) as f64;
                    let diff = nm_c_len.abs_diff(p_len) as f64;
                    if diff <= mx * 0.45 {
                        set.insert(idx);
                    }
                }
            }
        }

        if set.is_empty() {
            let nm_len = nm.chars().count();
            let mut first_chars = Vec::with_capacity(3);
            for s in [nm, strip_leading_number(nm), strip_leading_number(nm_clean)] {
                if let Some(c) = s.chars().next() {
                    if !first_chars.contains(&c) {
                        first_chars.push(c);
                    }
                }
            }
            for ch in first_chars {
                if let Some(arr) = self.by_first.get(&ch) {
                    for &idx in arr {
                        let p = &photos[idx];
                        let p_len = p.norm.chars().count();
                        let mx = nm_len.max(p_len) as f64;
                        let diff = nm_len.abs_diff(p_len) as f64;
                        if diff <= mx * 0.45 {
                            set.insert(idx);
                        }
                    }
                }
            }
        }
        set.into_iter().collect()
    }
}

pub fn run_matching<F>(
    row_norms: &[String],
    photos: &[PhotoEntry],
    on_progress: F,
) -> Vec<MatchEntry>
where
    F: Fn(usize, usize) + Sync,
{
    let mut matches = vec![MatchEntry::default(); row_norms.len()];
    if row_norms.is_empty() || photos.is_empty() {
        return matches;
    }

    let mut used_ids: HashSet<u32> = HashSet::new();
    let mut by_norm: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, p) in photos.iter().enumerate() {
        if !p.norm.is_empty() {
            by_norm.entry(p.norm.as_str()).or_default().push(idx);
        }
    }

    // Pass 1a: exact raw normalized matches (O(N))
    for (ri, nm) in row_norms.iter().enumerate() {
        if nm.is_empty() {
            continue;
        }
        if let Some(cands) = by_norm.get(nm.as_str()) {
            for &pi in cands {
                let pid = photos[pi].id;
                if used_ids.insert(pid) {
                    matches[ri] = MatchEntry {
                        photo_id: Some(pid),
                        kind: Some(MatchKind::Exact),
                        score: 1.0,
                    };
                    break;
                }
            }
        }
    }

    // Precompute cleaned names once for remaining photos & rows
    let photo_cleans: Vec<String> = photos.iter().map(|p| clean_name_for_match(&p.norm)).collect();
    let photo_keys: Vec<String> = photo_cleans
        .iter()
        .map(|c| strip_leading_number(c).to_string())
        .collect();

    // Pass 1b: O(N) exact canonical matches (titles, Muhammad/Muhd aliases, leading numbers)
    let mut by_clean_key: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, p) in photos.iter().enumerate() {
        if !used_ids.contains(&p.id) && !photo_keys[idx].is_empty() {
            by_clean_key
                .entry(photo_keys[idx].as_str())
                .or_default()
                .push(idx);
        }
    }

    let row_cleans: Vec<String> = row_norms
        .iter()
        .enumerate()
        .map(|(ri, nm)| {
            if matches[ri].photo_id.is_some() || nm.is_empty() {
                String::new()
            } else {
                clean_name_for_match(nm)
            }
        })
        .collect();

    for (ri, nm) in row_norms.iter().enumerate() {
        if matches[ri].photo_id.is_some() || nm.is_empty() {
            continue;
        }
        let rk = strip_leading_number(&row_cleans[ri]);
        if rk.is_empty() {
            continue;
        }
        if let Some(cands) = by_clean_key.get(rk) {
            for &pi in cands {
                let pid = photos[pi].id;
                if used_ids.insert(pid) {
                    let s = similarity_precleaned(
                        nm,
                        &row_cleans[ri],
                        &photos[pi].norm,
                        &photo_cleans[pi],
                    );
                    matches[ri] = MatchEntry {
                        photo_id: Some(pid),
                        kind: Some(MatchKind::Similar),
                        score: s.max(0.88),
                    };
                    break;
                }
            }
        }
    }

    // Pass 2: global best-first fuzzy matches (score >= 0.80)
    let pending: Vec<usize> = row_norms
        .iter()
        .enumerate()
        .filter_map(|(ri, nm)| {
            if matches[ri].photo_id.is_none() && !nm.is_empty() {
                Some(ri)
            } else {
                None
            }
        })
        .collect();

    if pending.is_empty() {
        return matches;
    }

    let idx = CandidateIndex::build(photos, &photo_cleans, &used_ids);
    let total_pending = pending.len();
    let done_counter = AtomicUsize::new(0);

    let score_row = |&ri: &usize| -> Vec<(f64, usize, u32)> {
        let nm = &row_norms[ri];
        let rc = &row_cleans[ri];
        let cand_indices = idx.candidates(nm, rc, photos, &photo_cleans);
        let mut local = Vec::new();
        for pi in cand_indices {
            let p = &photos[pi];
            let s = similarity_precleaned(nm, rc, &p.norm, &photo_cleans[pi]);
            if s >= 0.80 {
                local.push((s, ri, p.id));
            }
        }
        let done = done_counter.fetch_add(1, Ordering::Relaxed) + 1;
        if done % 100 == 0 || done == total_pending {
            on_progress(done, total_pending);
        }
        local
    };

    let mut pairs: Vec<(f64, usize, u32)> = if total_pending >= 120 {
        pending.par_iter().flat_map(score_row).collect()
    } else {
        pending.iter().flat_map(score_row).collect()
    };

    // Sort highest score first; deterministic tie-breakers
    pairs.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    for (score, ri, pid) in pairs {
        if matches[ri].photo_id.is_none() && used_ids.insert(pid) {
            matches[ri] = MatchEntry {
                photo_id: Some(pid),
                kind: Some(MatchKind::Similar),
                score,
            };
        }
    }

    matches
}

pub fn suggestions_for_rows(
    targets: &[(usize, String)],
    photos: &[PhotoEntry],
    used_ids: &HashSet<u32>,
) -> HashMap<usize, Vec<Suggestion>> {
    let mut map = HashMap::with_capacity(targets.len());
    if targets.is_empty() || photos.is_empty() {
        return map;
    }

    let photo_cleans: Vec<String> = photos.iter().map(|p| clean_name_for_match(&p.norm)).collect();
    let unused_indices: Vec<usize> = photos
        .iter()
        .enumerate()
        .filter_map(|(idx, p)| (!used_ids.contains(&p.id)).then_some(idx))
        .collect();
    if unused_indices.is_empty() {
        return map;
    }

    let idx = if unused_indices.len() > 500 {
        Some(CandidateIndex::build(photos, &photo_cleans, used_ids))
    } else {
        None
    };

    for (ri, rn) in targets {
        if rn.is_empty() {
            continue;
        }
        let rc = clean_name_for_match(rn);
        let cand_list: Vec<usize> = match &idx {
            Some(cidx) => cidx.candidates(rn, &rc, photos, &photo_cleans),
            None => unused_indices.clone(),
        };
        let mut scored: Vec<Suggestion> = cand_list
            .into_iter()
            .filter_map(|pi| {
                let p = &photos[pi];
                let s = similarity_precleaned(rn, &rc, &p.norm, &photo_cleans[pi]);
                if s >= 0.45 {
                    Some(Suggestion {
                        photo_id: p.id,
                        file_name: p.file_name.clone(),
                        score: s,
                    })
                } else {
                    None
                }
            })
            .collect();

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.photo_id.cmp(&b.photo_id))
        });
        scored.truncate(3);
        if !scored.is_empty() {
            map.insert(*ri, scored);
        }
    }
    map
}

pub fn suggestions_for_row(
    row_norm: &str,
    photos: &[PhotoEntry],
    used_ids: &HashSet<u32>,
) -> Vec<Suggestion> {
    if row_norm.is_empty() || photos.is_empty() {
        return Vec::new();
    }
    let targets = vec![(0usize, row_norm.to_string())];
    suggestions_for_rows(&targets, photos, used_ids)
        .remove(&0)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{normalize_name, MatchKind};

    fn make_photo(id: u32, name: &str) -> PhotoEntry {
        PhotoEntry {
            id,
            file_name: format!("{}.jpg", name),
            base: name.to_string(),
            rel: format!("Foto/{}.jpg", name),
            full_path: format!(r"D:\Foto\{}.jpg", name),
            norm: normalize_name(name),
            ext: "jpg".to_string(),
            size: 1000,
            modified: 0,
        }
    }

    #[test]
    fn test_similarity_exact_typo_and_titles() {
        assert_eq!(similarity("ahmad fauzi", "ahmad fauzi"), 1.0);
        assert!(similarity("dewi lestari", "dewi lestarii") >= 0.90);
        assert!(similarity("dr bambang sutrisno s pd", "bambang sutrisno") >= 0.85);
        assert!(similarity("citra lestari", "02 citra lestari") >= 0.85);
    }

    #[test]
    fn test_similarity_single_word_with_numeric_prefix() {
        assert!(similarity("citra", "02 citra") >= 0.85);
        assert!(similarity("citra", "02 budi") < 0.50);
    }

    #[test]
    fn test_similarity_rejects_duplicate_token_and_single_char_false_positive() {
        assert!(similarity("ahmad ahmad", "ahmad budi") < 0.80);
        assert!(similarity("m putri", "m aulia putri") < 0.80);
    }

    #[test]
    fn test_run_matching_global_best_first_prevents_match_stealing() {
        let rows = vec![
            normalize_name("Andi Pratama"),
            normalize_name("Andi Pratama Putro"),
        ];
        let photos = vec![make_photo(1, "Andi Pratama Putra")];
        let matches = run_matching(&rows, &photos, |_, _| {});
        assert_eq!(matches[0].photo_id, None);
        assert_eq!(matches[1].photo_id, Some(1));
        assert_eq!(matches[1].kind, Some(MatchKind::Similar));
        assert!(matches[1].score >= 0.90);
    }

    #[test]
    fn test_run_matching_large_same_first_letter_beyond_400() {
        let mut photos = Vec::new();
        for i in 1..=449 {
            photos.push(make_photo(i, &format!("Ahmad Siswa{:03}", i)));
        }
        photos.push(make_photo(450, "Ahmad Zulfikaar"));
        let rows = vec![normalize_name("Ahmad Zulfikar")];
        let matches = run_matching(&rows, &photos, |_, _| {});
        assert_eq!(matches[0].photo_id, Some(450));
    }

    #[test]
    fn test_suggestions_for_row_returns_top3_unused_sorted() {
        let photos = vec![
            make_photo(1, "Dewi Lestari"),
            make_photo(2, "Dewi Lestarii"),
            make_photo(3, "Dewi Lestar"),
            make_photo(4, "Dewi Lesta"),
            make_photo(5, "Dewi Lest"),
            make_photo(6, "Budi Santoso"),
        ];
        let mut used = HashSet::new();
        used.insert(1); // already used
        let sugs = suggestions_for_row("dewi lestari", &photos, &used);
        assert_eq!(sugs.len(), 3);
        assert!(sugs.iter().all(|s| s.photo_id != 1));
        assert!(sugs[0].score >= sugs[1].score && sugs[1].score >= sugs[2].score);
    }

    #[test]
    fn test_similarity_indonesian_aliases_and_academic_titles() {
        assert!(similarity("muhd rizky", "muhammad rizky") >= 0.90);
        assert!(similarity("mohd ahmad fauzi", "muhammad ahmad fauzi") >= 0.90);
        assert!(similarity("achmad fauzi s kom", "ahmad fauzi") >= 0.90);
        assert!(similarity("dr bambang sutrisno s pd m pd", "bambang sutrisno") >= 0.90);
    }
}
