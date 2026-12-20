use datdetdot_lib::dates::{self, DateRowResult, DateStatus};
use datdetdot_lib::excel;
use datdetdot_lib::exporter::{self, ExportOptions, BUILTIN_PH_BYTES, BUILTIN_PH_NAME};
use datdetdot_lib::matcher;
use datdetdot_lib::photos;
use datdetdot_lib::state::{normalize_name, MatchEntry, MatchKind, PhotoEntry, PlaceholderState};
use image::{ImageFormat, Rgb, RgbImage};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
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

/// Device 1: Laptop sekolah spek rendah — 800 siswa + 850 foto di subfolder dalam,
/// 2 kolom tanggal ("Tempat, Tanggal Lahir" vs standalone "Tanggal Lahir"),
/// tanggal Excel US tertukar + 1 sel teks ambigu `'05/05/2008`, catatan kaki,
/// nama duplikat beda subfolder, __MACOSX, ._*, .jfif, .psd, dan hasil_merge di dalam folder foto.
#[test]
fn device_1_low_spec_school_laptop_800_students() {
    let dir = tempdir().unwrap();
    let photo_root = dir.path().join("Foto Angkatan 2026");
    let sub_a = photo_root.join("XII-A");
    let sub_b = photo_root.join("XII-B");
    let macosx = photo_root.join("__MACOSX");
    let old_out = photo_root.join("hasil_merge");
    for p in [&sub_a, &sub_b, &macosx, &old_out] {
        fs::create_dir_all(p).unwrap();
    }

    // Junk files that must be skipped
    fs::write(macosx.join("._Budi Santoso.jpg"), b"junk").unwrap();
    fs::write(sub_a.join("._Ahmad Fauzi.jpg"), b"junk").unwrap();
    fs::write(old_out.join(BUILTIN_PH_NAME), BUILTIN_PH_BYTES).unwrap();

    let mut book = umya_spreadsheet::new_file();
    let sheet = book.get_sheet_by_name_mut("Sheet1").unwrap();
    sheet.get_cell_mut("A1").set_value("No");
    sheet.get_cell_mut("B1").set_value("Nama Lengkap");
    sheet.get_cell_mut("C1").set_value("Tempat, Tanggal Lahir");
    sheet.get_cell_mut("D1").set_value("Tanggal Lahir");

    let first_names = [
        "Muhammad", "Ahmad", "Siti", "Putri", "Nur", "Andi", "Dewi", "Budi", "Rizky", "Aulia",
    ];
    let last_names = [
        "Fauzi", "Pratama", "Lestari", "Rahmawati", "Santoso", "Ramadhan", "Kusuma", "Hidayat",
    ];

    for i in 0..800usize {
        let r = (i + 2) as u32;
        let f = first_names[i % first_names.len()];
        let l = last_names[(i / first_names.len()) % last_names.len()];
        let code = format!("S{:03}", i + 1);
        let row_name = match i % 8 {
            0 => format!("Muhd. {} {}", l, code),
            1 => format!("Achmad {} {}", l, code),
            2 => format!("Dr. {} {} {}, S.Pd", f, l, code),
            _ => format!("{} {} {}", f, l, code),
        };
        sheet.get_cell_mut((1, r)).set_value(format!("{}", i + 1));
        sheet.get_cell_mut((2, r)).set_value(&row_name);
        sheet
            .get_cell_mut((3, r))
            .set_value("Makassar, tidak terstruktur");

        // US-locale swapped Excel date serials (day <= 12, month <= 12), plus 1 stray ambiguous text cell
        if i == 5 {
            sheet.get_cell_mut((4, r)).set_value("05/05/2008");
        } else if i % 10 < 5 {
            // Looks like Excel formatted date m/d/yyyy (e.g. 05/08/2008)
            let c = sheet.get_cell_mut((4, r));
            c.set_value_number(39576.0); // 2008-05-08 serial
            let style = sheet.get_style_mut((4, r));
            let nf = style.get_number_format_mut();
            nf.set_format_code("dd/mm/yyyy");
        } else {
            // Text Indonesian date with day > 12 (strong proof sheet uses DD/MM)
            sheet.get_cell_mut((4, r)).set_value("21/08/2008");
        }

        // Create matching photo on disk (mix jpg, png, jfif, psd, leading absensi number)
        let photo_base = match i % 8 {
            0 => format!("Muhammad {} {}", l, code),
            1 => format!("Ahmad {} {}", l, code),
            2 => format!("{} {} {}", f, l, code),
            _ => format!("{:02} {} {} {}", (i % 99) + 1, f, l, code),
        };
        let ext = match i % 20 {
            3 => "jfif",
            7 => "psd",
            11 => "png",
            _ => "jpg",
        };
        let target_dir = if i % 2 == 0 { &sub_a } else { &sub_b };
        fs::write(target_dir.join(format!("{}.{}", photo_base, ext)), b"img").unwrap();
    }

    // 50 extra unmatched photos (including duplicate basename across subfolders)
    for k in 0..25usize {
        fs::write(sub_a.join(format!("Cadangan {:02}.jpg", k)), b"extra").unwrap();
        fs::write(sub_b.join(format!("Cadangan {:02}.jpg", k)), b"extra").unwrap();
    }

    // Footnote rows at bottom
    sheet.get_cell_mut((2, 802)).set_value("Catatan: Cek ulang wali kelas");
    sheet.get_cell_mut((2, 803)).set_value("Total 800 siswa");

    let excel_path = dir.path().join("Biodata Siswa Sekolah.xlsx");
    umya_spreadsheet::writer::xlsx::write(&book, &excel_path).unwrap();

    let t0 = Instant::now();
    let parsed = excel::parse_excel_file(&excel_path).unwrap();
    let sd = excel::apply_sheet_aoa_with_dates(
        parsed.sheets[0].clone(),
        parsed.sheet_is_excel_date[0].clone(),
    );
    assert_eq!(
        sd.date_col,
        Some(3),
        "Standalone 'Tanggal Lahir' (col 3) must beat 'Tempat, Tanggal Lahir' (col 2)"
    );

    let raw_dates: Vec<String> = sd
        .rows
        .iter()
        .map(|r| r.get(3).cloned().unwrap_or_default())
        .collect();
    let date_flags: Vec<bool> = sd
        .row_is_excel_date
        .iter()
        .map(|r| r.get(3).copied().unwrap_or(false))
        .collect();
    let date_res = dates::process_date_column(
        &raw_dates,
        &date_flags,
        "{d} {bulan} {yyyy}",
        false,
        &HashMap::new(),
    );
    assert!(
        date_res.suspect_swap,
        "Swap detector must tolerate 1 stray ambiguous text cell '05/05/2008'!"
    );

    let scan = photos::scan_photo_paths(&[photo_root]);
    assert_eq!(scan.photos.len(), 850);
    assert!(
        !scan.photos.iter().any(|p| p.file_name == BUILTIN_PH_NAME),
        "hasil_merge/foto-kosong.jpg must be skipped"
    );

    let matches = matcher::run_matching(&sd.row_norm, &scan.photos, |_, _| {});
    // Note: Footnote rows are filtered by apply_sheet_to_core in lib.rs; here check all 800 student rows matched
    let student_matched = matches.iter().take(800).filter(|m| m.photo_id.is_some()).count();
    assert_eq!(
        student_matched, 800,
        "All 800 students (including Muhd/Achmad/Dr./S.Pd/.jfif/.psd) should match, got {}",
        student_matched
    );

    let auto = exporter::auto_write_merge_file(
        &excel_path,
        &parsed.excel_base,
        &parsed.sheet_names[0],
        parsed.sheet_names.len(),
        &sd.headers,
        &sd.rows,
        &matches,
        &scan.photos,
        &PlaceholderState::default(),
        "@Foto",
    )
    .unwrap();
    let elapsed = t0.elapsed();
    let text = decode_utf16le_bom(&fs::read(&auto.merge_path).unwrap());
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert!(lines.len() >= 801);
    assert!(lines[1].contains(".jpg") || lines[1].contains(".jfif") || lines[1].contains(".psd") || lines[1].contains(".png"));
    assert!(
        elapsed.as_secs_f64() < 15.0,
        "Device 1 end-to-end took too long: {:?}",
        elapsed
    );
    eprintln!(
        "[DEVICE 1] 800 siswa x 850 foto selesai dalam {:?} (suspect_swap={})",
        elapsed, date_res.suspect_swap
    );
}

/// Device 2: File kiriman dari MacBook ke Windows — NFD accented filenames,
/// CSV titik-koma encoding Windows-1252, TXT UTF-16LE tab, tanggal singkatan Indonesia.
#[test]
fn device_2_mac_to_windows_transfer_encodings_and_nfd() {
    let dir = tempdir().unwrap();
    let photo_dir = dir.path().join("Foto Mac");
    fs::create_dir_all(&photo_dir).unwrap();

    // NFD decomposed filename from macOS: "Café Éléonore.JPG.jpg"
    let nfd_name = "Cafe\u{0301} E\u{0301}le\u{0301}onore.JPG.jpg";
    fs::write(photo_dir.join(nfd_name), b"jpg").unwrap();
    fs::write(photo_dir.join("Rina Wulandari.jpg"), b"jpg").unwrap();

    // Semicolon CSV encoded in Windows-1252 (0xE9 = 'é', 0xC9 = 'É')
    let csv_path = dir.path().join("Data Mac.csv");
    let (cp1252_bytes, _, _) = encoding_rs::WINDOWS_1252.encode(
        "Nama;Tanggal Lahir;Motto\r\nCafé Éléonore;21 Agst 2008;Tetap semangat\r\nRina Wulandari;Makassar, 10 Septb 2007;Belajar terus\r\n",
    );
    fs::write(&csv_path, cp1252_bytes.as_ref()).unwrap();

    // Also test UTF-16LE tab-delimited .txt
    let txt_path = dir.path().join("Data Tab.txt");
    let txt_content = "Nama\tTanggal Lahir\r\nCafé Éléonore\t12 Oktb 2008\r\nRina Wulandari\t05 Nopb 2007\r\n";
    fs::write(&txt_path, exporter::encode_utf16le_bom(txt_content)).unwrap();

    let scan = photos::scan_photo_paths(&[photo_dir]);
    assert_eq!(scan.photos.len(), 2);

    // 1. Parse Windows-1252 CSV
    let csv_parsed = excel::parse_excel_file(&csv_path).unwrap();
    let csv_sd = excel::apply_sheet_aoa(csv_parsed.sheets[0].clone());
    assert_eq!(csv_sd.rows.len(), 2);
    assert_eq!(csv_sd.rows[0][0], "Café Éléonore");
    let csv_matches = matcher::run_matching(&csv_sd.row_norm, &scan.photos, |_, _| {});
    assert_eq!(
        csv_matches.iter().filter(|m| m.photo_id.is_some()).count(),
        2,
        "NFD Mac filename must match NFC Windows-1252 CSV row!"
    );

    let csv_dates_raw: Vec<String> = csv_sd.rows.iter().map(|r| r[1].clone()).collect();
    let csv_dates = dates::process_date_column(
        &csv_dates_raw,
        &vec![false; 2],
        "{d} {bulan} {yyyy}",
        false,
        &HashMap::new(),
    );
    assert_eq!(csv_dates.rows[0].formatted, "21 Agustus 2008");
    assert_eq!(csv_dates.rows[1].formatted, "Makassar, 10 September 2007");

    // 2. Parse UTF-16LE TXT
    let txt_parsed = excel::parse_excel_file(&txt_path).unwrap();
    let txt_sd = excel::apply_sheet_aoa(txt_parsed.sheets[0].clone());
    let txt_dates_raw: Vec<String> = txt_sd.rows.iter().map(|r| r[1].clone()).collect();
    let txt_dates = dates::process_date_column(
        &txt_dates_raw,
        &vec![false; 2],
        "{d} {bulan} {yyyy}",
        false,
        &HashMap::new(),
    );
    assert_eq!(txt_dates.rows[0].formatted, "12 Oktober 2008");
    assert_eq!(txt_dates.rows[1].formatted, "5 November 2007");
    eprintln!("[DEVICE 2] Mac NFD + CP1252 CSV + UTF-16LE TXT + Agst/Septb/Oktb/Nopb OK");
}

/// Device 3: PC kantor dengan nama file sangat panjang, 2 sheet berbagi prefix identik,
/// sheet bernama CON/NUL (reserved Windows), built-in numFmtId=14, dan tanda kutip ganjil.
#[test]
fn device_3_enterprise_long_paths_collisions_and_builtin_date_fmt() {
    let dir = tempdir().unwrap();
    let long_base = "Daftar_Biodata_Resmi_Siswa_SMA_Negeri_1_Percontohan_Tahun_Ajaran_2026_2027_Final";
    let excel_path = dir.path().join(format!("{}.xlsx", long_base));

    let mut book = umya_spreadsheet::new_file();
    let sheet_a_name = "Data Siswa Tahun Ajaran 2026-2027 Semester Ganjil Kelas A";
    let sheet_b_name = "Data Siswa Tahun Ajaran 2026-2027 Semester Ganjil Kelas B";

    // Rename default Sheet1 -> long sheet A
    book.get_sheet_by_name_mut("Sheet1")
        .unwrap()
        .set_name(sheet_a_name);
    {
        let s = book.get_sheet_by_name_mut(sheet_a_name).unwrap();
        s.get_cell_mut("A1").set_value("Nama");
        s.get_cell_mut("B1").set_value("Tanggal Lahir");
        s.get_cell_mut("C1").set_value("Motto");
        s.get_cell_mut("A2").set_value("Citra Lestari");
        let dc = s.get_cell_mut("B2");
        dc.set_value_number(39576.0); // 2008-05-08
        s.get_style_mut("B2")
            .get_number_format_mut()
            .set_number_format_id(14);
        s.get_cell_mut("C2").set_value("\"Maju terus pantang mundur");
    }
    book.new_sheet(sheet_b_name).unwrap();
    {
        let s = book.get_sheet_by_name_mut(sheet_b_name).unwrap();
        s.get_cell_mut("A1").set_value("Nama");
        s.get_cell_mut("A2").set_value("Dimas Saputra");
    }
    book.new_sheet("CON").unwrap();
    {
        let s = book.get_sheet_by_name_mut("CON").unwrap();
        s.get_cell_mut("A1").set_value("Nama");
        s.get_cell_mut("A2").set_value("Eka Putri");
    }
    umya_spreadsheet::writer::xlsx::write(&book, &excel_path).unwrap();

    let parsed = excel::parse_excel_file(&excel_path).unwrap();
    assert_eq!(parsed.sheet_names.len(), 3);

    let sd_a = excel::apply_sheet_aoa_with_dates(
        parsed.sheets[0].clone(),
        parsed.sheet_is_excel_date[0].clone(),
    );
    assert!(
        sd_a.row_is_excel_date[0][1],
        "Built-in numFmtId=14 must be detected as Excel date!"
    );

    let mut merge_paths = Vec::new();
    for (idx, sname) in parsed.sheet_names.iter().enumerate() {
        let sd = excel::apply_sheet_aoa_with_dates(
            parsed.sheets[idx].clone(),
            parsed.sheet_is_excel_date[idx].clone(),
        );
        let res = exporter::auto_write_merge_file(
            &excel_path,
            &parsed.excel_base,
            sname,
            parsed.sheet_names.len(),
            &sd.headers,
            &sd.rows,
            &vec![MatchEntry::default(); sd.rows.len()],
            &[],
            &PlaceholderState::default(),
            "@Foto",
        )
        .unwrap();
        assert!(Path::new(&res.merge_path).is_file());
        merge_paths.push(res.merge_path);
    }

    let uniq: HashSet<&String> = merge_paths.iter().collect();
    assert_eq!(
        uniq.len(),
        3,
        "Long prefix sheets + CON must produce 3 DISTINCT merge files! Got: {:?}",
        merge_paths
    );

    // Check unbalanced quote in sheet A kept @Foto column separate
    let text_a = decode_utf16le_bom(&fs::read(&merge_paths[0]).unwrap());
    let cols_a: Vec<&str> = text_a.split("\r\n").nth(1).unwrap().split('\t').collect();
    assert_eq!(cols_a.len(), 4, "Unbalanced quote must not swallow @Foto column!");
    eprintln!("[DEVICE 3] Long hash collision guard + CON sheet + numFmtId=14 OK");
}

/// Device 4: Folder hasil sinkron OneDrive / file terkunci / read-only placeholder,
/// plus ekspor laporan masalah (termasuk tanggal CURIGA/RAGU/GAGAL + guard formula injection).
#[test]
fn device_4_readonly_placeholder_locked_merge_and_problem_tsv() {
    let dir = tempdir().unwrap();
    let excel_path = dir.path().join("Kelas.xlsx");
    fs::write(&excel_path, b"x").unwrap();
    let out_dir = dir.path().join("hasil_merge");
    fs::create_dir_all(&out_dir).unwrap();

    // Place identical foto-kosong.jpg and mark it READ-ONLY on Windows
    let ph_target = out_dir.join(BUILTIN_PH_NAME);
    fs::write(&ph_target, BUILTIN_PH_BYTES).unwrap();
    let mut perms = fs::metadata(&ph_target).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ph_target, perms).unwrap();

    let headers = vec!["Nama".into(), "Nilai".into()];
    let rows = vec![
        vec!["=SUM(A1:A2)".into(), "100".into()],
        vec!["Budi".into(), "+62812".into()],
    ];
    let matches = vec![MatchEntry::default(), MatchEntry::default()];
    let ph = PlaceholderState {
        enabled: true,
        source: "builtin".into(),
        upload: None,
    };

    // Must SUCCEED without rewriting the read-only identical placeholder!
    let res = exporter::auto_write_merge_file(
        &excel_path,
        "Kelas",
        "Sheet1",
        1,
        &headers,
        &rows,
        &matches,
        &[],
        &ph,
        "@Foto",
    )
    .unwrap();
    assert!(Path::new(&res.merge_path).is_file());
    let orig_bytes = fs::read(&res.merge_path).unwrap();

    // Lock _merge.txt exclusively (Excel/InDesign preview lock simulation)
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _lock = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(Path::new(&res.merge_path))
            .unwrap();

        let err = exporter::auto_write_merge_file(
            &excel_path,
            "Kelas",
            "Sheet1",
            1,
            &headers,
            &rows,
            &matches,
            &[],
            &ph,
            "@Foto",
        )
        .unwrap_err();
        assert!(err.contains("sedang terbuka"), "Unexpected lock error: {}", err);
    }

    // Original file must remain intact (not truncated to 0 bytes!)
    let after_bytes = fs::read(&res.merge_path).unwrap();
    assert_eq!(orig_bytes, after_bytes, "Locked merge file must stay intact!");

    // Check TSV problem report includes date issues + formula injection guard
    let date_rows = vec![
        DateRowResult {
            original: "05/08/2008".into(),
            formatted: "5 Agustus 2008".into(),
            status: DateStatus::Curiga,
        },
        DateRowResult {
            original: "31/02/2008".into(),
            formatted: "31/02/2008".into(),
            status: DateStatus::Gagal,
        },
    ];
    let (count, tsv) =
        exporter::build_problem_rows_tsv_with_dates(&rows, 0, &matches, &[], &date_rows).unwrap();
    assert_eq!(count, 4, "2 missing photos + 2 date issues = 4");
    assert!(tsv.contains("'=SUM(A1:A2)"), "Formula injection must be neutralized!");
    assert!(tsv.contains("curiga tertukar"), "Curiga date must appear in TSV");
    assert!(tsv.contains("gagal dibaca"), "Gagal date must appear in TSV");

    // Clean read-only flag so tempdir drops cleanly
    let mut perms2 = fs::metadata(&ph_target).unwrap().permissions();
    perms2.set_readonly(false);
    let _ = fs::set_permissions(&ph_target, perms2);
    eprintln!("[DEVICE 4] Read-only placeholder + locked file intact + problem TSV OK");
}

/// Device 5: Paket ZIP lintas PC (100 foto campur JPG/PNG/WEBP/BMP/JFIF + placeholder)
/// + verifikasi flat tanpa subfolder, magic bytes JPEG, + chaos multi-thread.
#[test]
fn device_5_cross_pc_zip_and_multithread_chaos() {
    let dir = tempdir().unwrap();
    let sub_a = dir.path().join("Kelas A");
    let sub_b = dir.path().join("Kelas B");
    fs::create_dir_all(&sub_a).unwrap();
    fs::create_dir_all(&sub_b).unwrap();

    let mut photos_vec = Vec::with_capacity(100);
    let mut rows = Vec::with_capacity(105);
    let mut matches = Vec::with_capacity(105);

    for i in 0..100usize {
        let folder = if i % 2 == 0 { &sub_a } else { &sub_b };
        let (ext, fmt) = match i % 5 {
            0 => ("jpg", ImageFormat::Jpeg),
            1 => ("png", ImageFormat::Png),
            2 => ("webp", ImageFormat::WebP),
            3 => ("bmp", ImageFormat::Bmp),
            _ => ("jfif", ImageFormat::Jpeg),
        };
        // Deliberately repeat base names across subfolders
        let base = format!("Siswa (Final) #{:02}", i % 25);
        let fname = format!("{}.{}", base, ext);
        let fpath = folder.join(&fname);
        RgbImage::from_pixel(16, 16, Rgb([(i * 2) as u8, 120, 200]))
            .save_with_format(&fpath, fmt)
            .unwrap();

        photos_vec.push(PhotoEntry {
            id: (i + 1) as u32,
            file_name: fname.clone(),
            base,
            rel: format!("{}/{}", if i % 2 == 0 { "Kelas A" } else { "Kelas B" }, fname),
            full_path: fpath.to_string_lossy().into_owned(),
            norm: normalize_name(&format!("siswa final {:02}", i % 25)),
            ext: ext.to_string(),
            size: 1000,
            modified: 0,
        });
        rows.push(vec![format!("Siswa {:03}", i + 1)]);
        matches.push(MatchEntry {
            photo_id: Some((i + 1) as u32),
            kind: Some(MatchKind::Exact),
            score: 1.0,
        });
    }
    // 5 unmatched rows to force placeholder into ZIP
    for i in 100..105usize {
        rows.push(vec![format!("Belum Ada {:03}", i + 1)]);
        matches.push(MatchEntry::default());
    }

    let headers = vec!["Nama".into()];
    let ph = PlaceholderState {
        enabled: true,
        source: "builtin".into(),
        upload: None,
    };
    let dest_zip = dir.path().join("Paket_Lintas_PC.zip");
    let opts = ExportOptions {
        mode: "abs".into(),
        sep: "\\".into(),
        fmt: "txt".into(),
        prefix: String::new(),
        img_col: "@Foto".into(),
        out_name: "Buku Tahunan 2026".into(),
    };

    exporter::write_streaming_zip_to_disk(
        &dest_zip,
        &headers,
        &rows,
        &matches,
        &photos_vec,
        &ph,
        &opts,
        |_, _| {},
    )
    .unwrap();

    // Open ZIP and verify flat structure + every @Foto exists + JPEG magic bytes
    let mut arch = ZipArchive::new(fs::File::open(&dest_zip).unwrap()).unwrap();
    let mut zip_files: HashMap<String, Vec<u8>> = HashMap::new();
    let mut txt_bytes = Vec::new();
    let mut root_prefix = String::new();

    for i in 0..arch.len() {
        let mut f = arch.by_index(i).unwrap();
        let name = f.name().to_string();
        if let Some((prefix, rest)) = name.split_once('/') {
            root_prefix = prefix.to_string();
            assert!(!rest.contains('/'), "ZIP must be flat (1 folder level only): {}", name);
            let mut buf = Vec::new();
            f.read_to_end(&mut buf).unwrap();
            if rest.ends_with(".txt") {
                txt_bytes = buf;
            } else {
                zip_files.insert(rest.to_string(), buf);
            }
        }
    }
    assert!(!root_prefix.is_empty());
    assert!(!txt_bytes.is_empty(), "ZIP must contain _merge.txt");
    assert_eq!(zip_files.len(), 101, "100 unique photos + 1 placeholder = 101 images");

    let text = decode_utf16le_bom(&txt_bytes);
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(lines.len(), 106, "header + 105 rows");
    for line in &lines[1..] {
        let foto = line.split('\t').nth(1).unwrap();
        assert!(
            !foto.contains('/') && !foto.contains('\\'),
            "@Foto inside ZIP merge.txt must be flat filename only, got: {}",
            foto
        );
        let data = zip_files
            .get(foto)
            .unwrap_or_else(|| panic!("Missing @Foto '{}' inside ZIP!", foto));
        if foto.ends_with(".jpg") {
            assert!(
                data.len() >= 2 && data[0] == 0xFF && data[1] == 0xD8,
                "Converted/copied '{}' does not start with JPEG magic bytes!",
                foto
            );
        }
    }

    // Concurrent chaos: 6 threads running match + suggestions + auto_write_merge_file
    let shared_photos = Arc::new(photos_vec);
    let shared_norms: Arc<Vec<String>> = Arc::new(
        (0..100)
            .map(|i| normalize_name(&format!("Siswa Final {:02}", i % 25)))
            .collect(),
    );
    let mut handles = Vec::new();
    for tid in 0..6usize {
        let p_c = Arc::clone(&shared_photos);
        let n_c = Arc::clone(&shared_norms);
        let tdir = dir.path().join(format!("t_{}", tid));
        fs::create_dir_all(&tdir).unwrap();
        handles.push(std::thread::spawn(move || {
            let ex = tdir.join("Data.xlsx");
            fs::write(&ex, b"x").unwrap();
            let m = matcher::run_matching(&n_c, &p_c, |_, _| {});
            let used: HashSet<u32> = m.iter().filter_map(|x| x.photo_id).collect();
            let sample: Vec<(usize, String)> = vec![(0, "siswa final 01".into())];
            let _ = matcher::suggestions_for_rows(&sample, &p_c, &used);
            let rs: Vec<Vec<String>> = n_c.iter().map(|s| vec![s.clone()]).collect();
            let res = exporter::auto_write_merge_file(
                &ex,
                "Data",
                "Sheet1",
                1,
                &["Nama".into()],
                &rs,
                &m,
                &p_c,
                &PlaceholderState::default(),
                "@Foto",
            )
            .unwrap();
            assert_eq!(&fs::read(&res.merge_path).unwrap()[0..2], &[0xFF, 0xFE]);
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    eprintln!("[DEVICE 5] Flat ZIP 100 foto (.jpg/.png/.webp/.bmp/.jfif + ph) + 6-thread chaos OK");
}
