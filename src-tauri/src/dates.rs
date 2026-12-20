use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MONTHS_ID: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agt", "Sep", "Okt", "Nov", "Des",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateTemplateOption {
    pub id: String,
    pub label: String,
    pub example: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub start: usize,
    pub end: usize,
    pub doubtful: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DateStatus {
    None,
    Ok,
    Ragu,
    Gagal,
    Curiga,
    Ditukar,
    Manual,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateCounts {
    pub ok: usize,
    pub ragu: usize,
    pub gagal: usize,
    pub curiga: usize,
    pub ditukar: usize,
    pub manual: usize,
    pub needs_check: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateRowResult {
    pub original: String,
    pub formatted: String,
    pub status: DateStatus,
}

#[derive(Clone, Debug)]
pub struct DateColumnResult {
    pub rows: Vec<DateRowResult>,
    pub counts: DateCounts,
    pub suspect_swap: bool,
}

pub fn date_templates() -> Vec<DateTemplateOption> {
    vec![
        DateTemplateOption {
            id: String::new(),
            label: "(tidak dirapikan)".into(),
            example: "Asli dari Excel".into(),
        },
        DateTemplateOption {
            id: "{d} {bulan} {yyyy}".into(),
            label: "21 Agustus 2000".into(),
            example: "21 Agustus 2000".into(),
        },
        DateTemplateOption {
            id: "{d} {BULAN} {yyyy}".into(),
            label: "21 AGUSTUS 2000".into(),
            example: "21 AGUSTUS 2000".into(),
        },
        DateTemplateOption {
            id: "{d} {bln} {yyyy}".into(),
            label: "21 Agt 2000".into(),
            example: "21 Agt 2000".into(),
        },
        DateTemplateOption {
            id: "{d}-{bln}-{yyyy}".into(),
            label: "21-Agt-2000".into(),
            example: "21-Agt-2000".into(),
        },
        DateTemplateOption {
            id: "{dd}-{mm}-{yyyy}".into(),
            label: "21-08-2000".into(),
            example: "21-08-2000".into(),
        },
        DateTemplateOption {
            id: "{dd}/{mm}/{yyyy}".into(),
            label: "21/08/2000".into(),
            example: "21/08/2000".into(),
        },
    ]
}

pub fn pick_date_column(headers: &[String]) -> Option<usize> {
    let mut best: Option<(usize, u8)> = None;
    for (i, h) in headers.iter().enumerate() {
        let low = h.trim().to_lowercase();
        let is_combined = low.contains("tempat") || low == "ttl";
        let score = if (low.contains("tanggal") || low.contains("tgl"))
            && low.contains("lahir")
            && !is_combined
        {
            6
        } else if (low.contains("tgl lahir") || low.contains("tgl. lahir")) && !is_combined {
            6
        } else if is_combined && (low == "ttl" || low.contains("tanggal") || low.contains("tgl") || low.contains("lahir")) {
            if low.contains("tanggal") || low.contains("tgl") || low == "ttl" {
                4
            } else {
                0
            }
        } else if low.contains("lahir") && !is_combined {
            3
        } else if low.contains("tanggal") || low == "tgl" || low.starts_with("tgl ") || low.contains("birth") {
            2
        } else {
            0
        };
        if score > 0 && best.map(|(_, bs)| score > bs).unwrap_or(true) {
            best = Some((i, score));
        }
    }
    best.map(|(i, _)| i)
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn valid_ymd(y: i32, m: u32, d: u32) -> bool {
    (1900..=2100).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)
}

fn expand_year(y: i32) -> (i32, bool) {
    if y >= 100 {
        (y, false)
    } else if y <= 30 {
        (2000 + y, true)
    } else {
        (1900 + y, true)
    }
}

fn month_from_word(word: &str) -> Option<u32> {
    let clean: String = word
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .flat_map(|c| c.to_lowercase())
        .collect();
    match clean.as_str() {
        "januari" | "january" | "jan" | "janu" => Some(1),
        "februari" | "february" | "pebruari" | "feb" | "peb" | "febr" => Some(2),
        "maret" | "march" | "mar" | "mrt" => Some(3),
        "april" | "apr" => Some(4),
        "mei" | "may" => Some(5),
        "juni" | "june" | "jun" => Some(6),
        "juli" | "july" | "jul" => Some(7),
        "agustus" | "august" | "agt" | "agst" | "agust" | "agu" | "agus" | "aug" => Some(8),
        "september" | "sep" | "sept" | "septb" => Some(9),
        "oktober" | "october" | "okt" | "oktb" | "oct" => Some(10),
        "november" | "nopember" | "nov" | "nop" | "nopb" => Some(11),
        "desember" | "december" | "des" | "desb" | "dec" => Some(12),
        _ => None,
    }
}

#[derive(Clone, Debug)]
enum Tok {
    Num { val: i32, len: usize, start: usize, end: usize },
    Word { text: String, start: usize },
    Sep { ch: char },
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let slice = &s[start..i];
            if let Ok(val) = slice.parse::<i32>() {
                toks.push(Tok::Num {
                    val,
                    len: i - start,
                    start,
                    end: i,
                });
            }
        } else if b.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            toks.push(Tok::Word {
                text: s[start..i].to_string(),
                start,
            });
        } else {
            let ch = s[i..].chars().next().unwrap();
            let step = ch.len_utf8();
            if matches!(ch, '-' | '/' | '.' | ',') {
                toks.push(Tok::Sep { ch });
            }
            i += step;
        }
    }
    toks
}

pub fn parse_date(text: &str) -> Option<ParsedDate> {
    let toks = tokenize(text);
    // Pass 1: Numeric ISO (YYYY-MM-DD) or DMY (DD-MM-YYYY / DD/MM/YY)
    for i in 0..toks.len() {
        if let (
            Some(Tok::Num { val: n1, len: l1, start: s1, .. }),
            Some(Tok::Sep { ch: sep1 }),
            Some(Tok::Num { val: n2, len: l2, .. }),
            Some(Tok::Sep { ch: sep2 }),
            Some(Tok::Num { val: n3, len: l3, end: e3, .. }),
        ) = (
            toks.get(i),
            toks.get(i + 1),
            toks.get(i + 2),
            toks.get(i + 3),
            toks.get(i + 4),
        ) {
            if matches!(sep1, '-' | '/' | '.') && matches!(sep2, '-' | '/' | '.') {
                // ISO: YYYY-MM-DD
                if *l1 == 4 && *l2 <= 2 && *l3 <= 2 && valid_ymd(*n1, *n2 as u32, *n3 as u32) {
                    return Some(ParsedDate {
                        year: *n1,
                        month: *n2 as u32,
                        day: *n3 as u32,
                        start: *s1,
                        end: *e3,
                        doubtful: false,
                    });
                }
                // DMY: DD-MM-YYYY or DD-MM-YY
                if *l1 <= 2 && *l2 <= 2 && (*l3 == 4 || *l3 == 2) {
                    let (y, two_digit) = expand_year(*n3);
                    if valid_ymd(y, *n2 as u32, *n1 as u32) {
                        return Some(ParsedDate {
                            year: y,
                            month: *n2 as u32,
                            day: *n1 as u32,
                            start: *s1,
                            end: *e3,
                            doubtful: two_digit,
                        });
                    }
                    // Swapped MDY fallback when month > 12 and day <= 12
                    if *n2 > 12 && *n1 <= 12 && valid_ymd(y, *n1 as u32, *n2 as u32) {
                        return Some(ParsedDate {
                            year: y,
                            month: *n1 as u32,
                            day: *n2 as u32,
                            start: *s1,
                            end: *e3,
                            doubtful: true,
                        });
                    }
                }
            }
        }
    }

    // Pass 2: Textual month: "DD Month YYYY" (e.g., "21 Agustus 2000", "21-Agt-2000", "21st Aug. 2000")
    // or "Month DD, YYYY" (e.g., "August 5, 2009")
    for i in 0..toks.len() {
        let Tok::Word { text: ref w, start: ws, .. } = toks[i] else {
            continue;
        };
        let Some(month) = month_from_word(w) else {
            continue;
        };

        // Case A: Num before Word, Num after Word ("21 Agustus 2000")
        let mut prev_num = None;
        for back in 1..=2 {
            if i >= back {
                match &toks[i - back] {
                    Tok::Num { val, len, start, .. } if *len <= 2 => {
                        prev_num = Some((*val, *start));
                        break;
                    }
                    Tok::Sep { .. } => continue,
                    Tok::Word { text: suf, .. }
                        if matches!(suf.to_lowercase().as_str(), "st" | "nd" | "rd" | "th") =>
                    {
                        continue;
                    }
                    _ => break,
                }
            }
        }
        let mut next_num = None;
        for fwd in 1..=2 {
            if let Some(t) = toks.get(i + fwd) {
                match t {
                    Tok::Num { val, len, end, .. } if *len == 4 || *len == 2 => {
                        next_num = Some((*val, *len, *end));
                        break;
                    }
                    Tok::Sep { .. } => continue,
                    _ => break,
                }
            }
        }
        if let (Some((d, start)), Some((y_raw, _, end))) = (prev_num, next_num) {
            let (y, two_digit) = expand_year(y_raw);
            if valid_ymd(y, month, d as u32) {
                return Some(ParsedDate {
                    year: y,
                    month,
                    day: d as u32,
                    start,
                    end,
                    doubtful: two_digit,
                });
            }
        }

        // Case B: Word then Day then Year ("August 5, 2009")
        let mut nums_after: Vec<(i32, usize, usize)> = Vec::new();
        for fwd in 1..=4 {
            if let Some(t) = toks.get(i + fwd) {
                match t {
                    Tok::Num { val, len, end, .. } => {
                        nums_after.push((*val, *len, *end));
                        if nums_after.len() == 2 {
                            break;
                        }
                    }
                    Tok::Sep { .. } => continue,
                    _ => break,
                }
            }
        }
        if nums_after.len() == 2 {
            let (d, dl, _) = nums_after[0];
            let (y_raw, yl, end) = nums_after[1];
            if dl <= 2 && (yl == 4 || yl == 2) {
                let (y, two_digit) = expand_year(y_raw);
                if valid_ymd(y, month, d as u32) {
                    return Some(ParsedDate {
                        year: y,
                        month,
                        day: d as u32,
                        start: ws,
                        end,
                        doubtful: two_digit,
                    });
                }
            }
        }
    }

    None
}

pub fn format_date(year: i32, month: u32, day: u32, template: &str) -> String {
    if !(1..=12).contains(&month) {
        return format!("{:02}/{:02}/{:04}", day, month, year);
    }
    let m_idx = (month - 1) as usize;
    let bulan = MONTHS_ID[m_idx];
    let bln = MONTHS_SHORT[m_idx];
    template
        .replace("{yyyy}", &format!("{:04}", year))
        .replace("{dd}", &format!("{:02}", day))
        .replace("{mm}", &format!("{:02}", month))
        .replace("{d}", &format!("{}", day))
        .replace("{BULAN}", &bulan.to_uppercase())
        .replace("{bulan}", bulan)
        .replace("{BLN}", &bln.to_uppercase())
        .replace("{bln}", bln)
}

fn is_pure_iso_or_excel_date(raw: &str, is_excel_date: bool) -> Option<(i32, u32, u32)> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    let p = parse_date(t)?;
    if p.start == 0 && p.end == t.len() && (is_excel_date || t.len() >= 10 && t.as_bytes()[4] == b'-') {
        Some((p.year, p.month, p.day))
    } else {
        None
    }
}

fn is_pure_numeric_text_date_day_gt_12(raw: &str, is_excel_date: bool) -> bool {
    if is_excel_date {
        return false;
    }
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    let toks = tokenize(t);
    if toks.len() != 5 {
        return false;
    }
    if let (
        Tok::Num { val: n1, len: l1, .. },
        Tok::Sep { ch: s1 },
        Tok::Num { val: n2, len: l2, .. },
        Tok::Sep { ch: s2 },
        Tok::Num { len: l3, .. },
    ) = (&toks[0], &toks[1], &toks[2], &toks[3], &toks[4])
    {
        matches!(s1, '-' | '/' | '.')
            && matches!(s2, '-' | '/' | '.')
            && *l1 <= 2
            && *l2 <= 2
            && (*l3 == 4 || *l3 == 2)
            && *n1 > 12
            && *n1 <= 31
            && *n2 >= 1
            && *n2 <= 12
    } else {
        false
    }
}

pub fn detect_swapped_dates(raw_values: &[String], is_excel_date: &[bool]) -> bool {
    let mut text_gt12 = 0usize;
    let mut text_le12 = 0usize;
    let mut excel_swappable = 0usize;

    for (i, raw) in raw_values.iter().enumerate() {
        let is_xl = is_excel_date.get(i).copied().unwrap_or(false);
        if is_pure_numeric_text_date_day_gt_12(raw, is_xl) {
            text_gt12 += 1;
        } else if !is_xl {
            let t = raw.trim();
            let toks = tokenize(t);
            if toks.len() == 5 {
                if let (
                    Tok::Num { val: n1, len: l1, .. },
                    Tok::Sep { .. },
                    Tok::Num { val: n2, len: l2, .. },
                    Tok::Sep { .. },
                    Tok::Num { len: l3, .. },
                ) = (&toks[0], &toks[1], &toks[2], &toks[3], &toks[4])
                {
                    if *l1 <= 2 && *l2 <= 2 && (*l3 == 4 || *l3 == 2) && *n1 <= 12 && *n2 <= 12 {
                        text_le12 += 1;
                    }
                }
            }
        }
        if let Some((_, m, d)) = is_pure_iso_or_excel_date(raw, is_xl) {
            if d <= 12 && d != m {
                excel_swappable += 1;
            }
        }
    }

    // Signature: multiple d/m/y text dates with day > 12 (with at most very few stray
    // ambiguous text dates, e.g. 1-2 rows accidentally prefixed with an apostrophe) alongside
    // Excel real date cells whose day <= 12 and day != month.
    text_gt12 >= 2 && excel_swappable >= 1 && text_le12 <= 2 && text_gt12 >= text_le12 * 2
}

pub fn process_date_column(
    raw_values: &[String],
    is_excel_date: &[bool],
    template: &str,
    swap_day_month: bool,
    manual_edits: &HashMap<usize, String>,
) -> DateColumnResult {
    let active = !template.trim().is_empty();
    let suspect_swap = detect_swapped_dates(raw_values, is_excel_date);
    let eff_template = if active { template } else { "{dd}/{mm}/{yyyy}" };

    let mut rows = Vec::with_capacity(raw_values.len());
    let mut counts = DateCounts::default();

    for (ri, raw) in raw_values.iter().enumerate() {
        if let Some(edited) = manual_edits.get(&ri) {
            let formatted = if active {
                if let Some(p) = parse_date(edited) {
                    let rep = format_date(p.year, p.month, p.day, template);
                    format!("{}{}{}", &edited[..p.start], rep, &edited[p.end..])
                } else {
                    edited.clone()
                }
            } else {
                edited.clone()
            };
            counts.manual += 1;
            rows.push(DateRowResult {
                original: raw.clone(),
                formatted,
                status: DateStatus::Manual,
            });
            continue;
        }

        if !active && !suspect_swap {
            rows.push(DateRowResult {
                original: raw.clone(),
                formatted: raw.clone(),
                status: DateStatus::None,
            });
            continue;
        }

        if raw.trim().is_empty() {
            rows.push(DateRowResult {
                original: raw.clone(),
                formatted: String::new(),
                status: DateStatus::None,
            });
            continue;
        }

        let is_xl = is_excel_date.get(ri).copied().unwrap_or(false);
        match parse_date(raw) {
            Some(p) => {
                let swap_cand = suspect_swap
                    && is_pure_iso_or_excel_date(raw, is_xl).is_some()
                    && p.day <= 12
                    && p.day != p.month;

                if swap_cand && swap_day_month && valid_ymd(p.year, p.day, p.month) {
                    let rep = format_date(p.year, p.day, p.month, eff_template);
                    let formatted = format!("{}{}{}", &raw[..p.start], rep, &raw[p.end..]);
                    counts.ditukar += 1;
                    rows.push(DateRowResult {
                        original: raw.clone(),
                        formatted,
                        status: DateStatus::Ditukar,
                    });
                } else if !active {
                    let status = if swap_cand {
                        counts.curiga += 1;
                        DateStatus::Curiga
                    } else {
                        DateStatus::None
                    };
                    rows.push(DateRowResult {
                        original: raw.clone(),
                        formatted: raw.clone(),
                        status,
                    });
                } else {
                    let rep = format_date(p.year, p.month, p.day, template);
                    let formatted = format!("{}{}{}", &raw[..p.start], rep, &raw[p.end..]);
                    let status = if swap_cand {
                        counts.curiga += 1;
                        DateStatus::Curiga
                    } else if p.doubtful {
                        counts.ragu += 1;
                        DateStatus::Ragu
                    } else {
                        counts.ok += 1;
                        DateStatus::Ok
                    };
                    rows.push(DateRowResult {
                        original: raw.clone(),
                        formatted,
                        status,
                    });
                }
            }
            None => {
                if active {
                    counts.gagal += 1;
                    rows.push(DateRowResult {
                        original: raw.clone(),
                        formatted: raw.clone(),
                        status: DateStatus::Gagal,
                    });
                } else {
                    rows.push(DateRowResult {
                        original: raw.clone(),
                        formatted: raw.clone(),
                        status: DateStatus::None,
                    });
                }
            }
        }
    }

    counts.needs_check = counts.ragu + counts.gagal + counts.curiga;
    DateColumnResult {
        rows,
        counts,
        suspect_swap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pick_date_column_detects_indonesian_birth_date_headers() {
        assert_eq!(
            pick_date_column(&["No".into(), "Nama".into(), "Tanggal Lahir".into()]),
            Some(2)
        );
        assert_eq!(
            pick_date_column(&["Nama".into(), "TTL".into(), "Kelas".into()]),
            Some(1)
        );
        assert_eq!(
            pick_date_column(&["Nama".into(), "Tgl. Lahir".into()]),
            Some(1)
        );
        assert_eq!(
            pick_date_column(&["No".into(), "Nama".into(), "Kelas".into()]),
            None
        );
        // Standalone "Tanggal Lahir" must beat combined "Tempat, Tanggal Lahir" even if later
        assert_eq!(
            pick_date_column(&[
                "Nama".into(),
                "Tempat, Tanggal Lahir".into(),
                "Tanggal Lahir".into()
            ]),
            Some(2)
        );
        assert_eq!(
            pick_date_column(&["Nama".into(), "Tempat Lahir".into()]),
            None
        );
    }

    #[test]
    fn test_parse_and_format_date_indonesian_english_and_embedded_city() {
        let p = parse_date("Makassar, 21-08-2000").unwrap();
        assert_eq!((p.year, p.month, p.day), (2000, 8, 21));
        assert_eq!(&"Makassar, 21-08-2000"[p.start..p.end], "21-08-2000");

        let p2 = parse_date("17 Pebruari 2008").unwrap();
        assert_eq!((p2.year, p2.month, p2.day), (2008, 2, 17));

        let p2b = parse_date("21 Agst 2008").unwrap();
        assert_eq!((p2b.year, p2b.month, p2b.day), (2008, 8, 21));

        let p3 = parse_date("2008-08-17").unwrap();
        assert_eq!((p3.year, p3.month, p3.day), (2008, 8, 17));

        let p4 = parse_date("August 5, 2009").unwrap();
        assert_eq!((p4.year, p4.month, p4.day), (2009, 8, 5));

        assert_eq!(
            format_date(2000, 8, 21, "{d} {bulan} {yyyy}"),
            "21 Agustus 2000"
        );
        assert_eq!(
            format_date(2000, 8, 21, "{d} {BULAN} {yyyy}"),
            "21 AGUSTUS 2000"
        );
        assert_eq!(
            format_date(2000, 8, 21, "{d} {bln} {yyyy}"),
            "21 Agt 2000"
        );
        assert_eq!(
            format_date(2000, 8, 21, "{dd}/{mm}/{yyyy}"),
            "21/08/2000"
        );
    }

    #[test]
    fn test_detect_and_swap_excel_day_month_bug() {
        let raw = vec![
            "21/08/2008".into(),
            "25/09/2008".into(),
            "18/07/2008".into(),
            "2008-05-08".into(),
            "2008-03-11".into(),
        ];
        let is_excel = vec![false, false, false, true, true];
        assert!(detect_swapped_dates(&raw, &is_excel));

        let res = process_date_column(
            &raw,
            &is_excel,
            "{d} {bulan} {yyyy}",
            false,
            &HashMap::new(),
        );
        assert!(res.suspect_swap);
        assert_eq!(res.rows[0].formatted, "21 Agustus 2008");
        assert_eq!(res.rows[3].status, DateStatus::Curiga);
        assert_eq!(res.counts.curiga, 2);

        let res_swapped = process_date_column(
            &raw,
            &is_excel,
            "{d} {bulan} {yyyy}",
            true,
            &HashMap::new(),
        );
        assert_eq!(res_swapped.rows[3].formatted, "5 Agustus 2008");
        assert_eq!(res_swapped.rows[3].status, DateStatus::Ditukar);
        assert_eq!(res_swapped.rows[4].formatted, "3 November 2008");

        // Tolerates 1 stray ambiguous text cell (e.g. apostrophe-prefixed '05/05/2008)
        let raw_with_stray = vec![
            "21/08/2008".into(),
            "25/09/2008".into(),
            "18/07/2008".into(),
            "05/05/2008".into(),
            "2008-05-08".into(),
        ];
        let xl_with_stray = vec![false, false, false, false, true];
        assert!(detect_swapped_dates(&raw_with_stray, &xl_with_stray));

        // Does NOT false-positive when many ambiguous dates are plain text (uniform text sheet)
        let raw_mostly_text = vec![
            "21/08/2008".into(),
            "25/09/2008".into(),
            "05/05/2008".into(),
            "06/07/2008".into(),
            "04/08/2008".into(),
            "2008-05-08".into(),
        ];
        let xl_mostly_text = vec![false, false, false, false, false, true];
        assert!(!detect_swapped_dates(&raw_mostly_text, &xl_mostly_text));
    }

    #[test]
    fn test_process_date_column_preserves_city_prefix_and_handles_manual_edit() {
        let raw = vec!["Makassar, 21-08-2000".into(), "tidak valid".into()];
        let is_excel = vec![false, false];
        let mut manual = HashMap::new();
        manual.insert(1usize, "12-03-2001".to_string());
        let res = process_date_column(&raw, &is_excel, "{d} {bulan} {yyyy}", false, &manual);
        assert_eq!(res.rows[0].formatted, "Makassar, 21 Agustus 2000");
        assert_eq!(res.rows[0].status, DateStatus::Ok);
        assert_eq!(res.rows[1].formatted, "12 Maret 2001");
        assert_eq!(res.rows[1].status, DateStatus::Manual);
    }
}
