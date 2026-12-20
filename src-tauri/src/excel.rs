use crate::dates::pick_date_column;
use crate::photos::strip_windows_verbatim;
use crate::state::normalize_name;
use calamine::{Data, Reader};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct SheetData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub row_is_excel_date: Vec<Vec<bool>>,
    pub row_norm: Vec<String>,
    pub name_col: usize,
    pub date_col: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct ParsedWorkbook {
    pub file_name: String,
    pub file_path: String,
    pub excel_base: String,
    pub sheet_names: Vec<String>,
    pub sheets: Vec<Vec<Vec<String>>>,
    pub sheet_is_excel_date: Vec<Vec<Vec<bool>>>,
}

fn first_word_lower(s: &str) -> String {
    s.trim()
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn looks_like_header_kw(cell: &str) -> bool {
    let v = cell.trim();
    if v.is_empty() || v.chars().count() > 30 || v.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    matches!(
        first_word_lower(v).as_str(),
        "nama" | "name" | "siswa" | "murid" | "guru" | "peserta"
    )
}

fn is_pure_number(cell: &str) -> bool {
    let v = cell.trim();
    !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') && v.chars().any(|c| c.is_ascii_digit())
}

fn score_name_header(h: &str) -> u8 {
    let lower = h.trim().to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let joined = words.join(" ");
    let mut s = 0u8;
    if joined.contains("nama siswa")
        || joined.contains("nama murid")
        || joined.contains("nama guru")
        || joined.contains("nama peserta")
        || joined.contains("nama anak")
        || joined.contains("nama lengkap")
    {
        s = 4;
    } else if joined == "nama" || joined == "name" {
        s = 3;
    } else if joined.contains("nama")
        || joined.contains("name")
        || joined.contains("siswa")
        || joined.contains("murid")
    {
        s = 2;
    }
    if joined.contains("kelas")
        || joined.contains("sekolah")
        || joined.contains("mapel")
        || joined.contains("mata pelajaran")
        || joined.contains("ruang")
        || joined.contains("jurusan")
        || joined.contains("wali")
    {
        s = s.min(1);
    }
    s
}

pub fn apply_sheet_aoa(aoa: Vec<Vec<String>>) -> SheetData {
    apply_sheet_aoa_with_dates(aoa, Vec::new())
}

pub fn apply_sheet_aoa_with_dates(
    aoa: Vec<Vec<String>>,
    raw_dates: Vec<Vec<bool>>,
) -> SheetData {
    let mut paired: Vec<(Vec<String>, Vec<bool>)> = aoa
        .into_iter()
        .enumerate()
        .filter(|(_, r)| r.iter().any(|c| !c.trim().is_empty()))
        .map(|(idx, r)| {
            let d = raw_dates.get(idx).cloned().unwrap_or_default();
            (r, d)
        })
        .collect();

    if paired.is_empty() {
        return SheetData {
            headers: Vec::new(),
            rows: Vec::new(),
            row_is_excel_date: Vec::new(),
            row_norm: Vec::new(),
            name_col: 0,
            date_col: None,
        };
    }

    // Only look for a real header in rows 1..5 when row 0 looks like a report banner
    // (<= 1 non-empty cell, or no header keyword & fewer non-empty cells than candidate row).
    let non_empty_0 = paired[0].0.iter().filter(|c| !c.trim().is_empty()).count();
    let row0_has_kw = paired[0].0.iter().any(|c| looks_like_header_kw(c));
    if !row0_has_kw {
        let limit = paired.len().min(5);
        for hi in 1..limit {
            let non_empty_hi = paired[hi].0.iter().filter(|c| !c.trim().is_empty()).count();
            let hi_has_kw = paired[hi].0.iter().any(|c| looks_like_header_kw(c));
            let hi_has_pure_num = paired[hi].0.iter().any(|c| is_pure_number(c));
            if non_empty_hi >= 2
                && hi_has_kw
                && !hi_has_pure_num
                && (non_empty_0 <= 1 || non_empty_0 < non_empty_hi)
            {
                paired = paired.split_off(hi);
                break;
            }
        }
    }

    // Trim trailing completely empty columns based on max non-empty column across all rows
    let max_cols = paired
        .iter()
        .map(|(r, _)| {
            r.iter()
                .rposition(|c| !c.trim().is_empty())
                .map(|i| i + 1)
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0);

    if max_cols == 0 {
        return SheetData {
            headers: Vec::new(),
            rows: Vec::new(),
            row_is_excel_date: Vec::new(),
            row_norm: Vec::new(),
            name_col: 0,
            date_col: None,
        };
    }

    let mut seen_h: HashMap<String, usize> = HashMap::new();
    let mut headers = Vec::with_capacity(max_cols);
    for i in 0..max_cols {
        let raw = paired[0].0.get(i).map(|s| s.trim()).unwrap_or("");
        let base = if raw.is_empty() {
            format!("Kolom {}", i + 1)
        } else {
            raw.to_string()
        };
        let count = seen_h.entry(base.clone()).or_insert(0);
        *count += 1;
        let final_name = if *count > 1 {
            format!("{} ({})", base, *count)
        } else {
            base
        };
        headers.push(final_name);
    }

    let mut rows = Vec::with_capacity(paired.len().saturating_sub(1));
    let mut row_is_excel_date = Vec::with_capacity(paired.len().saturating_sub(1));
    for (r, d) in paired.iter().skip(1) {
        let mut out = Vec::with_capacity(headers.len());
        let mut out_d = Vec::with_capacity(headers.len());
        for i in 0..headers.len() {
            out.push(r.get(i).map(|s| s.trim().to_string()).unwrap_or_default());
            out_d.push(d.get(i).copied().unwrap_or(false));
        }
        rows.push(out);
        row_is_excel_date.push(out_d);
    }

    let mut best_col: Option<usize> = None;
    let mut best_score = 0u8;
    for (i, h) in headers.iter().enumerate() {
        let s = score_name_header(h);
        if s > best_score {
            best_score = s;
            best_col = Some(i);
        }
    }
    let name_col = best_col.unwrap_or(0);
    let date_col = pick_date_column(&headers);
    let row_norm: Vec<String> = rows
        .iter()
        .map(|r| normalize_name(r.get(name_col).map(|s| s.as_str()).unwrap_or("")))
        .collect();

    SheetData {
        headers,
        rows,
        row_is_excel_date,
        row_norm,
        name_col,
        date_col,
    }
}

fn decode_text_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let (cow, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        return cow.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let (cow, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        return cow.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
            cow.into_owned()
        }
    }
}

fn detect_csv_delimiter(text: &str) -> u8 {
    let mut commas = 0usize;
    let mut semis = 0usize;
    let mut tabs = 0usize;
    for line in text.lines().filter(|l| !l.trim().is_empty()).take(15) {
        let mut in_quotes = false;
        for ch in line.chars() {
            if ch == '"' {
                in_quotes = !in_quotes;
            } else if !in_quotes {
                match ch {
                    ',' => commas += 1,
                    ';' => semis += 1,
                    '\t' => tabs += 1,
                    _ => {}
                }
            }
        }
    }
    if tabs > commas && tabs > semis {
        b'\t'
    } else if semis > commas && semis > 0 {
        b';'
    } else {
        b','
    }
}

pub fn parse_csv_bytes(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let text = decode_text_bytes(bytes);
    let delim = detect_csv_delimiter(&text);
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delim)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| format!("Gagal membaca baris CSV: {}", e))?;
        rows.push(rec.iter().map(|s| s.to_string()).collect());
    }
    Ok(rows)
}

fn format_calamine_cell(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.is_finite() && f.fract().abs() < 1e-9 && f.abs() < 1e15 {
                format!("{}", f.round() as i64)
            } else {
                format!("{}", f)
            }
        }
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Data::DateTime(dt) => {
            let serial = dt.as_f64();
            format_excel_serial_date(serial)
        }
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(_) => String::new(),
    }
}

fn format_excel_serial_date(serial: f64) -> String {
    if !serial.is_finite() || serial < 1.0 || serial > 2_958_465.0 {
        return format!("{}", serial);
    }
    // Excel 1900 date system: serial 1 = 1900-01-01, serial 60 = 1900-02-29 bug
    let days = serial.floor() as i64;
    if days <= 0 {
        return format!("{}", serial);
    }
    let adjusted = if days >= 60 { days - 2 } else { days - 1 };
    // Convert days since 1900-01-01 to Gregorian (Y, M, D) via Howard Hinnant's civil_from_days
    // 1900-01-01 is -25567 days from 1970-01-01
    let z = adjusted - 25567 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{:02}/{:02}/{:04}", d, m, year)
}

type ParsedSheets = (Vec<String>, Vec<Vec<Vec<String>>>, Vec<Vec<Vec<bool>>>);

fn parse_with_calamine(path: &Path) -> Result<ParsedSheets, String> {
    let mut wb = calamine::open_workbook_auto(path)
        .map_err(|e| format!("File Excel rusak atau formatnya salah ({}).", e))?;
    let names = wb.sheet_names();
    if names.is_empty() {
        return Err("File ini tidak memiliki sheet.".to_string());
    }
    let mut sheets = Vec::with_capacity(names.len());
    let mut date_flags = Vec::with_capacity(names.len());
    for name in &names {
        let range = wb
            .worksheet_range(name)
            .map_err(|e| format!("Gagal membaca sheet '{}': {}", name, e))?;
        let mut aoa = Vec::with_capacity(range.height());
        let mut flags = Vec::with_capacity(range.height());
        for row in range.rows() {
            aoa.push(row.iter().map(format_calamine_cell).collect());
            flags.push(row.iter().map(|c| matches!(c, Data::DateTime(_))).collect());
        }
        sheets.push(aoa);
        date_flags.push(flags);
    }
    Ok((names, sheets, date_flags))
}

fn is_date_format_code(code: &str) -> bool {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("general") || trimmed == "@" {
        return false;
    }
    // Strip quoted literals "...", bracketed locale/color tags [...], and escaped chars
    let mut has_d = false;
    let mut has_m = false;
    let mut has_y = false;
    let mut in_quote = false;
    let mut in_bracket = false;
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quote {
            if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        if in_bracket {
            if ch == ']' {
                in_bracket = false;
            }
            continue;
        }
        match ch {
            '"' => in_quote = true,
            '[' => in_bracket = true,
            '\\' | '_' | '*' => {
                let _ = chars.next();
            }
            'd' | 'D' => has_d = true,
            'm' | 'M' => has_m = true,
            'y' | 'Y' => has_y = true,
            _ => {}
        }
    }
    let count = usize::from(has_d) + usize::from(has_m) + usize::from(has_y);
    count >= 2
}

fn is_date_num_fmt_id(id: u32) -> bool {
    matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58)
}

fn format_umya_cell(sheet: &umya_spreadsheet::Worksheet, col: u32, row: u32) -> (String, bool) {
    let raw = sheet.get_value((col, row));
    if raw.is_empty() {
        return (String::new(), false);
    }
    let style = sheet.get_style((col, row));
    if let Some(nf) = style.get_number_format() {
        let code = nf.get_format_code().trim();
        let fmt_id = *nf.get_number_format_id();
        if code.len() >= 2 && code.bytes().all(|b| b == b'0') {
            if let Ok(f) = raw.trim().parse::<f64>() {
                if f.is_finite() && f.fract().abs() < 1e-9 && f >= 0.0 {
                    return (
                        format!("{:0width$}", f.round() as u64, width = code.len()),
                        false,
                    );
                }
            }
        }
        if is_date_format_code(code) || is_date_num_fmt_id(fmt_id) {
            if let Ok(serial) = raw.trim().parse::<f64>() {
                if serial.is_finite() && (1.0..=100_000.0).contains(&serial) {
                    return (format_excel_serial_date(serial), true);
                }
            }
        }
    }
    (sheet.get_formatted_value((col, row)), false)
}

const MAX_PARSED_COLS: u32 = 500;

fn parse_with_umya(path: &Path) -> Result<ParsedSheets, String> {
    let p_owned = path.to_path_buf();
    let book = std::panic::catch_unwind(move || umya_spreadsheet::reader::xlsx::read(&p_owned))
        .map_err(|_| "Parser XLSX utama mengalami error internal, mencoba parser cadangan.".to_string())?
        .map_err(|e| format!("Gagal membaca XLSX: {}", e))?;
    let count = book.get_sheet_count();
    if count == 0 {
        return Err("File ini tidak memiliki sheet.".to_string());
    }
    let mut names = Vec::with_capacity(count);
    let mut sheets = Vec::with_capacity(count);
    let mut sheet_dates = Vec::with_capacity(count);
    for idx in 0..count {
        let Some(sheet) = book.get_sheet(&idx) else {
            continue;
        };
        names.push(sheet.get_name().to_string());

        // Truly sparse row map: even if a stray cell exists at row 1,048,576,
        // we only materialize rows that actually contain non-empty values!
        let mut by_row: BTreeMap<u32, Vec<(u32, String, bool)>> = BTreeMap::new();
        for cell in sheet.get_cell_collection() {
            let coord = cell.get_coordinate();
            let c = *coord.get_col_num();
            let r = *coord.get_row_num();
            if c == 0 || r == 0 || c > MAX_PARSED_COLS {
                continue;
            }
            let (val, is_date) = format_umya_cell(sheet, c, r);
            if !val.trim().is_empty() {
                by_row.entry(r).or_default().push((c, val, is_date));
            }
        }
        if by_row.is_empty() {
            sheets.push(Vec::new());
            sheet_dates.push(Vec::new());
            continue;
        }
        let mut aoa = Vec::with_capacity(by_row.len());
        let mut flags = Vec::with_capacity(by_row.len());
        for (_, row_cells) in by_row {
            let row_max_c = row_cells.iter().map(|(c, _, _)| *c).max().unwrap_or(0) as usize;
            let mut row_vals = vec![String::new(); row_max_c];
            let mut row_flags = vec![false; row_max_c];
            for (c, val, is_date) in row_cells {
                let ci = (c - 1) as usize;
                if ci < row_max_c {
                    row_vals[ci] = val;
                    row_flags[ci] = is_date;
                }
            }
            aoa.push(row_vals);
            flags.push(row_flags);
        }
        sheets.push(aoa);
        sheet_dates.push(flags);
    }
    Ok((names, sheets, sheet_dates))
}

fn is_sharing_violation(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(32) | Some(33))
}

pub fn parse_excel_file(path: &Path) -> Result<ParsedWorkbook, String> {
    if !path.is_file() {
        return Err("File Excel tidak ditemukan.".to_string());
    }
    if let Err(e) = File::open(path) {
        if is_sharing_violation(&e) {
            return Err(
                "File sedang terbuka di Microsoft Excel atau aplikasi lain. Tutup dulu file tersebut lalu coba pilih lagi."
                    .to_string(),
            );
        }
        return Err(format!("File data tidak bisa dibuka: {}", e));
    }
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data.xlsx".to_string());
    let excel_base = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data-merge".to_string());
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let (sheet_names, sheets, sheet_is_excel_date) = match ext.as_str() {
        "csv" | "txt" => {
            let bytes = fs::read(path).map_err(|e| {
                if is_sharing_violation(&e) {
                    "File sedang terbuka di aplikasi lain. Tutup dulu file tersebut lalu coba lagi."
                        .to_string()
                } else {
                    format!("File teks/CSV tidak bisa dibaca: {}", e)
                }
            })?;
            let aoa = parse_csv_bytes(&bytes)?;
            let flags = aoa.iter().map(|r| vec![false; r.len()]).collect();
            let label = if ext == "txt" { "TXT" } else { "CSV" };
            (vec![label.to_string()], vec![aoa], vec![flags])
        }
        "xlsx" | "xlsm" => match parse_with_umya(path) {
            Ok(res) if res.1.iter().any(|s| !s.is_empty()) => res,
            _ => {
                let p_owned = path.to_path_buf();
                std::panic::catch_unwind(move || parse_with_calamine(&p_owned))
                    .map_err(|_| "File Excel tidak bisa dibaca (struktur internal rusak).".to_string())??
            }
        },
        "xls" => {
            let p_owned = path.to_path_buf();
            std::panic::catch_unwind(move || parse_with_calamine(&p_owned))
                .map_err(|_| "File XLS tidak bisa dibaca (struktur internal rusak).".to_string())??
        }
        _ => {
            return Err(
                "Format file tidak didukung. Gunakan .xlsx, .xls, .xlsm, .csv, atau .txt."
                    .to_string(),
            )
        }
    };

    if sheet_names.is_empty() {
        return Err("File ini tidak memiliki sheet.".to_string());
    }

    Ok(ParsedWorkbook {
        file_name,
        file_path: strip_windows_verbatim(path),
        excel_base,
        sheet_names,
        sheets,
        sheet_is_excel_date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_apply_aoa_does_not_drop_header_when_row1_has_guru_matematika() {
        let aoa = vec![
            vec!["Nama".into(), "Jabatan".into()],
            vec!["Ahmad Fauzi".into(), "Guru Matematika".into()],
        ];
        let data = apply_sheet_aoa(aoa);
        assert_eq!(data.headers, vec!["Nama", "Jabatan"]);
        assert_eq!(data.rows.len(), 1);
        assert_eq!(data.rows[0][0], "Ahmad Fauzi");
        assert_eq!(data.name_col, 0);
    }

    #[test]
    fn test_apply_aoa_skips_report_title_row() {
        let aoa = vec![
            vec!["DAFTAR SISWA KELAS 9".into(), "".into(), "".into()],
            vec!["No".into(), "Nama Siswa".into(), "Kelas".into()],
            vec!["1".into(), "Budi".into(), "9A".into()],
        ];
        let data = apply_sheet_aoa(aoa);
        assert_eq!(data.headers, vec!["No", "Nama Siswa", "Kelas"]);
        assert_eq!(data.rows.len(), 1);
        assert_eq!(data.rows[0][1], "Budi");
        assert_eq!(data.name_col, 1);
    }

    #[test]
    fn test_apply_aoa_deduplicates_headers_and_prefers_nama_siswa_over_nama_kelas() {
        let aoa = vec![
            vec![
                "Nama Kelas".into(),
                "Nama Siswa".into(),
                "".into(),
                "Nilai".into(),
                "Nilai".into(),
            ],
            vec!["9A".into(), "Dewi".into(), "x".into(), "90".into(), "95".into()],
        ];
        let data = apply_sheet_aoa(aoa);
        assert_eq!(
            data.headers,
            vec!["Nama Kelas", "Nama Siswa", "Kolom 3", "Nilai", "Nilai (2)"]
        );
        assert_eq!(data.name_col, 1);
    }

    #[test]
    fn test_parse_csv_semicolon_utf8_bom_and_windows1252() {
        let bom_csv = "\u{FEFF}No;Nama;Kota\r\n1;Budi;Makassar\r\n".as_bytes();
        let rows = parse_csv_bytes(bom_csv).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], vec!["No", "Nama", "Kota"]);
        assert_eq!(rows[1], vec!["1", "Budi", "Makassar"]);

        let win1252: &[u8] = b"Nama,Catatan\r\nBudi,Caf\xE9\r\n";
        let rows2 = parse_csv_bytes(win1252).unwrap();
        assert_eq!(rows2[1][1], "Café");
    }

    #[test]
    fn test_parse_xlsx_preserves_formatted_date_and_zero_padded_id() {
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.get_sheet_by_name_mut("Sheet1").unwrap();
        sheet.get_cell_mut("A1").set_value("No");
        sheet.get_cell_mut("B1").set_value("Nama");
        sheet.get_cell_mut("C1").set_value("Tanggal Lahir");

        sheet.get_cell_mut("A2").set_value_number(1);
        sheet
            .get_style_mut("A2")
            .get_number_format_mut()
            .set_format_code("0000");

        sheet.get_cell_mut("B2").set_value("Fatimah");

        // Excel serial date 39677 = 17 Aug 2008
        sheet.get_cell_mut("C2").set_value_number(39677);
        sheet
            .get_style_mut("C2")
            .get_number_format_mut()
            .set_format_code("dd/mm/yyyy");

        let tmp = NamedTempFile::with_suffix(".xlsx").unwrap();
        umya_spreadsheet::writer::xlsx::write(&book, tmp.path()).unwrap();

        let parsed = parse_excel_file(tmp.path()).unwrap();
        assert_eq!(parsed.sheet_names, vec!["Sheet1"]);
        let data = apply_sheet_aoa_with_dates(
            parsed.sheets[0].clone(),
            parsed.sheet_is_excel_date[0].clone(),
        );
        assert_eq!(data.rows.len(), 1);
        assert_eq!(data.rows[0][0], "0001");
        assert_eq!(data.rows[0][1], "Fatimah");
        assert_eq!(data.rows[0][2], "17/08/2008");
        assert_eq!(data.date_col, Some(2));
        assert!(!data.row_is_excel_date[0][0]);
        assert!(data.row_is_excel_date[0][2], "Excel serial date cell must be flagged");
    }

    #[test]
    fn test_parse_txt_tab_delimited_file_is_supported() {
        let tmp = NamedTempFile::with_suffix(".txt").unwrap();
        fs::write(tmp.path(), "Nama\tTanggal Lahir\r\nBudi\t21-08-2008\r\n").unwrap();
        let parsed = parse_excel_file(tmp.path()).unwrap();
        let data = apply_sheet_aoa_with_dates(
            parsed.sheets[0].clone(),
            parsed.sheet_is_excel_date[0].clone(),
        );
        assert_eq!(data.headers, vec!["Nama", "Tanggal Lahir"]);
        assert_eq!(data.rows, vec![vec!["Budi", "21-08-2008"]]);
        assert_eq!(data.date_col, Some(1));
        assert!(!data.row_is_excel_date[0][1]);
    }

    #[test]
    fn test_parse_csv_semicolon_with_title_banner_on_line_zero() {
        let csv_bytes = "Rekap Kelas 9, Semester 1\r\nNo;Nama;Mapel\r\n1;Budi;IPA\r\n".as_bytes();
        let rows = parse_csv_bytes(csv_bytes).unwrap();
        let data = apply_sheet_aoa(rows);
        assert_eq!(data.headers, vec!["No", "Nama", "Mapel"]);
        assert_eq!(data.rows.len(), 1);
        assert_eq!(data.rows[0], vec!["1", "Budi", "IPA"]);
    }

    #[test]
    fn test_parse_xlsx_sparse_ignores_formatted_distant_empty_cells() {
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.get_sheet_by_name_mut("Sheet1").unwrap();
        sheet.get_cell_mut("A1").set_value("Nama");
        sheet.get_cell_mut("B1").set_value("Kelas");
        sheet.get_cell_mut("A2").set_value("Ahmad");
        sheet.get_cell_mut("B2").set_value("9A");
        // Apply formatting to a distant empty cell (row 5000, col 50)
        sheet
            .get_style_mut((50, 5000))
            .get_number_format_mut()
            .set_format_code("0000");

        let tmp = NamedTempFile::with_suffix(".xlsx").unwrap();
        umya_spreadsheet::writer::xlsx::write(&book, tmp.path()).unwrap();

        let parsed = parse_excel_file(tmp.path()).unwrap();
        assert_eq!(parsed.sheets[0].len(), 2, "must not materialize 5000 empty rows");
        assert_eq!(parsed.sheets[0][0].len(), 2, "must not materialize 50 empty columns");
    }

    #[test]
    fn test_parse_xlsx_builtin_date_num_fmt_id_14() {
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.get_sheet_by_name_mut("Sheet1").unwrap();
        sheet.get_cell_mut("A1").set_value("Nama");
        sheet.get_cell_mut("B1").set_value("Tanggal Lahir");
        sheet.get_cell_mut("A2").set_value("Siti");
        sheet.get_cell_mut("B2").set_value_number(39677); // 17/08/2008
        sheet
            .get_style_mut("B2")
            .get_number_format_mut()
            .set_number_format_id(14);

        let tmp = NamedTempFile::with_suffix(".xlsx").unwrap();
        umya_spreadsheet::writer::xlsx::write(&book, tmp.path()).unwrap();

        let parsed = parse_excel_file(tmp.path()).unwrap();
        let data = apply_sheet_aoa_with_dates(
            parsed.sheets[0].clone(),
            parsed.sheet_is_excel_date[0].clone(),
        );
        assert_eq!(data.rows[0][1], "17/08/2008");
        assert!(data.row_is_excel_date[0][1], "built-in numFmtId=14 must be flagged as Excel date");
    }
}
