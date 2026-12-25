//! FR-13: impor aset dari CSV atau XLSX. Semua baris tersimpan atau tidak sama sekali (BR-19).
//! Juga ekspor daftar aset ke XLSX dengan kolom yang sama, supaya bisa diedit lalu diimpor lagi.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use askama::Template;
use axum::{
    extract::{Multipart, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use calamine::{Data as Sel, Reader};
use rust_xlsxwriter::{Format, Workbook, XlsxError};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;

use crate::aset::{self, JENIS, STATUS};
use crate::audit::{self, Audit};
use crate::auth::Sesi;
use crate::web::{Gagal, gagal_server, halaman};

/// Kolom template, urut seperti di file.
pub const KOLOM: [&str; 14] = [
    "klien",
    "cabang",
    "nama",
    "jenis",
    "merek",
    "model",
    "nomor_seri",
    "pemakai",
    "alias",
    "tgl_beli",
    "garansi_sampai",
    "harga_beli",
    "status",
    "catatan",
];
const MAKS_BARIS: usize = 2000;
const MAKS_BYTE: usize = 2 * 1024 * 1024;
const MAKS_MASALAH: usize = 100;
/// Batas body request untuk unggah: file 2 MB + sisa form multipart.
pub const BATAS_BODY: usize = MAKS_BYTE + 64 * 1024;
/// Kolom tambahan di file ekspor. Baris yang mengisinya = aset yang sudah ada, jadi ditolak saat impor.
const KODE_ASET: &str = "kode_aset";
const ERROR_EXCEL: [&str; 7] = ["#N/A", "#VALUE!", "#REF!", "#DIV/0!", "#NUM!", "#NAME?", "#NULL!"];

// ---------- Membaca file ----------

/// (nomor baris seperti di Excel, isi sel). Baris pertama = judul kolom. Err = pesan untuk seluruh file.
type Baris = Vec<(usize, Vec<String>)>;

pub(crate) fn baca_file(isi: &[u8]) -> Result<Baris, &'static str> {
    // xlsx/ods = arsip zip; xls lama = berkas OLE
    if isi.starts_with(b"PK\x03\x04") || isi.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) { baca_excel(isi) } else { baca_csv(isi) }
}

fn baca_csv(isi: &[u8]) -> Result<Baris, &'static str> {
    let teks = std::str::from_utf8(isi).map_err(|_| "Simpan ulang file sebagai CSV UTF-8")?;
    let teks = teks.strip_prefix('\u{feff}').unwrap_or(teks); // BOM dari Excel
    // EC-19: Excel berbahasa Indonesia memakai ";"
    let judul = teks.lines().next().unwrap_or_default();
    let pemisah = if judul.matches(';').count() > judul.matches(',').count() { b';' } else { b',' };
    let mut csv = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(pemisah).from_reader(teks.as_bytes());
    let mut hasil = Vec::new();
    for (i, r) in csv.records().enumerate() {
        let r = r.map_err(|_| "File CSV tidak bisa dibaca. Simpan ulang dari Excel sebagai CSV UTF-8.")?;
        hasil.push((i + 1, r.iter().map(|s| s.trim().to_owned()).collect()));
    }
    Ok(hasil)
}

fn baca_excel(isi: &[u8]) -> Result<Baris, &'static str> {
    const RUSAK: &str = "File Excel tidak bisa dibaca. Simpan ulang sebagai .xlsx atau CSV UTF-8.";
    let mut buku = calamine::open_workbook_auto_from_rs(Cursor::new(isi.to_vec())).map_err(|_| RUSAK)?;
    let lembar = buku.worksheet_range_at(0).ok_or(RUSAK)?.map_err(|_| RUSAK)?;
    let awal = lembar.start().map_or(0, |(b, _)| b as usize);
    Ok(lembar.rows().enumerate().map(|(i, r)| (awal + i + 1, r.iter().map(teks_sel).collect())).collect())
}

/// Sel Excel → teks seperti yang diketik pengguna. Angka bulat tanpa ".0" (nomor seri, harga);
/// sel bertipe tanggal → YYYY-MM-DD.
fn teks_sel(sel: &Sel) -> String {
    match sel {
        Sel::Empty => String::new(),
        Sel::String(s) => s.trim().to_owned(),
        Sel::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => (*f as i64).to_string(),
        Sel::DateTime(d) => {
            let (t, b, h, ..) = d.to_ymd_hms_milli();
            format!("{t:04}-{b:02}-{h:02}")
        }
        Sel::DateTimeIso(s) => s.chars().take(10).collect(),
        lain => lain.to_string(),
    }
}

/// "31/12/2025" atau "2025-12-31" → "2025-12-31". None jika bukan tanggal yang ada.
pub fn baca_tanggal(s: &str) -> Option<String> {
    let bagian: Vec<u32> = s.split(['/', '-']).map(|b| b.parse().ok()).collect::<Option<_>>()?;
    let [t, b, h] = match (bagian.as_slice(), s.contains('/')) {
        (&[h, b, t], true) => [t, b, h],
        (&[t, b, h], false) => [t, b, h],
        _ => return None,
    };
    let kabisat = (t % 4 == 0 && t % 100 != 0) || t % 400 == 0;
    let maks = match b {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if kabisat => 29,
        2 => 28,
        _ => return None,
    };
    ((1000..=9999).contains(&t) && (1..=maks).contains(&h)).then(|| format!("{t:04}-{b:02}-{h:02}"))
}

/// EC-20: "1.23457E+11" = nomor seri panjang yang sudah diubah Excel jadi angka.
fn notasi_ilmiah(s: &str) -> bool {
    let Some((angka, pangkat)) = s.to_ascii_uppercase().split_once("E+").map(|(a, p)| (a.to_owned(), p.to_owned())) else {
        return false;
    };
    let digit = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    let (depan, belakang) = angka.split_once(['.', ',']).unwrap_or((angka.as_str(), "0"));
    digit(depan) && digit(belakang) && digit(&pangkat)
}

fn kode(daftar: &[(&'static str, &'static str)], isi: &str) -> Option<&'static str> {
    daftar.iter().find(|(k, l)| k.eq_ignore_ascii_case(isi) || l.eq_ignore_ascii_case(isi)).map(|(k, _)| *k)
}

// ---------- Memeriksa ----------

pub struct Masalah {
    pub baris: usize,
    pub kolom: &'static str,
    pub pesan: String,
}

pub struct Hasil {
    /// (klien_id, aset) yang siap disimpan
    siap: Vec<(i64, aset::Nilai)>,
    pub diperiksa: usize,
    pub masalah: Vec<Masalah>,
    pub baris_bermasalah: usize,
    pub klien: usize,
    pub cabang: usize,
}

/// Validasi seluruh file. Gagal::Isian("umum", ..) = masalah untuk seluruh file.
pub async fn periksa(db: &SqlitePool, sesi: &Sesi, isi: &[u8]) -> Result<Hasil, Gagal> {
    let semua = baca_file(isi).map_err(|p| Gagal::Isian("umum", p))?;
    let mut semua = semua.into_iter().filter(|(_, sel)| sel.iter().any(|s| !s.is_empty()));
    let Some((_, judul)) = semua.next() else { return Err(Gagal::Isian("umum", "File kosong. Pakai template dari halaman ini.")) };
    let judul: Vec<String> = judul.iter().map(|j| j.trim().to_lowercase().replace(' ', "_")).collect();
    let posisi: Vec<Option<usize>> = KOLOM.iter().map(|k| judul.iter().position(|j| j == k)).collect();
    let posisi_kode = judul.iter().position(|j| j == KODE_ASET);
    if posisi[..4].iter().any(Option::is_none) {
        return Err(Gagal::Isian("umum", "Baris judul harus punya kolom klien, cabang, nama, dan jenis. Pakai template dari halaman ini."));
    }
    let data: Baris = semua.collect();
    if data.len() > MAKS_BARIS {
        return Err(Gagal::Isian("umum", "Maksimal 2.000 baris per file"));
    }
    if data.is_empty() {
        return Err(Gagal::Isian("umum", "Belum ada baris data di bawah baris judul."));
    }

    // EC-23: klien/cabang nonaktif atau di luar akses pelaku dianggap tidak ada
    let rows: Vec<(i64, String, i64, String)> = sqlx::query_as(
        "SELECT k.id, k.nama, c.id, c.nama FROM cabang c JOIN klien k ON k.id = c.klien_id
         WHERE c.aktif = 1 AND k.aktif = 1 AND (?1 IS NULL OR c.id IN (SELECT value FROM json_each(?1)))",
    )
    .bind(sesi.filter_cabang())
    .fetch_all(db)
    .await?;
    let klien_ada: HashSet<String> = rows.iter().map(|r| r.1.to_lowercase()).collect();
    let cabang_ada: HashMap<(String, String), (i64, i64)> =
        rows.into_iter().map(|(k, kn, c, cn)| ((kn.to_lowercase(), cn.to_lowercase()), (k, c))).collect();
    let seri_lama: HashMap<(i64, String), String> = sqlx::query_as::<_, (i64, String, String)>(
        "SELECT klien_id, nomor_seri, nama FROM aset WHERE nomor_seri IS NOT NULL",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(k, s, n)| ((k, s), n))
    .collect();
    let hari_ini: String = sqlx::query_scalar("SELECT date('now', '+9 hours')").fetch_one(db).await?;

    let mut masalah = Vec::new();
    let mut siap = Vec::new();
    let mut seri_file: HashMap<(i64, String), usize> = HashMap::new();
    for (no, sel) in &data {
        // EC-28: impor hanya menambah aset baru (BR-19); baris hasil ekspor akan jadi aset dobel
        if let Some(kode) = posisi_kode.and_then(|p| sel.get(p)).filter(|k| !k.is_empty()) {
            let pesan = format!("Aset {kode} sudah ada. Impor hanya untuk aset baru: hapus baris ini, atau kosongkan kode_aset jika memang aset lain.");
            masalah.push(Masalah { baris: *no, kolom: KODE_ASET, pesan });
            continue;
        }
        let ambil = |i: usize| posisi[i].and_then(|p| sel.get(p)).map_or("", String::as_str);
        let v: [&str; 14] = std::array::from_fn(ambil);
        match periksa_baris(&v, &klien_ada, &cabang_ada, &hari_ini) {
            Err((kolom, pesan)) => masalah.push(Masalah { baris: *no, kolom, pesan }),
            Ok((klien_id, n)) => {
                if let Some(seri) = n.nomor_seri.clone() {
                    let kunci = (klien_id, seri.clone());
                    if let Some(nama) = seri_lama.get(&kunci) {
                        masalah.push(Masalah { baris: *no, kolom: "nomor_seri", pesan: format!("Nomor seri {seri} sudah dipakai aset {nama}") });
                        continue;
                    }
                    // EC-22: kembar di dalam file → kedua baris ditandai
                    if let Some(&pertama) = seri_file.get(&kunci) {
                        for (b, lain) in [(pertama, *no), (*no, pertama)] {
                            masalah.push(Masalah { baris: b, kolom: "nomor_seri", pesan: format!("Nomor seri {seri} dipakai juga di baris {lain}") });
                        }
                        continue;
                    }
                    seri_file.insert(kunci, *no);
                }
                siap.push((klien_id, n));
            }
        }
    }
    masalah.sort_by_key(|m| m.baris);
    let baris_bermasalah = masalah.iter().map(|m| m.baris).collect::<HashSet<_>>().len();
    masalah.truncate(MAKS_MASALAH);
    let klien = siap.iter().map(|(k, _)| *k).collect::<HashSet<_>>().len();
    let cabang = siap.iter().map(|(_, n)| n.cabang_id).collect::<HashSet<_>>().len();
    Ok(Hasil { siap, diperiksa: data.len(), masalah, baris_bermasalah, klien, cabang })
}

type Kunci = HashMap<(String, String), (i64, i64)>;

/// Satu baris → (klien_id, aset) atau masalah pertama di baris itu.
fn periksa_baris(v: &[&str; 14], klien_ada: &HashSet<String>, cabang_ada: &Kunci, hari_ini: &str) -> Result<(i64, aset::Nilai), (&'static str, String)> {
    let [klien, cabang, nama, jenis, merek, model, seri, pemakai, alias, tgl_beli, garansi, harga, status, catatan] = *v;
    if let Some(i) = v.iter().position(|s| ERROR_EXCEL.contains(s)) {
        return Err((KOLOM[i], format!("Sel berisi error Excel {}. Isi nilainya langsung, bukan rumus.", v[i])));
    }
    if klien.is_empty() {
        return Err(("klien", "Klien wajib diisi".into()));
    }
    if !klien_ada.contains(&klien.to_lowercase()) {
        return Err(("klien", format!("Klien '{klien}' tidak ditemukan")));
    }
    if cabang.is_empty() {
        return Err(("cabang", "Cabang wajib diisi".into()));
    }
    let Some(&(klien_id, cabang_id)) = cabang_ada.get(&(klien.to_lowercase(), cabang.to_lowercase())) else {
        return Err(("cabang", format!("Cabang '{cabang}' tidak ditemukan di klien '{klien}'")));
    };
    let jenis = match (jenis, kode(&JENIS, jenis)) {
        ("", _) => return Err(("jenis", "Jenis wajib diisi".into())),
        (_, Some(k)) => k,
        _ => return Err(("jenis", "Jenis harus salah satu dari PC, Laptop, Server, Printer, Router, CCTV, HP, Lainnya".into())),
    };
    let status = match (status, kode(&STATUS, status)) {
        ("", _) => "aktif",
        (_, Some(k)) => k,
        _ => return Err(("status", "Status harus Aktif, Rusak, atau Dipensiunkan".into())),
    };
    if notasi_ilmiah(seri) {
        return Err(("nomor_seri", "Nomor seri rusak karena format angka Excel. Ubah format kolom menjadi Text, lalu simpan ulang.".into()));
    }
    let tanggal = |s: &str, kolom, pesan: &str| match s {
        "" => Ok(String::new()),
        _ => baca_tanggal(s).ok_or((kolom, pesan.to_owned())),
    };
    let tgl_beli = tanggal(tgl_beli, "tgl_beli", "Tanggal beli tidak valid. Pakai 31/12/2025 atau 2025-12-31.")?;
    let garansi = tanggal(garansi, "garansi_sampai", "Tanggal garansi tidak valid. Pakai 31/12/2025 atau 2025-12-31.")?;
    if tgl_beli.as_str() > hari_ini {
        return Err(("tgl_beli", "Tanggal beli tidak boleh lewat dari hari ini".into()));
    }
    if !tgl_beli.is_empty() && !garansi.is_empty() && garansi < tgl_beli {
        return Err(("garansi_sampai", "Garansi sampai tidak boleh sebelum tanggal beli".into()));
    }
    let d = aset::Data {
        nama: nama.into(),
        jenis: jenis.into(),
        status: status.into(),
        merek: merek.into(),
        model: model.into(),
        nomor_seri: seri.to_uppercase(), // BR-10
        cabang_id,
        pemakai: pemakai.into(),
        alias: alias.into(),
        tgl_beli,
        garansi_sampai: garansi,
        harga: harga.into(),
        catatan: catatan.into(),
        ..Default::default()
    };
    match aset::periksa(&d) {
        Ok(n) => Ok((klien_id, n)),
        Err(Gagal::Isian(kolom, pesan)) => Err((kolom, pesan.into())),
        Err(_) => unreachable!("periksa hanya mengembalikan Gagal::Isian"),
    }
}

/// Simpan semua aset + satu audit `aset.import`, dalam satu transaction (BR-19, NFR-04).
pub async fn simpan(db: &SqlitePool, sesi: &Sesi, nama_file: &str, siap: &[(i64, aset::Nilai)]) -> Result<usize, Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    for (klien_id, n) in siap {
        aset::sisipkan(&mut *tx, *klien_id, n)
            .await
            .map_err(|e| Gagal::unik(e, "umum", "Ada nomor seri yang baru saja dipakai aset lain. Periksa ulang file."))?;
    }
    let klien: HashSet<i64> = siap.iter().map(|(k, _)| *k).collect();
    audit::catat(
        &mut *tx,
        Audit {
            pengguna_id: Some(sesi.pengguna_id),
            aksi: "aset.import",
            objek_tipe: Some("aset"),
            klien_id: if klien.len() == 1 { klien.into_iter().next() } else { None },
            detail: Some(json!({ "jumlah": siap.len(), "file": nama_file })),
            ip: sesi.ip.as_deref(),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(siap.len())
}

// ---------- Halaman ----------

#[derive(Template)]
#[template(path = "impor.html")]
struct HalamanImpor {
    menu: &'static str,
    sesi: Sesi,
    nama_file: String,
    hasil: Option<Hasil>,
    galat: Option<&'static str>,
    selesai: Option<usize>,
}

#[derive(Deserialize)]
pub struct QuerySelesai {
    selesai: Option<usize>,
}

fn tampil(sesi: Sesi, nama_file: String, hasil: Option<Hasil>, galat: Option<&'static str>) -> Response {
    let ada_masalah = galat.is_some() || hasil.as_ref().is_some_and(|h| !h.masalah.is_empty());
    let status = if ada_masalah { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::OK };
    halaman(status, HalamanImpor { menu: "aset", sesi, nama_file, hasil, galat, selesai: None })
}

pub async fn halaman_impor(sesi: Sesi, Query(q): Query<QuerySelesai>) -> Response {
    halaman(StatusCode::OK, HalamanImpor { menu: "aset", sesi, nama_file: String::new(), hasil: None, galat: None, selesai: q.selesai })
}

pub async fn unggah(State(db): State<SqlitePool>, sesi: Sesi, mut form: Multipart) -> Response {
    const GAGAL_UNGGAH: &str = "File gagal diunggah. Coba lagi.";
    const TERLALU_BESAR: &str = "Maksimal 2 MB per file";
    let (mut csrf, mut aksi, mut nama_file, mut isi) = (String::new(), String::new(), String::new(), Vec::new());
    loop {
        let field = match form.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                let pesan = if e.status() == StatusCode::PAYLOAD_TOO_LARGE { TERLALU_BESAR } else { GAGAL_UNGGAH };
                return tampil(sesi, nama_file, None, Some(pesan));
            }
        };
        let kunci = field.name().unwrap_or_default().to_owned();
        if kunci == "file" {
            nama_file = field.file_name().unwrap_or_default().chars().take(200).collect();
        }
        match field.bytes().await {
            Ok(b) if kunci == "file" => isi = b.to_vec(),
            Ok(b) if kunci == "csrf" => csrf = String::from_utf8_lossy(&b).into_owned(),
            Ok(b) if kunci == "aksi" => aksi = String::from_utf8_lossy(&b).into_owned(),
            Ok(_) => {}
            Err(e) => {
                let pesan = if e.status() == StatusCode::PAYLOAD_TOO_LARGE { TERLALU_BESAR } else { GAGAL_UNGGAH };
                return tampil(sesi, nama_file, None, Some(pesan));
            }
        }
    }
    if let Err(r) = sesi.cek_csrf(&csrf) {
        return r;
    }
    if isi.is_empty() {
        return tampil(sesi, nama_file, None, Some("Pilih file .xlsx atau .csv dulu."));
    }
    if isi.len() > MAKS_BYTE {
        return tampil(sesi, nama_file, None, Some(TERLALU_BESAR));
    }
    let hasil = match periksa(&db, &sesi, &isi).await {
        Ok(h) => h,
        Err(Gagal::Isian(_, pesan)) => return tampil(sesi, nama_file, None, Some(pesan)),
        Err(Gagal::Db(e)) => return gagal_server(e),
        Err(Gagal::TidakAda) => return tampil(sesi, nama_file, None, Some(GAGAL_UNGGAH)),
    };
    if aksi != "impor" || !hasil.masalah.is_empty() {
        return tampil(sesi, nama_file, Some(hasil), None);
    }
    match simpan(&db, &sesi, &nama_file, &hasil.siap).await {
        Ok(n) => Redirect::to(&format!("/aset/impor?selesai={n}")).into_response(),
        Err(Gagal::Isian(_, pesan)) => tampil(sesi, nama_file, None, Some(pesan)),
        Err(Gagal::Db(e)) => gagal_server(e),
        Err(Gagal::TidakAda) => tampil(sesi, nama_file, None, Some(GAGAL_UNGGAH)),
    }
}

// ---------- Template ----------

pub async fn template_csv(_sesi: Sesi) -> Response {
    // BOM supaya Excel membacanya sebagai UTF-8; ";" untuk Excel berbahasa Indonesia
    let isi = format!("\u{feff}{}\r\n", KOLOM.join(";"));
    let jenis = (header::CONTENT_TYPE, "text/csv; charset=utf-8");
    ([jenis, (header::CONTENT_DISPOSITION, "attachment; filename=\"template-aset.csv\"")], isi).into_response()
}

pub fn buat_xlsx() -> Result<Vec<u8>, XlsxError> {
    let mut buku = Workbook::new();
    // semua kolom Text: nomor seri, tanggal, dan harga tidak diubah Excel jadi angka (EC-20)
    let teks = Format::new().set_num_format("@");
    let judul = Format::new().set_bold().set_num_format("@");
    let lembar = buku.add_worksheet().set_name("Aset")?;
    for (i, k) in KOLOM.iter().enumerate() {
        let c = i as u16;
        lembar.set_column_format(c, &teks)?;
        lembar.set_column_width(c, 16)?;
        lembar.write_string_with_format(0, c, *k, &judul)?;
    }
    lembar.set_freeze_panes(1, 0)?;
    buku.save_to_buffer()
}

pub fn kirim_xlsx(nama_file: &str, isi: Result<Vec<u8>, XlsxError>) -> Response {
    match isi {
        Ok(isi) => {
            let jenis = (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
            ([jenis, (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{nama_file}\"").as_str())], isi).into_response()
        }
        Err(e) => gagal_server(e),
    }
}

pub async fn template_xlsx(_sesi: Sesi) -> Response {
    kirim_xlsx("template-aset.xlsx", buat_xlsx())
}

// ---------- Ekspor ----------

/// Baris aset → file .xlsx: `kode_aset`, kolom template, lalu `sistem_operasi` dari agent (diabaikan saat diimpor). Semua sel teks kecuali harga (angka, bisa dijumlah).
/// Kolom yang tidak boleh dilihat pelaku tidak dibuat sama sekali (FR-16).
pub fn buat_ekspor(baris: &[aset::Baris], sesi: &Sesi) -> Result<Vec<u8>, XlsxError> {
    let kolom: Vec<(usize, &str)> = std::iter::once(KODE_ASET)
        .chain(KOLOM)
        .chain(std::iter::once("sistem_operasi"))
        .enumerate()
        .filter(|(_, k)| match *k {
            "harga_beli" => sesi.lihat_harga,
            "catatan" => !sesi.viewer(),
            _ => true,
        })
        .collect();
    let mut buku = Workbook::new();
    let teks = Format::new().set_num_format("@");
    let judul = Format::new().set_bold().set_num_format("@");
    let rupiah = Format::new().set_num_format("#,##0");
    let lembar = buku.add_worksheet().set_name("Aset")?;
    for (c, (_, k)) in kolom.iter().enumerate() {
        let c = c as u16;
        lembar.set_column_format(c, if *k == "harga_beli" { &rupiah } else { &teks })?;
        lembar.set_column_width(c, 16)?;
        lembar.write_string_with_format(0, c, *k, &judul)?;
    }
    for (i, b) in baris.iter().enumerate() {
        let r = i as u32 + 1;
        let o = |s: &Option<String>| s.clone().unwrap_or_default();
        let sel = [
            b.kode_aset.clone(),
            b.klien.clone(),
            b.cabang.clone(),
            b.nama.clone(),
            b.jenis_label.into(),
            o(&b.merek),
            o(&b.model),
            o(&b.nomor_seri),
            o(&b.pemakai),
            o(&b.alias),
            o(&b.tgl_beli),
            o(&b.garansi_sampai),
            String::new(), // harga_beli, ditulis sebagai angka di bawah
            b.status_label.into(),
            o(&b.catatan),
            o(&b.os),
        ];
        for (c, (asal, k)) in kolom.iter().enumerate() {
            if let (Some(h), "harga_beli") = (b.harga_beli, *k) {
                lembar.write_number_with_format(r, c as u16, h as f64, &rupiah)?;
            } else if !sel[*asal].is_empty() {
                lembar.write_string_with_format(r, c as u16, &sel[*asal], &teks)?;
            }
        }
    }
    lembar.set_freeze_panes(1, 0)?;
    buku.save_to_buffer()
}

/// Daftar aset sesuai filter halaman Aset (tanpa batas halaman), hanya cabang yang boleh dilihat (BR-04).
pub async fn ekspor(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<aset::Filter>) -> Response {
    let (baris, waktu) = match tokio::try_join!(
        aset::cari(&db, &sesi, &f),
        sqlx::query_scalar::<_, String>("SELECT strftime('%Y%m%d-%H%M', 'now', '+7 hours')").fetch_one(&db)
    ) {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    kirim_xlsx(&format!("aset-{waktu}.xlsx"), buat_ekspor(&baris, &sesi))
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::klien::{DataCabang, DataKlien, simpan_cabang, simpan_klien};

    struct Uji {
        db: SqlitePool,
        admin: Sesi,
        klien_a: i64,
    }

    impl Uji {
        /// semua cabang Klien A
        async fn cabang_a(&self) -> Vec<i64> {
            sqlx::query_scalar("SELECT id FROM cabang WHERE klien_id = ?").bind(self.klien_a).fetch_all(&self.db).await.unwrap()
        }
    }

    async fn siapkan() -> Uji {
        let db = crate::buka_db("sqlite::memory:").await.unwrap();
        sqlx::query("INSERT INTO pengguna (id, username, nama, password_hash, peran) VALUES (1, 'admin', 'Admin', 'x', 'superadmin')")
            .execute(&db)
            .await
            .unwrap();
        let admin = Sesi {
            id_hash: String::new(),
            pengguna_id: 1,
            username: "admin".into(),
            nama: "Admin".into(),
            peran: "superadmin".into(),
            csrf: String::new(),
            ip: None,
            cabang_boleh: None,
            lihat_jaringan: true,
            lihat_harga: true,
        };
        let klien = |nama: &str| DataKlien { nama: nama.into(), catatan: String::new(), aktif: true };
        let cabang = |nama: &str| DataCabang { nama: nama.into(), offset: 420, aktif: true, ..Default::default() };
        let klien_a = simpan_klien(&db, &admin, None, &klien("Klien A")).await.unwrap();
        let klien_b = simpan_klien(&db, &admin, None, &klien("Klien B")).await.unwrap();
        for c in ["Medan", "Binjai"] {
            simpan_cabang(&db, &admin, klien_a, None, &cabang(c)).await.unwrap();
        }
        simpan_cabang(&db, &admin, klien_b, None, &cabang("Denpasar")).await.unwrap();
        Uji { db, admin, klien_a }
    }

    const JUDUL: &str = "klien;cabang;nama;jenis;merek;model;nomor_seri;pemakai;tgl_beli;garansi_sampai;harga_beli;status;catatan";

    fn csv(baris: &[&str]) -> Vec<u8> {
        format!("\u{feff}{JUDUL}\r\n{}\r\n", baris.join("\r\n")).into_bytes()
    }

    fn pesan(h: &Hasil) -> Vec<String> {
        h.masalah.iter().map(|m| format!("Baris {}: {}", m.baris, m.pesan)).collect()
    }

    #[test]
    fn tanggal_dan_angka() {
        assert_eq!(baca_tanggal("31/12/2025").as_deref(), Some("2025-12-31"));
        assert_eq!(baca_tanggal("2025-12-31").as_deref(), Some("2025-12-31"));
        assert_eq!(baca_tanggal("1/2/2025").as_deref(), Some("2025-02-01"));
        assert_eq!(baca_tanggal("29/02/2024").as_deref(), Some("2024-02-29"));
        for salah in ["31/13/2025", "29/02/2025", "31/04/2025", "2025/12", "12/31/2025", "abc", ""] {
            assert_eq!(baca_tanggal(salah), None, "{salah}");
        }
        assert!(notasi_ilmiah("1.23457E+11"));
        assert!(notasi_ilmiah("1,23457E+11"));
        assert!(!notasi_ilmiah("5CG1234XYZ"));
        assert!(!notasi_ilmiah("E+11"));
    }

    #[tokio::test]
    async fn impor_csv_titik_koma() {
        let u = siapkan().await;
        let isi = csv(&[
            "Klien A;Medan;LAPTOP-FIN-01;laptop;HP;ProBook;5cg1111aaa ;Rina;31/12/2025;2027-12-31;12.500.000;;\"Charger; diganti\"",
            "klien a ;binjai;PC-KASIR-01;PC;;;;;;;Rp 7.250.000,00;Rusak;",
            ";;;;;;;;;;;;",
            "Klien B;Denpasar;SRV-DPS-01;Server;;;5CG1111AAA;;;;;;",
        ]);
        let h = periksa(&u.db, &u.admin, &isi).await.unwrap();
        assert!(h.masalah.is_empty(), "{:?}", pesan(&h));
        // AC-13.8: ringkasan
        assert_eq!((h.siap.len(), h.klien, h.cabang), (3, 2, 3));
        let n = simpan(&u.db, &u.admin, "aset.csv", &h.siap).await.unwrap();
        assert_eq!(n, 3);
        // AC-13.3, AC-13.4
        let rows: Vec<(String, String, Option<String>, Option<i64>, Option<String>, String)> =
            sqlx::query_as("SELECT kode_aset, nama, nomor_seri, harga_beli, tgl_beli, status FROM aset ORDER BY id")
                .fetch_all(&u.db)
                .await
                .unwrap();
        assert_eq!(rows[0], ("AST-000001".into(), "LAPTOP-FIN-01".into(), Some("5CG1111AAA".into()), Some(12_500_000), Some("2025-12-31".into()), "aktif".into()));
        assert_eq!((rows[1].3, rows[1].5.as_str()), (Some(7_250_000), "rusak"));
        // AC-13.1: audit jumlah
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'aset.import'").fetch_one(&u.db).await.unwrap();
        assert_eq!(detail, r#"{"file":"aset.csv","jumlah":3}"#);
    }

    #[tokio::test]
    async fn semua_atau_tidak_sama_sekali() {
        let u = siapkan().await;
        let fin = aset::Data {
            nama: "LAPTOP-FIN-03".into(),
            jenis: "laptop".into(),
            status: "aktif".into(),
            nomor_seri: "5CG1234XYZ".into(),
            cabang_id: 1,
            ..Default::default()
        };
        aset::simpan(&u.db, &u.admin, None, &fin).await.unwrap();
        let isi = csv(&[
            "Klien A;Medan;PC-01;PC;;;;;;;;;",                       // baris 2 ok
            "Klien A;Binjai;PC-02;PC;;;5cg1234xyz;;;;;;",             // 3: AC-13.2
            "Klien A;Medan;PC-03;PC;;;;;;;1.250,50;;",                // 4: AC-13.3
            "Klien A;Medan;PC-04;PC;;;;;31/13/2025;;;;",              // 5: AC-13.4
            "Klien A;Medan;PC-05;PC;;;1.23457E+11;;;;;;",             // 6: AC-13.6
            "Klien C;Medan;PC-06;PC;;;;;;;;;",                        // 7
            "Klien A;Kisaran;PC-07;PC;;;;;;;;;",                      // 8
            "Klien A;Medan;PC-08;Kulkas;;;;;;;;;",                    // 9
            "Klien A;Medan;PC-09;PC;;;ABC1;;;;;;",                    // 10: EC-22
            "Klien A;Binjai;PC-10;PC;;;abc1;;;;;;",                   // 11: EC-22
            "Klien A;Medan;;PC;;;;;;;;;",                             // 12
            "Klien A;Medan;PC-12;PC;;;;;;;-5000;;",                   // 13
            "Klien A;Medan;PC-13;PC;;;;;#N/A;;;;",                    // 14
        ]);
        let h = periksa(&u.db, &u.admin, &isi).await.unwrap();
        assert_eq!(
            pesan(&h),
            [
                "Baris 3: Nomor seri 5CG1234XYZ sudah dipakai aset LAPTOP-FIN-03",
                "Baris 4: Harga beli harus bilangan bulat Rupiah",
                "Baris 5: Tanggal beli tidak valid. Pakai 31/12/2025 atau 2025-12-31.",
                "Baris 6: Nomor seri rusak karena format angka Excel. Ubah format kolom menjadi Text, lalu simpan ulang.",
                "Baris 7: Klien 'Klien C' tidak ditemukan",
                "Baris 8: Cabang 'Kisaran' tidak ditemukan di klien 'Klien A'",
                "Baris 9: Jenis harus salah satu dari PC, Laptop, Server, Printer, Router, CCTV, HP, Lainnya",
                "Baris 10: Nomor seri ABC1 dipakai juga di baris 11",
                "Baris 11: Nomor seri ABC1 dipakai juga di baris 10",
                "Baris 12: Nama wajib diisi, maksimal 100 karakter",
                "Baris 13: Harga beli tidak boleh negatif",
                "Baris 14: Sel berisi error Excel #N/A. Isi nilainya langsung, bukan rumus.",
            ]
        );
        assert_eq!((h.diperiksa, h.baris_bermasalah), (13, 12));
        let jumlah: i64 = sqlx::query_scalar("SELECT count(*) FROM aset").fetch_one(&u.db).await.unwrap();
        assert_eq!(jumlah, 1, "tidak ada yang tersimpan");
    }

    #[tokio::test]
    async fn batas_file_dan_akses() {
        let u = siapkan().await;
        // AC-13.5: IT dibatasi ke Klien A
        let sari = Sesi { peran: "it".into(), cabang_boleh: Some(u.cabang_a().await), ..u.admin.clone() };
        let h = periksa(&u.db, &sari, &csv(&["Klien A;Medan;PC-01;PC;;;;;;;;;", "Klien B;Denpasar;PC-02;PC;;;;;;;;;"])).await.unwrap();
        assert_eq!(pesan(&h), ["Baris 3: Klien 'Klien B' tidak ditemukan"]);
        // AC-13.9: bukan UTF-8 (é dalam Latin-1)
        let latin1 = b"klien,cabang,nama,jenis\nKlien A,Medan,Caf\xe9,PC\n";
        assert!(matches!(periksa(&u.db, &u.admin, latin1).await, Err(Gagal::Isian(_, "Simpan ulang file sebagai CSV UTF-8"))));
        // pemisah koma juga dikenali; kolom boleh tidak lengkap asal 4 kolom wajib ada
        let koma = b"klien,cabang,nama,jenis\nKlien A,Medan,\"PC, lantai 2\",PC\n";
        assert_eq!(periksa(&u.db, &u.admin, koma).await.unwrap().siap.len(), 1);
        assert!(matches!(periksa(&u.db, &u.admin, b"nama,jenis\nPC-01,PC\n").await, Err(Gagal::Isian("umum", _))));
        // AC-13.7 dan AC-13.10
        let baris: Vec<String> = (0..2001).map(|i| format!("Klien A;Medan;PC-{i:04};PC;;;SN{i:04};;;;;;")).collect();
        let baris: Vec<&str> = baris.iter().map(String::as_str).collect();
        assert!(matches!(periksa(&u.db, &u.admin, &csv(&baris)).await, Err(Gagal::Isian(_, "Maksimal 2.000 baris per file"))));
        let mulai = std::time::Instant::now();
        let h = periksa(&u.db, &u.admin, &csv(&baris[..2000])).await.unwrap();
        assert_eq!(simpan(&u.db, &u.admin, "besar.csv", &h.siap).await.unwrap(), 2000);
        assert!(mulai.elapsed().as_secs() < 10, "{:?}", mulai.elapsed());
    }

    #[tokio::test]
    async fn impor_xlsx() {
        let u = siapkan().await;
        // template + 1 baris: nomor seri dan harga disimpan Excel sebagai angka, tanggal sebagai sel tanggal
        let mut buku = Workbook::new();
        let lembar = buku.add_worksheet();
        for (i, k) in KOLOM.iter().enumerate() {
            lembar.write_string(0, i as u16, *k).unwrap();
        }
        let tanggal = Format::new().set_num_format("dd/mm/yyyy");
        lembar.write_row(1, 0, ["Klien A", "Medan", "LAPTOP-FIN-04", "Laptop"]).unwrap();
        lembar.write_number(1, 6, 123456789012.0).unwrap();
        lembar.write_number_with_format(1, 9, 46022.0, &tanggal).unwrap(); // 31 Des 2025
        lembar.write_number(1, 11, 12500000.0).unwrap();
        lembar.write_string(2, 2, "").unwrap(); // baris kosong dilewati
        lembar.write_row(3, 0, ["Klien A", "Binjai", "PC-01", "pc"]).unwrap();
        lembar.write_number(3, 11, 1250.5).unwrap();
        let isi = buku.save_to_buffer().unwrap();
        let h = periksa(&u.db, &u.admin, &isi).await.unwrap();
        assert_eq!(pesan(&h), ["Baris 4: Harga beli harus bilangan bulat Rupiah"]);
        let n = &h.siap[0].1;
        assert_eq!((n.nomor_seri.as_deref(), n.tgl_beli.as_deref(), n.harga_beli), (Some("123456789012"), Some("2025-12-31"), Some(12_500_000)));
        // template unduhan bisa dibaca lagi: judul saja → belum ada data
        let template = buat_xlsx().unwrap();
        assert!(matches!(periksa(&u.db, &u.admin, &template).await, Err(Gagal::Isian(_, "Belum ada baris data di bawah baris judul."))));
    }

    #[tokio::test]
    async fn ekspor_lalu_impor_lagi() {
        let u = siapkan().await;
        let isi = csv(&[
            "Klien A;Medan;UPS-01;Lainnya;APC;BX1200;12345678901234;Kasir;;2024-01-31;1.250.000;Rusak;Baterai drop",
            "Klien A;Binjai;PC-01;PC;;;;;;;;;",
            "Klien B;Denpasar;SRV-DPS-01;Server;;;;;;;;;",
        ]);
        let h = periksa(&u.db, &u.admin, &isi).await.unwrap();
        assert!(h.masalah.is_empty(), "{:?}", pesan(&h));
        simpan(&u.db, &u.admin, "a.csv", &h.siap).await.unwrap();
        sqlx::query("UPDATE aset SET alias = 'UPS kasir' WHERE nama = 'UPS-01'").execute(&u.db).await.unwrap();
        // IT dibatasi Klien A + filter status rusak → hanya UPS-01
        let sari = Sesi { peran: "it".into(), cabang_boleh: Some(u.cabang_a().await), ..u.admin.clone() };
        let semua = aset::cari(&u.db, &sari, &aset::Filter::default()).await.unwrap();
        assert_eq!(semua.len(), 2, "aset Klien B tidak ikut");
        let rusak = aset::cari(&u.db, &sari, &aset::Filter { status: Some("rusak".into()), ..Default::default() }).await.unwrap();
        // FR-16: Viewer tidak mendapat kolom harga dan catatan, bukan sekadar kosong
        let bos = Sesi { peran: "viewer".into(), lihat_harga: false, ..sari.clone() };
        let baris = baca_file(&buat_ekspor(&rusak, &bos).unwrap()).unwrap();
        assert_eq!(&baris[0].1[12..], ["status", "sistem_operasi"]);
        assert!(baris.iter().all(|b| !b.1.iter().any(|s| s == "harga_beli" || s == "catatan" || s == "1250000" || s == "Baterai drop")), "{baris:?}");
        assert_eq!(&baris[1].1[11..], ["2024-01-31", "Rusak", ""]);
        let file = buat_ekspor(&rusak, &sari).unwrap();
        let baris = baca_file(&file).unwrap();
        assert_eq!(baris[0].1[0], "kode_aset");
        assert_eq!((&baris[0].1[1..15], baris[0].1[15].as_str()), (&KOLOM.map(String::from)[..], "sistem_operasi"));
        assert_eq!(
            baris[1].1,
            ["AST-000001", "Klien A", "Medan", "UPS-01", "Lainnya", "APC", "BX1200", "12345678901234", "Kasir", "UPS kasir", "", "2024-01-31", "1250000", "Rusak", "Baterai drop", ""]
        );
        assert_eq!(baris.len(), 2);
        // EC-28: diimpor apa adanya → ditolak, tidak ada yang dobel
        let h = periksa(&u.db, &u.admin, &file).await.unwrap();
        assert_eq!(pesan(&h), ["Baris 2: Aset AST-000001 sudah ada. Impor hanya untuk aset baru: hapus baris ini, atau kosongkan kode_aset jika memang aset lain."]);
        // baris salinan dengan kode_aset kosong dan nomor seri lain → aset baru, alias ikut
        let mut buku = Workbook::new();
        let lembar = buku.add_worksheet();
        for (c, s) in baris[0].1.iter().enumerate() {
            lembar.write_string(0, c as u16, s).unwrap();
        }
        let mut salinan = baris[1].1.clone();
        (salinan[0], salinan[3], salinan[7], salinan[9]) = (String::new(), "UPS-02".into(), "SN-UPS-02".into(), "UPS gudang".into());
        for (c, s) in salinan.iter().enumerate() {
            lembar.write_string(1, c as u16, s).unwrap();
        }
        let h = periksa(&u.db, &u.admin, &buku.save_to_buffer().unwrap()).await.unwrap();
        assert!(h.masalah.is_empty(), "{:?}", pesan(&h));
        let n = &h.siap[0].1;
        assert_eq!((n.alias.as_deref(), n.harga_beli, n.status.as_str()), (Some("UPS gudang"), Some(1_250_000), "rusak"));
    }
}
