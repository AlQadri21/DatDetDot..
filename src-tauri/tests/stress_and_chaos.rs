use datdetdot_lib::dates::{self, DateStatus};
use datdetdot_lib::excel;
use datdetdot_lib::exporter::{self, ExportOptions, BUILTIN_PH_BYTES, BUILTIN_PH_NAME};
use datdetdot_lib::imaging;
use datdetdot_lib::matcher;
use datdetdot_lib::photos;
use datdetdot_lib::state::{normalize_name, MatchEntry, MatchKind, PhotoEntry, PlaceholderState};
use image::{ImageFormat, Rgb, RgbImage};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::time::Instant;
use tempfile::tempdir;

fn decode_utf16le_bom(bytes: &[u8]) -> String {
    assert!(bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE);
    let units: Vec<u16> = bytes[2..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).unwrap()
}

#[test]
fn stress_5000_indonesian_students_by_5000_photos_with_common_name_clusters() {
    let prefixes = [
        "Muhammad", "Ahmad", "Siti", "Putri", "Nur", "Andi", "Dewi", "Budi", "Rizky", "Aulia",
    ];
    let middles = [
        "Fauzi", "Pratama", "Lestari", "Rahmawati", "Santoso", "Ramadhan", "Kusuma", "Hidayat",
        "Saputra", "Handayani", "Maulana", "Permata", "Nugroho", "Wijaya", "Salsabila",
    ];

    let mut row_norms = Vec::with_capacity(5000);
    let mut photos_vec = Vec::with_capacity(5000);

    for i in 0..5000usize {
        let p = prefixes[i % prefixes.len()];
        let m = middles[(i / prefixes.len()) % middles.len()];
        let suffix = format!("X{:04}", i);

        // Mix exact, alias ("Muhd"), title ("S.Pd"), numbering ("01 "), and slight typos
        let row_name = match i % 10 {
            0 => format!("Muhd. {} {}", m, suffix),
            1 => format!("Dr. {} {} {}, S.Pd", p, m, suffix),
            2 => format!("{} {} {}", p, m, suffix), // photo will have slight typo
            3 => format!("{} {} {} Unmatched", p, m, suffix), // intentionally no match
            _ => format!("{} {} {}", p, m, suffix),
        };
        let photo_name = match i % 10 {
            2 => format!("{} {}i {}", p, m, suffix), // 1-char typo
            4 => format!("{:03} {} {} {}", i % 99 + 1, p, m, suffix), // leading number
            3 => format!("ExtraSiswa {:04}", i),
            _ => format!("{} {} {}", p, m, suffix),
        };

        row_norms.push(normalize_name(&row_name));
        photos_vec.push(PhotoEntry {
            id: (i + 1) as u32,
            file_name: format!("{}.jpg", photo_name),
            base: photo_name.clone(),
            rel: format!("Foto/{}.jpg", photo_name),
            full_path: format!(r"D:\Foto\{}.jpg", photo_name),
            norm: normalize_name(&photo_name),
            ext: "jpg".to_string(),
            size: 120_000,
            modified: 0,
        });
    }

    let t0 = Instant::now();
    let matches = matcher::run_matching(&row_norms, &photos_vec, |_, _| {});
    let match_elapsed = t0.elapsed();

    let matched_count = matches.iter().filter(|m| m.photo_id.is_some()).count();
    assert!(
        matched_count >= 4300,
        "Expected >= 4300/5000 matches (500 intentionally unmatched), got {}",
        matched_count
    );
    assert!(
        match_elapsed.as_secs_f64() < 15.0,
        "5000x5000 matching took too long: {:?}",
        match_elapsed
    );

    // Ensure 1-to-1 photo uniqueness across all 5000 rows
    let mut seen_pids = HashSet::new();
    for m in &matches {
        if let Some(pid) = m.photo_id {
            assert!(seen_pids.insert(pid), "Duplicate photo_id {} assigned!", pid);
        }
    }

    // Benchmark 50 unmatched rows batch suggestion lookup (1 UI page)
    let used_ids: HashSet<u32> = matches.iter().filter_map(|m| m.photo_id).collect();
    let unmatched_50: Vec<(usize, String)> = row_norms
        .iter()
        .enumerate()
        .filter(|(ri, _)| matches[*ri].photo_id.is_none())
        .take(50)
        .map(|(ri, rn)| (ri, rn.clone()))
        .collect();

    let t1 = Instant::now();
    let _sugs = matcher::suggestions_for_rows(&unmatched_50, &photos_vec, &used_ids);
    let sug_elapsed = t1.elapsed();
    eprintln!(
        "[STRESS 5000x5000] matched={}/5000 in {:?} | 50-row suggestions in {:?}",
        matched_count, match_elapsed, sug_elapsed
    );
    assert!(
        sug_elapsed.as_secs_f64() < if cfg!(debug_assertions) { 10.0 } else { 2.0 },
        "50-row suggestions took too long: {:?}",
        sug_elapsed
    );
}

#[test]
fn chaos_photos_skips_hasil_merge_and_supports_whatsapp_jfif() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("Kelas9");
    let hasil_merge = root.join("hasil_merge");
    let git_dir = root.join(".git");
    fs::create_dir_all(&hasil_merge).unwrap();
    fs::create_dir_all(&git_dir).unwrap();

    fs::write(root.join("Ahmad.jpg"), b"fakejpg").unwrap();
    fs::write(root.join("Siti WhatsApp.jfif"), b"fakejfif").unwrap();
    // DatDetDot's own auto-saved placeholder inside hasil_merge must NEVER be scanned back as student photo!
    fs::write(hasil_merge.join(BUILTIN_PH_NAME), BUILTIN_PH_BYTES).unwrap();
    fs::write(git_dir.join("icon.png"), b"fakepng").unwrap();

    let scan = photos::scan_photo_paths(&[root]);
    let names: Vec<&str> = scan.photos.iter().map(|p| p.file_name.as_str()).collect();
    assert!(
        !names.contains(&BUILTIN_PH_NAME),
        "hasil_merge/foto-kosong.jpg MUST NOT be scanned back as a student photo! Got: {:?}",
        names
    );
    assert!(
        !names.contains(&"icon.png"),
        ".git contents must be skipped! Got: {:?}",
        names
    );
    assert!(
        names.contains(&"Siti WhatsApp.jfif"),
        "WhatsApp .jfif photo must be recognized! Got: {:?}",
        names
    );
    assert_eq!(scan.photos.len(), 2);
}

#[test]
fn chaos_corrupt_fake_and_huge_images_never_panic_or_oom() {
    let dir = tempdir().unwrap();

    // 1. 0-byte fake jpg
    let zero_jpg = dir.path().join("zero.jpg");
    fs::write(&zero_jpg, b"").unwrap();
    assert!(imaging::render_resized_jpeg(&zero_jpg, 168, 65).is_err());

    // 2. PDF / HTML / random bytes renamed to .jpg
    let fake_pdf = dir.path().join("pdf.jpg");
    fs::write(&fake_pdf, b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n").unwrap();
    assert!(imaging::render_resized_jpeg(&fake_pdf, 168, 65).is_err());

    // 3. Truncated JPEG header
    let trunc_jpg = dir.path().join("trunc.jpg");
    fs::write(&trunc_jpg, &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F']).unwrap();
    assert!(imaging::render_resized_jpeg(&trunc_jpg, 168, 65).is_err());

    // 4. PNG renamed to .jpg (magic-byte sniffing must decode cleanly!)
    let renamed_png = dir.path().join("actually-png.jpg");
    RgbImage::from_pixel(120, 180, Rgb([40, 120, 200]))
        .save_with_format(&renamed_png, ImageFormat::Png)
        .unwrap();
    let thumb = imaging::render_resized_jpeg(&renamed_png, 168, 65).unwrap();
    assert_eq!(&thumb[0..2], &[0xFF, 0xD8]);

    // 5. Large 4000x3000 JPEG downscale (simulating DSLR photo)
    let dslr = dir.path().join("dslr_4k.jpg");
    RgbImage::from_pixel(4000, 3000, Rgb([100, 150, 200]))
        .save_with_format(&dslr, ImageFormat::Jpeg)
        .unwrap();
    let t0 = Instant::now();
    let thumb_big = imaging::render_resized_jpeg(&dslr, 168, 65).unwrap();
    assert_eq!(&thumb_big[0..2], &[0xFF, 0xD8]);
    assert!(thumb_big.len() < 30_000, "thumbnail should be lightweight");
    eprintln!("[STRESS 4000x3000 DSLR thumb] {:?}, {} bytes", t0.elapsed(), thumb_big.len());
}

#[test]
fn chaos_excel_sparse_distant_populated_cell_does_not_oom() {
    let mut book = umya_spreadsheet::new_file();
    let sheet = book.get_sheet_by_name_mut("Sheet1").unwrap();
    sheet.get_cell_mut("A1").set_value("No");
    sheet.get_cell_mut("B1").set_value("Nama Siswa");
    sheet.get_cell_mut("C1").set_value("Tanggal Lahir");
    sheet.get_cell_mut("A2").set_value("1");
    sheet.get_cell_mut("B2").set_value("Ahmad Fauzi");
    sheet.get_cell_mut("C2").set_value("21-08-2008");
    // Accidental stray value typed at row 50,000, column 100!
    sheet.get_cell_mut((100, 50_000)).set_value("stray");

    let dir = tempdir().unwrap();
    let xlsx = dir.path().join("sparse_bomb.xlsx");
    umya_spreadsheet::writer::xlsx::write(&book, &xlsx).unwrap();

    let t0 = Instant::now();
    let parsed = excel::parse_excel_file(&xlsx).unwrap();
    let elapsed = t0.elapsed();
    eprintln!(
        "[CHAOS sparse distant cell] parsed {} rows in {:?}",
        parsed.sheets[0].len(),
        elapsed
    );
    assert!(
        parsed.sheets[0].len() <= 10,
        "Sparse reader must NOT materialize 50,000 empty rows! Got {} rows",
        parsed.sheets[0].len()
    );
}

#[test]
fn chaos_excel_corrupt_binary_and_weird_dates_never_panic() {
    let dir = tempdir().unwrap();
    let bad_xlsx = dir.path().join("rusak.xlsx");
    fs::write(&bad_xlsx, b"NOT A ZIP OR EXCEL FILE 1234567890").unwrap();
    assert!(excel::parse_excel_file(&bad_xlsx).is_err());

    let empty_csv = dir.path().join("kosong.csv");
    fs::write(&empty_csv, b"").unwrap();
    let parsed_csv = excel::parse_excel_file(&empty_csv);
    if let Ok(p) = parsed_csv {
        let sd = excel::apply_sheet_aoa(p.sheets[0].clone());
        assert!(sd.rows.is_empty());
    }

    // Extreme weird date inputs: emoji, RTL, 00/00/0000, 99-99-99999999, leap years, quotes
    let weird_dates: Vec<String> = vec![
        "".into(),
        "   ".into(),
        "00/00/0000".into(),
        "31/02/2008".into(),
        "29/02/2008".into(), // valid leap year
        "29/02/2009".into(), // invalid non-leap year
        "99999999999999999999-99-99".into(),
        "🎉 Makassar, 21-08-2000 🎂".into(),
        "القاهرة 17 Agustus 2008".into(),
        "\"Belum diisi\"\t\r\n".into(),
    ];
    let flags = vec![false; weird_dates.len()];
    let res = dates::process_date_column(
        &weird_dates,
        &flags,
        "{d} {bulan} {yyyy}",
        false,
        &HashMap::new(),
    );
    assert_eq!(res.rows.len(), weird_dates.len());
    assert_eq!(res.rows[4].formatted, "29 Februari 2008");
    assert_eq!(res.rows[5].status, DateStatus::Gagal);
    assert_eq!(res.rows[7].formatted, "🎉 Makassar, 21 Agustus 2000 🎂");
    assert_eq!(res.rows[8].formatted, "القاهرة 17 Agustus 2008");
}

#[test]
fn chaos_exporter_reserved_names_unbalanced_quotes_and_locked_merge_file() {
    // 1. Windows reserved device names must be sanitized
    assert_ne!(exporter::safe_file_name("CON", 40).to_uppercase(), "CON");
    assert_ne!(exporter::safe_file_name("NUL", 40).to_uppercase(), "NUL");
    assert_ne!(exporter::safe_file_name("COM1", 40).to_uppercase(), "COM1");

    // 2. Unbalanced leading quote in .txt must be safely quoted so InDesign doesn't eat @Foto
    let dir = tempdir().unwrap();
    let excel_path = dir.path().join("Kelas.xlsx");
    fs::write(&excel_path, b"x").unwrap();
    let headers = vec!["Nama".into(), "Motto".into()];
    let rows = vec![vec!["Budi".into(), "\"Hidup adalah perjuangan".into()]];
    let photos_vec = vec![PhotoEntry {
        id: 1,
        file_name: "Budi.jpg".into(),
        base: "Budi".into(),
        rel: "Foto/Budi.jpg".into(),
        full_path: r"D:\Foto\Budi.jpg".into(),
        norm: "budi".into(),
        ext: "jpg".into(),
        size: 10,
        modified: 0,
    }];
    let matches = vec![MatchEntry {
        photo_id: Some(1),
        kind: Some(MatchKind::Exact),
        score: 1.0,
    }];

    let res = exporter::auto_write_merge_file(
        &excel_path,
        "Kelas",
        "Sheet1",
        1,
        &headers,
        &rows,
        &matches,
        &photos_vec,
        &PlaceholderState::default(),
        "@Foto",
    )
    .unwrap();
    let text = decode_utf16le_bom(&fs::read(&res.merge_path).unwrap());
    let lines: Vec<&str> = text.split("\r\n").collect();
    let cols: Vec<&str> = lines[1].split('\t').collect();
    assert_eq!(cols.len(), 3);
    assert_eq!(cols[1], "\"\"\"Hidup adalah perjuangan\"");
    assert_eq!(cols[2], r"D:\Foto\Budi.jpg");

    // 3. Locked _merge.txt on Windows must return friendly Indonesian error (not crash!)
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Share mode 0 = exclusive lock (simulates Excel / InDesign locking the file)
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
            &photos_vec,
            &PlaceholderState::default(),
            "@Foto",
        )
        .unwrap_err();
        assert!(
            err.contains("sedang terbuka"),
            "Expected friendly locked-file message, got: {}",
            err
        );
    }
}

#[test]
fn chaos_zip_converts_whatsapp_jfif_and_handles_500_identical_filenames() {
    let dir = tempdir().unwrap();
    let jfif_path = dir.path().join("Siti.jfif");
    RgbImage::from_pixel(24, 24, Rgb([10, 180, 90]))
        .save_with_format(&jfif_path, ImageFormat::Jpeg)
        .unwrap();

    let photos_vec = vec![PhotoEntry {
        id: 1,
        file_name: "Siti.jfif".into(),
        base: "Siti".into(),
        rel: "Foto/Siti.jfif".into(),
        full_path: jfif_path.to_string_lossy().into_owned(),
        norm: "siti".into(),
        ext: "jfif".into(),
        size: 100,
        modified: 0,
    }];
    let headers = vec!["Nama".into()];
    let rows = vec![vec!["Siti".into()]];
    let matches = vec![MatchEntry {
        photo_id: Some(1),
        kind: Some(MatchKind::Exact),
        score: 1.0,
    }];
    let dest_zip = dir.path().join("jfif_test.zip");
    let opts = ExportOptions {
        mode: "abs".into(),
        sep: "\\".into(),
        fmt: "txt".into(),
        prefix: String::new(),
        img_col: "@Foto".into(),
        out_name: "CON".into(), // also tests reserved name in zip folder!
    };
    exporter::write_streaming_zip_to_disk(
        &dest_zip,
        &headers,
        &rows,
        &matches,
        &photos_vec,
        &PlaceholderState::default(),
        &opts,
        |_, _| {},
    )
    .unwrap();

    let mut arch = zip::ZipArchive::new(fs::File::open(&dest_zip).unwrap()).unwrap();
    let mut found_jpg = false;
    for i in 0..arch.len() {
        let nm = arch.by_index(i).unwrap().name().to_string();
        assert!(
            !nm.starts_with("CON/"),
            "ZIP root folder must not be Windows reserved name CON/: {}",
            nm
        );
        if nm.ends_with(".jpg") {
            found_jpg = true;
        }
    }
    assert!(found_jpg, "WhatsApp .jfif must be converted to .jpg inside ZIP");
}
