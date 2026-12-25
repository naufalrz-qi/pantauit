//! FR-08: catatan aktivitas dan laporannya per periode. Diubah oleh pembuatnya atau Superadmin,
//! dihapus hanya oleh Superadmin (BR-06). Viewer hanya melihat, sebatas cabangnya (BR-04).

use std::cmp::Reverse;
use std::collections::BTreeMap;

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, XlsxError};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{SqliteConnection, SqlitePool};

use crate::aset::{DIUBAH_ORANG_LAIN, Grup, Opsi, PER_HALAMAN, label, opsi, panjang, pilihan_cabang, tanggal};
use crate::audit::{self, Audit, beda};
use crate::auth::{FormCsrf, Sesi};
use crate::impor::kirim_xlsx;
use crate::web::{Gagal, angka, galat, gagal_server, halaman, id_url, isi, query, tak_ada};

pub const JENIS: [(&str, &str); 4] =
    [("perbaikan", "Perbaikan"), ("instalasi", "Instalasi"), ("maintenance", "Maintenance"), ("lainnya", "Lainnya")];

// ---------- Daftar (juga dipakai detail aset dan cabang) ----------

#[derive(sqlx::FromRow)]
pub struct Baris {
    pub id: i64,
    jenis: String,
    tgl_kerja: String,
    keterangan: String,
    pub aset: Option<String>,
    kode_aset: Option<String>,
    klien: String,
    pub cabang: String,
    pub teknisi: String,
    total: i64,
}

impl Baris {
    pub fn jenis(&self) -> &'static str {
        label(&JENIS, &self.jenis)
    }
    pub fn tgl(&self) -> String {
        tanggal(&self.tgl_kerja)
    }
    /// Baris pertama keterangan; isi lengkapnya di halaman aktivitas.
    pub fn judul(&self) -> &str {
        self.keterangan.lines().next().unwrap_or_default()
    }
}

#[derive(Deserialize, Default)]
pub struct Filter {
    pub klien: Option<String>,
    pub cabang: Option<String>,
    pub aset: Option<String>,
    pub jenis: Option<String>,
    /// "tahun" (tahun), "bulan" (tahun + bulan), "tanggal" (dari + sampai), atau kosong = semua waktu
    pub periode: Option<String>,
    pub tahun: Option<String>,
    pub bulan: Option<String>,
    pub dari: Option<String>,
    pub sampai: Option<String>,
    pub hal: Option<String>,
    pub tersimpan: Option<String>,
}

const BULAN: [&str; 12] =
    ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"];

impl Filter {
    /// Buang isian periode yang tidak dipakai: browser tetap mengirim isian yang disembunyikan.
    fn rapikan(mut self) -> Self {
        let ada_tanggal = isi(&self.dari).or(isi(&self.sampai)).is_some();
        let tahun = angka(&self.tahun).filter(|t| (1900..=9999).contains(t));
        let bulan = angka(&self.bulan).filter(|b| (1..=12).contains(b));
        let periode = match (self.periode.as_deref(), tahun, bulan) {
            (Some("tahun"), Some(_), _) | (Some("bulan"), Some(_), None) => Some("tahun"),
            (Some("bulan"), Some(_), Some(_)) => Some("bulan"),
            (Some("tanggal") | None, ..) if ada_tanggal => Some("tanggal"), // None: tautan lama tanpa periode
            _ => None,
        };
        self.tahun = tahun.filter(|_| matches!(periode, Some("tahun" | "bulan"))).map(|t| t.to_string());
        self.bulan = bulan.filter(|_| periode == Some("bulan")).map(|b| b.to_string());
        if periode != Some("tanggal") {
            (self.dari, self.sampai) = (None, None);
        }
        self.periode = periode.map(str::to_owned);
        self
    }

    /// Tanggal awal dan akhir (ikut dihitung). Dibandingkan sebagai teks, jadi "-31" aman untuk semua bulan.
    fn rentang(&self) -> (Option<String>, Option<String>) {
        match (angka(&self.tahun), angka(&self.bulan)) {
            (Some(t), Some(b)) => (Some(format!("{t}-{b:02}-01")), Some(format!("{t}-{b:02}-31"))),
            (Some(t), None) => (Some(format!("{t}-01-01")), Some(format!("{t}-12-31"))),
            _ => (isi(&self.dari).map(str::to_owned), isi(&self.sampai).map(str::to_owned)),
        }
    }

    /// "Desember 2026", "Tahun 2026", "1 Des 2026 – 5 Des 2026"
    fn judul_periode(&self) -> String {
        match (angka(&self.tahun), angka(&self.bulan), isi(&self.dari), isi(&self.sampai)) {
            (Some(t), Some(b), ..) => format!("{} {t}", BULAN[b as usize - 1]),
            (Some(t), ..) => format!("Tahun {t}"),
            (_, _, Some(d), Some(s)) if d == s => tanggal(d),
            (_, _, Some(d), Some(s)) => format!("{} – {}", tanggal(d), tanggal(s)),
            (_, _, Some(d), None) => format!("Sejak {}", tanggal(d)),
            (_, _, None, Some(s)) => format!("Sampai {}", tanggal(s)),
            _ => "Semua waktu".into(),
        }
    }

    /// Filter selain periode, untuk tautan yang mengganti periodenya saja.
    fn query_dasar(&self) -> String {
        query(&[("klien", &self.klien), ("cabang", &self.cabang), ("aset", &self.aset), ("jenis", &self.jenis)])
    }

    fn query(&self) -> String {
        self.query_dasar()
            + &query(&[
                ("periode", &self.periode),
                ("tahun", &self.tahun),
                ("bulan", &self.bulan),
                ("dari", &self.dari),
                ("sampai", &self.sampai),
            ])
    }
}

/// Tabel dan saringan yang sama untuk daftar, ekspor, dan ringkasan. Pasangannya `ikat!` (parameter ?1 sampai ?7).
macro_rules! saring {
    () => {
        " FROM aktivitas t
         JOIN cabang c ON c.id = t.cabang_id
         JOIN klien k ON k.id = c.klien_id
         JOIN pengguna p ON p.id = t.dibuat_oleh
         LEFT JOIN aset a ON a.id = t.aset_id
         WHERE (?1 IS NULL OR t.cabang_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR c.klien_id = ?2)
           AND (?3 IS NULL OR t.cabang_id = ?3)
           AND (?4 IS NULL OR t.aset_id = ?4)
           AND (?5 IS NULL OR t.jenis = ?5)
           AND (?6 IS NULL OR t.tgl_kerja >= ?6)
           AND (?7 IS NULL OR t.tgl_kerja <= ?7) "
    };
}
macro_rules! ikat {
    ($sql:expr, $sesi:expr, $f:expr) => {{
        let (dari, sampai) = $f.rentang();
        sqlx::query_as($sql)
            .bind($sesi.filter_cabang())
            .bind(angka(&$f.klien))
            .bind(angka(&$f.cabang))
            .bind(angka(&$f.aset))
            .bind(isi(&$f.jenis))
            .bind(dari)
            .bind(sampai)
    }};
}

pub async fn cari(db: &SqlitePool, sesi: &Sesi, f: &Filter, batas: i64, lewati: i64) -> sqlx::Result<Vec<Baris>> {
    let sql = concat!(
        "SELECT t.id, t.jenis, t.tgl_kerja, t.keterangan, a.nama AS aset, a.kode_aset, k.nama AS klien,
                c.nama AS cabang, p.username AS teknisi, count(*) OVER () AS total",
        saring!(),
        "ORDER BY t.tgl_kerja DESC, t.id DESC LIMIT ?8 OFFSET ?9"
    );
    ikat!(sql, sesi, f).bind(batas).bind(lewati).fetch_all(db).await
}

/// Panel "Aktivitas IT" di beranda.
pub struct Ringkas {
    /// (jumlah, query laporan bulan itu)
    pub bulan_ini: (i64, String),
    pub bulan_lalu: (i64, String),
    /// "9 perbaikan, 3 instalasi" bulan ini
    pub jenis: String,
    /// 14 hari terakhir, hari ini paling akhir
    pub hari: Vec<Hari>,
    /// jumlah di hari tersibuk
    pub maks: i64,
}

pub struct Hari {
    pub iso: String,
    /// "12 Des"
    pub label: String,
    pub jumlah: i64,
    /// tinggi kolom, 0–100; 100 = hari tersibuk, minimal 4 aktivitas supaya 1 aktivitas tidak tampak penuh
    pub persen: i64,
}

/// `hari_ini` = tanggal WIB "2026-12-22".
pub async fn ringkas(db: &SqlitePool, sesi: &Sesi, klien: Option<String>, hari_ini: &str) -> sqlx::Result<Ringkas> {
    let awal: String = sqlx::query_scalar("SELECT date(?, 'start of month', '-1 month')").bind(hari_ini).fetch_one(db).await?;
    let tgl: Vec<String> =
        sqlx::query_scalar("WITH RECURSIVE h(i) AS (SELECT 13 UNION ALL SELECT i - 1 FROM h WHERE i > 0) SELECT date(?, '-' || i || ' days') FROM h")
            .bind(hari_ini)
            .fetch_all(db)
            .await?;
    let f = Filter { klien, dari: Some(awal.clone()), ..Default::default() };
    let rows: Vec<(String, String, i64)> =
        ikat!(concat!("SELECT t.tgl_kerja, t.jenis, count(*)", saring!(), "GROUP BY 1, 2"), sesi, f).fetch_all(db).await?;
    let jumlah = |awalan: &str, jenis: Option<&str>| -> i64 {
        rows.iter().filter(|r| r.0.starts_with(awalan) && jenis.is_none_or(|j| r.1 == j)).map(|r| r.2).sum()
    };
    let bulan = |iso: &str| {
        let q = Filter {
            klien: f.klien.clone(),
            periode: Some("bulan".into()),
            tahun: iso.get(..4).map(Into::into),
            bulan: iso.get(5..7).map(Into::into),
            ..Default::default()
        };
        let b = iso.get(..7).unwrap_or(iso);
        (jumlah(b, None), q.rapikan().query())
    };
    let ini = hari_ini.get(..7).unwrap_or(hari_ini);
    let jenis: Vec<String> = JENIS
        .iter()
        .map(|(kode, label)| (jumlah(ini, Some(kode)), label.to_lowercase()))
        .filter(|j| j.0 > 0)
        .map(|(n, label)| format!("{n} {label}"))
        .collect();
    let per_hari: Vec<i64> = tgl.iter().map(|t| jumlah(t, None)).collect();
    let maks = per_hari.iter().copied().max().unwrap_or(0);
    let hari = tgl
        .into_iter()
        .zip(per_hari)
        .map(|(iso, jumlah)| {
            let label = tanggal(&iso).rsplit_once(' ').map_or_else(|| iso.clone(), |x| x.0.to_owned());
            Hari { iso, label, jumlah, persen: jumlah * 100 / maks.max(4) }
        })
        .collect();
    Ok(Ringkas { bulan_ini: bulan(hari_ini), bulan_lalu: bulan(&awal), jenis: jenis.join(", "), hari, maks })
}

/// Satu kolom di panel Ringkasan: jumlah aktivitas per bulan, jenis, cabang, atau teknisi.
struct Rekap {
    judul: &'static str,
    /// (nama, jumlah, tautan)
    baris: Vec<(String, i64, Option<String>)>,
}

async fn rekap(db: &SqlitePool, sesi: &Sesi, f: &Filter) -> sqlx::Result<Vec<Rekap>> {
    type Row = (String, String, String, String, i64);
    let sql = concat!(
        "SELECT substr(t.tgl_kerja, 6, 2), t.jenis, c.nama || ', ' || k.nama, p.username, count(*)",
        saring!(),
        "GROUP BY 1, 2, 3, 4"
    );
    let rows: Vec<Row> = ikat!(sql, sesi, f).fetch_all(db).await?;
    let jumlah = |kunci: fn(&Row) -> &str| {
        let mut h: BTreeMap<String, i64> = BTreeMap::new();
        for r in &rows {
            *h.entry(kunci(r).to_owned()).or_default() += r.4;
        }
        h
    };
    let terbanyak = |judul, kunci: fn(&Row) -> &str| {
        let mut baris: Vec<_> = jumlah(kunci).into_iter().map(|(nama, n)| (nama, n, None)).collect();
        baris.sort_by_key(|b| Reverse(b.1));
        Rekap { judul, baris }
    };
    let mut hasil = Vec::new();
    if let (Some(tahun), None) = (angka(&f.tahun), angka(&f.bulan)) {
        let baris = jumlah(|r| &r.0)
            .into_iter()
            .filter_map(|(b, n)| {
                let b: usize = b.parse().ok()?;
                Some((BULAN.get(b.wrapping_sub(1))?.to_string(), n, Some(format!("{}periode=bulan&tahun={tahun}&bulan={b}", f.query_dasar()))))
            })
            .collect();
        hasil.push(Rekap { judul: "Bulan", baris });
    }
    hasil.push(terbanyak("Jenis", |r| label(&JENIS, &r.1)));
    hasil.push(terbanyak("Cabang", |r| &r.2));
    hasil.push(terbanyak("Teknisi", |r| &r.3));
    Ok(hasil)
}

#[derive(Template)]
#[template(path = "aktivitas.html")]
struct HalamanDaftar {
    menu: &'static str,
    sesi: Sesi,
    klien_dipilih: i64,
    cabang_dipilih: i64,
    /// filter dari halaman aset: (id, nama)
    aset: Option<(i64, String)>,
    jenis: Vec<Opsi>,
    periode: String,
    judul_periode: String,
    /// (tahun, terpilih), terbaru di atas
    tahun: Vec<(i64, bool)>,
    /// (nomor, nama, terpilih)
    bulan: Vec<(i64, &'static str, bool)>,
    dari_tgl: String,
    sampai_tgl: String,
    /// tautan cepat: (label, query, sedang dipakai)
    pintas: [(&'static str, String, bool); 3],
    rekap: Vec<Rekap>,
    jumlah_filter: usize,
    grup: Vec<Grup>,
    baris: Vec<Baris>,
    total: i64,
    dari: i64,
    sampai: i64,
    hal: i64,
    query: String,
    pesan: Option<&'static str>,
}

/// Yang terakhir: tahun aktivitas terlama dan tanggal hari ini (WIB).
type IsiDaftar = (Vec<Grup>, Vec<Baris>, Option<(i64, String)>, Vec<Rekap>, (Option<i64>, String));

async fn muat_daftar(db: &SqlitePool, sesi: &Sesi, f: &Filter, dari: i64) -> sqlx::Result<IsiDaftar> {
    let grup = pilihan_cabang(db, sesi, false, None, 0).await?;
    let baris = cari(db, sesi, f, PER_HALAMAN as i64, dari).await?;
    let aset: Option<(i64, String, i64)> =
        sqlx::query_as("SELECT id, nama, cabang_id FROM aset WHERE id = ?").bind(angka(&f.aset)).fetch_optional(db).await?;
    let aset = aset.filter(|a| sesi.boleh_cabang(a.2)).map(|(id, nama, _)| (id, nama));
    let waktu = sqlx::query_as("SELECT CAST(min(substr(tgl_kerja, 1, 4)) AS INTEGER), date('now', '+7 hours') FROM aktivitas").fetch_one(db).await?;
    Ok((grup, baris, aset, rekap(db, sesi, f).await?, waktu))
}

pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let f = f.rapikan();
    let hal = angka(&f.hal).unwrap_or(1).clamp(1, 100_000);
    let dari = (hal - 1) * PER_HALAMAN as i64;
    let (grup, baris, aset, rekap, (terlama, hari_ini)) = match muat_daftar(&db, &sesi, &f, dari).await {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let bagian = |r: std::ops::Range<usize>| hari_ini.get(r).and_then(|s| s.parse::<i64>().ok()).unwrap_or(1);
    let (tahun_ini, bulan_ini) = (bagian(0..4), bagian(5..7));
    let tahun_dipilih = angka(&f.tahun).unwrap_or(tahun_ini);
    let bulan_dipilih = angka(&f.bulan).unwrap_or(bulan_ini);
    let kueri = f.query();
    let pintas = [
        ("Hari ini", format!("periode=tanggal&dari={hari_ini}&sampai={hari_ini}&")),
        ("Bulan ini", format!("periode=bulan&tahun={tahun_ini}&bulan={bulan_ini}&")),
        ("Tahun ini", format!("periode=tahun&tahun={tahun_ini}&")),
    ]
    .map(|(label, periode)| {
        let q = f.query_dasar() + &periode;
        let on = q == kueri;
        (label, q, on)
    });
    let h = HalamanDaftar {
        menu: "aktivitas",
        sesi,
        judul_periode: f.judul_periode(),
        periode: f.periode.clone().unwrap_or_default(),
        tahun: (terlama.unwrap_or(tahun_ini).min(tahun_dipilih)..=tahun_ini.max(tahun_dipilih)).rev().take(50).map(|t| (t, t == tahun_dipilih)).collect(),
        bulan: (1..).zip(BULAN).map(|(n, nama)| (n, nama, n == bulan_dipilih)).collect(),
        pintas,
        rekap,
        klien_dipilih: angka(&f.klien).unwrap_or(0),
        cabang_dipilih: angka(&f.cabang).unwrap_or(0),
        aset,
        jenis: opsi(&JENIS, isi(&f.jenis).unwrap_or_default()),
        dari_tgl: isi(&f.dari).unwrap_or_default().to_owned(),
        sampai_tgl: isi(&f.sampai).unwrap_or_default().to_owned(),
        jumlah_filter: [&f.klien, &f.cabang, &f.aset, &f.jenis, &f.periode].iter().filter(|v| isi(v).is_some()).count(),
        grup,
        total: baris.first().map_or(0, |b| b.total),
        dari,
        sampai: dari + baris.len() as i64,
        baris,
        hal,
        query: kueri,
        pesan: f.tersimpan.is_some().then_some("Aktivitas dihapus"),
    };
    halaman(StatusCode::OK, h)
}

// ---------- Ekspor ----------

/// Baris aktivitas → .xlsx untuk laporan: tanggal kerja berupa tanggal Excel (bisa difilter per bulan), sisanya teks.
pub fn buat_ekspor(baris: &[Baris]) -> Result<Vec<u8>, XlsxError> {
    const KOLOM: [(&str, f64); 8] = [
        ("Tanggal kerja", 14.0),
        ("Jenis", 13.0),
        ("Klien", 18.0),
        ("Cabang", 18.0),
        ("Aset", 22.0),
        ("Kode aset", 14.0),
        ("Teknisi", 12.0),
        ("Keterangan", 60.0),
    ];
    let mut buku = Workbook::new();
    let judul = Format::new().set_bold();
    let teks = Format::new().set_num_format("@").set_text_wrap().set_align(FormatAlign::Top);
    let tgl = Format::new().set_num_format("dd/mm/yyyy").set_align(FormatAlign::Top);
    let lembar = buku.add_worksheet().set_name("Aktivitas")?;
    for (c, (k, lebar)) in KOLOM.iter().enumerate() {
        lembar.set_column_width(c as u16, *lebar)?;
        lembar.write_string_with_format(0, c as u16, *k, &judul)?;
    }
    for (i, b) in baris.iter().enumerate() {
        let r = i as u32 + 1;
        match ExcelDateTime::parse_from_str(&b.tgl_kerja) {
            Ok(d) => lembar.write_datetime_with_format(r, 0, &d, &tgl)?,
            Err(_) => lembar.write_string_with_format(r, 0, &b.tgl_kerja, &teks)?,
        };
        let sel = [
            b.jenis(),
            &b.klien,
            &b.cabang,
            b.aset.as_deref().unwrap_or("Tanpa aset"),
            b.kode_aset.as_deref().unwrap_or_default(),
            &b.teknisi,
            &b.keterangan,
        ];
        for (c, isi) in sel.iter().enumerate() {
            lembar.write_string_with_format(r, c as u16 + 1, *isi, &teks)?;
        }
    }
    lembar.autofilter(0, 0, baris.len() as u32, KOLOM.len() as u16 - 1)?;
    lembar.set_freeze_panes(1, 0)?;
    buku.save_to_buffer()
}

/// Semua aktivitas sesuai filter dan periode halaman Aktivitas (tanpa batas halaman), hanya cabang yang boleh dilihat (BR-04).
pub async fn ekspor(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let f = f.rapikan();
    let (baris, waktu) = match tokio::try_join!(
        cari(&db, &sesi, &f, -1, 0),
        sqlx::query_scalar::<_, String>("SELECT strftime('%Y%m%d-%H%M', 'now', '+7 hours')").fetch_one(&db)
    ) {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    kirim_xlsx(&format!("aktivitas-{waktu}.xlsx"), buat_ekspor(&baris))
}

// ---------- Simpan ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Data {
    pub csrf: String,
    /// kosong = tanpa aset
    pub aset_id: String,
    pub cabang_id: String,
    pub jenis: String,
    pub tgl_kerja: String,
    pub keterangan: String,
    pub versi: i64,
}

impl Data {
    fn aset(&self) -> Option<i64> {
        self.aset_id.trim().parse().ok()
    }
    fn cabang(&self) -> Option<i64> {
        self.cabang_id.trim().parse().ok()
    }
}

/// Tambah (`id` None) atau ubah aktivitas + audit dalam satu transaction.
/// Yang bisa diubah: jenis, tanggal kerja, keterangan. Hak ubah (BR-06) dicek di handler lewat `boleh_ubah`.
pub async fn simpan(db: &SqlitePool, pelaku: &Sesi, id: Option<i64>, d: &Data) -> Result<i64, Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let id = simpan_di(&mut tx, pelaku, id, d).await?;
    tx.commit().await?;
    Ok(id)
}

/// Isi `simpan`, di transaction pemanggilnya; dipakai juga saat tiket selesai (BR-28).
pub async fn simpan_di(tx: &mut SqliteConnection, pelaku: &Sesi, id: Option<i64>, d: &Data) -> Result<i64, Gagal> {
    // browser mengirim baris baru textarea sebagai CRLF; dihitung 1 karakter seperti maxlength
    let keterangan = d.keterangan.replace("\r\n", "\n").trim().to_owned();

    // tempat kerja: dari aktivitas lama, dari aset, atau cabang yang dipilih → (klien, cabang, offset zona)
    let tempat: Option<(i64, i64, i64)> = sqlx::query_as(
        "SELECT klien_id, id, utc_offset_menit FROM cabang
         WHERE id = CASE WHEN ?1 IS NOT NULL THEN (SELECT cabang_id FROM aktivitas WHERE id = ?1)
                         WHEN ?2 IS NOT NULL THEN (SELECT cabang_id FROM aset WHERE id = ?2)
                         ELSE ?3 END",
    )
    .bind(id)
    .bind(d.aset())
    .bind(d.cabang())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((klien_id, cabang_id, offset)) = tempat.filter(|t| pelaku.boleh_cabang(t.1)) else {
        return Err(Gagal::TidakAda); // EC-13
    };

    if label(&JENIS, &d.jenis).is_empty() {
        return Err(Gagal::Isian("jenis", "Pilih jenis aktivitas"));
    }
    let (sah, masa_depan): (bool, bool) = sqlx::query_as("SELECT ?1 IS date(?1), ?1 > date('now', ?2 || ' minutes')")
        .bind(&d.tgl_kerja)
        .bind(offset)
        .fetch_one(&mut *tx)
        .await?;
    if !sah {
        return Err(Gagal::Isian("tgl_kerja", "Isi tanggal kerja"));
    }
    if masa_depan {
        return Err(Gagal::Isian("tgl_kerja", "Tanggal kerja tidak boleh di masa depan"));
    }
    match panjang(&keterangan) {
        0 => return Err(Gagal::Isian("keterangan", "Keterangan wajib diisi")),
        1..5 => return Err(Gagal::Isian("keterangan", "Keterangan minimal 5 karakter")),
        5..=2000 => {}
        _ => return Err(Gagal::Isian("keterangan", "Keterangan maksimal 2.000 karakter")),
    }

    let mut detail = Map::new();
    let (id, aksi) = match id {
        None => {
            let id = sqlx::query(
                "INSERT INTO aktivitas (cabang_id, aset_id, jenis, tgl_kerja, keterangan, dibuat_oleh) VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(cabang_id)
            .bind(d.aset())
            .bind(&d.jenis)
            .bind(&d.tgl_kerja)
            .bind(&keterangan)
            .bind(pelaku.pengguna_id)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
            detail = detail_penuh(&d.jenis, &d.tgl_kerja, &keterangan);
            (id, "aktivitas.buat")
        }
        Some(id) => {
            let (jenis, tgl, ket): (String, String, String) =
                sqlx::query_as("SELECT jenis, tgl_kerja, keterangan FROM aktivitas WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
            let hasil = sqlx::query(
                "UPDATE aktivitas SET jenis = ?, tgl_kerja = ?, keterangan = ?, versi = versi + 1,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 WHERE id = ? AND versi = ?",
            )
            .bind(&d.jenis)
            .bind(&d.tgl_kerja)
            .bind(&keterangan)
            .bind(id)
            .bind(d.versi)
            .execute(&mut *tx)
            .await?;
            if hasil.rows_affected() == 0 {
                return Err(Gagal::Isian("umum", DIUBAH_ORANG_LAIN)); // EC-12
            }
            beda(&mut detail, "jenis", &jenis, &d.jenis);
            beda(&mut detail, "tgl_kerja", &tgl, &d.tgl_kerja);
            beda(&mut detail, "keterangan", &ket, &keterangan);
            (id, "aktivitas.ubah")
        }
    };
    if !detail.is_empty() {
        catat(tx, pelaku, aksi, id, klien_id, detail).await?;
    }
    Ok(id)
}

fn detail_penuh(jenis: &str, tgl: &str, ket: &str) -> Map<String, Value> {
    Map::from_iter([("jenis".into(), json!(jenis)), ("tgl_kerja".into(), json!(tgl)), ("keterangan".into(), json!(ket))])
}

async fn catat(tx: &mut SqliteConnection, pelaku: &Sesi, aksi: &str, id: i64, klien_id: i64, detail: Map<String, Value>) -> sqlx::Result<()> {
    let a = Audit {
        pengguna_id: Some(pelaku.pengguna_id),
        aksi,
        objek_tipe: Some("aktivitas"),
        objek_id: Some(id),
        klien_id: Some(klien_id),
        detail: Some(detail.into()),
        ip: pelaku.ip.as_deref(),
    };
    audit::catat(tx, a).await
}

pub async fn hapus_aktivitas(db: &SqlitePool, pelaku: &Sesi, id: i64) -> Result<(), Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let a: Option<(i64, String, String, String)> = sqlx::query_as(
        "SELECT c.klien_id, t.jenis, t.tgl_kerja, t.keterangan FROM aktivitas t JOIN cabang c ON c.id = t.cabang_id WHERE t.id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (klien_id, jenis, tgl, ket) = a.ok_or(Gagal::TidakAda)?;
    sqlx::query("DELETE FROM aktivitas WHERE id = ?").bind(id).execute(&mut *tx).await?;
    catat(&mut tx, pelaku, "aktivitas.hapus", id, klien_id, detail_penuh(&jenis, &tgl, &ket)).await?;
    tx.commit().await?;
    Ok(())
}

// ---------- Form ----------

/// Tempat kerja yang tampil di atas form; dipakai juga form tiket.
#[derive(sqlx::FromRow)]
pub struct Tempat {
    pub klien: String,
    pub cabang_id: i64,
    pub cabang: String,
    /// terisi = aset sudah pasti; None = dari cabang, asetnya masih bisa dipilih
    pub aset: Option<String>,
    pub hari_ini: String,
}

pub type PilihanAset = Vec<(i64, String, bool)>;

#[derive(Template)]
#[template(path = "aktivitas-form.html")]
struct HalamanForm {
    menu: &'static str,
    sesi: Sesi,
    id: Option<i64>,
    /// None = langkah pilih cabang
    tempat: Option<Tempat>,
    grup: Vec<Grup>,
    /// pilihan aset di cabang itu: (id, nama, terpilih)
    aset: PilihanAset,
    jenis: Vec<Opsi>,
    d: Data,
    /// Some((teknisi, waktu dicatat)) = tidak berhak mengubah, tampil untuk dibaca saja
    baca: Option<(String, String)>,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

impl HalamanForm {
    fn tanggal(&self) -> String {
        tanggal(&self.d.tgl_kerja)
    }
    fn label_jenis(&self) -> &'static str {
        label(&JENIS, &self.d.jenis)
    }
    fn kembali(&self) -> String {
        match (&self.tempat, self.id) {
            (Some(t), None) if t.aset.is_some() => format!("/aset/{}", self.d.aset_id),
            (Some(t), None) => format!("/cabang/{}", t.cabang_id),
            _ => "/aktivitas".into(),
        }
    }
}

/// Tempat kerja, pilihan cabang (hanya jika tempatnya belum dipilih), dan pilihan aset di cabang itu (`pilih_aset`).
pub async fn muat_tempat(
    db: &SqlitePool,
    sesi: &Sesi,
    aset_id: Option<i64>,
    cabang_id: Option<i64>,
    pilih_aset: bool,
) -> Result<(Option<Tempat>, Vec<Grup>, PilihanAset), Gagal> {
    if aset_id.is_none() && cabang_id.is_none() {
        return Ok((None, pilihan_cabang(db, sesi, true, None, 0).await?, Vec::new()));
    }
    let tempat: Option<Tempat> = sqlx::query_as(
        "SELECT k.nama AS klien, c.id AS cabang_id, c.nama AS cabang,
                CASE WHEN ?2 IS NULL THEN a.nama END AS aset, date('now', c.utc_offset_menit || ' minutes') AS hari_ini
         FROM cabang c JOIN klien k ON k.id = c.klien_id LEFT JOIN aset a ON a.id = ?1
         WHERE c.id = coalesce(?2, a.cabang_id)",
    )
    .bind(aset_id)
    .bind(cabang_id)
    .fetch_optional(db)
    .await?;
    let tempat = tempat.filter(|t| sesi.boleh_cabang(t.cabang_id)).ok_or(Gagal::TidakAda)?;
    let aset = if pilih_aset && tempat.aset.is_none() {
        // yang sudah dipilih tetap ada, walau sudah dipensiunkan atau pindah cabang
        sqlx::query_as(
            "SELECT id, nama, id IS ?2 FROM aset WHERE cabang_id = ?1 AND status <> 'dipensiunkan' OR id IS ?2 ORDER BY nama COLLATE NOCASE",
        )
        .bind(tempat.cabang_id)
        .bind(aset_id)
        .fetch_all(db)
        .await?
    } else {
        Vec::new()
    };
    Ok((Some(tempat), Vec::new(), aset))
}

async fn tampil_form(db: &SqlitePool, sesi: Sesi, id: Option<i64>, mut d: Data, baca: Option<(String, String)>, err: (&'static str, &'static str)) -> Response {
    let (tempat, grup, aset) = match muat_tempat(db, &sesi, d.aset(), d.cabang(), id.is_none()).await {
        Ok(x) => x,
        Err(Gagal::Db(e)) => return gagal_server(e),
        Err(_) => return tak_ada(),
    };
    let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    if let Some(t) = &tempat
        && d.tgl_kerja.is_empty()
    {
        d.tgl_kerja.clone_from(&t.hari_ini);
    }
    let jenis = opsi(&JENIS, &d.jenis);
    halaman(status, HalamanForm { menu: "aktivitas", sesi, id, tempat, grup, aset, jenis, d, baca, err_kolom: err.0, err_pesan: err.1 })
}

#[derive(Deserialize)]
pub struct QueryBaru {
    aset: Option<String>,
    cabang: Option<String>,
}

/// `?aset=` dari detail aset, `?cabang=` dari halaman cabang; tanpa keduanya, pilih cabang dulu.
pub async fn form_baru(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryBaru>) -> Response {
    let d = Data {
        aset_id: q.aset.unwrap_or_default(),
        cabang_id: q.cabang.unwrap_or_default(),
        jenis: "perbaikan".into(),
        ..Default::default()
    };
    tampil_form(&db, sesi, None, d, None, ("", "")).await
}

pub async fn tambah(State(db): State<SqlitePool>, sesi: Sesi, Form(d): Form<Data>) -> Response {
    if let Err(r) = sesi.cek_csrf(&d.csrf) {
        return r;
    }
    match simpan(&db, &sesi, None, &d).await {
        Ok(_) => ke_tempat(if d.cabang().is_none() { d.aset() } else { None }, d.cabang().unwrap_or(0)),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(&db, sesi, None, d, None, (kolom, pesan)).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// Setelah disimpan, kembali ke aset atau cabang tempat kerjanya.
fn ke_tempat(aset: Option<i64>, cabang: i64) -> Response {
    let tujuan = aset.map_or_else(|| format!("/cabang/{cabang}"), |a| format!("/aset/{a}"));
    Redirect::to(&format!("{tujuan}?tersimpan=aktivitas")).into_response()
}

#[derive(sqlx::FromRow)]
struct Aktivitas {
    cabang_id: i64,
    aset_id: Option<i64>,
    jenis: String,
    tgl_kerja: String,
    keterangan: String,
    versi: i64,
    dibuat_oleh: i64,
    teknisi: String,
    created_at: String,
}

impl Aktivitas {
    /// Aset dan cabangnya tetap seperti saat dicatat.
    fn data(&self) -> Data {
        Data {
            aset_id: self.aset_id.map(|i| i.to_string()).unwrap_or_default(),
            cabang_id: if self.aset_id.is_none() { self.cabang_id.to_string() } else { String::new() },
            jenis: self.jenis.clone(),
            tgl_kerja: self.tgl_kerja.clone(),
            keterangan: self.keterangan.clone(),
            versi: self.versi,
            csrf: String::new(),
        }
    }
}

/// BR-06: pembuatnya atau Superadmin. Viewer tidak, walau dulu ia IT yang mencatatnya.
fn boleh_ubah(sesi: &Sesi, dibuat_oleh: i64) -> bool {
    sesi.peran == "superadmin" || (!sesi.viewer() && sesi.pengguna_id == dibuat_oleh)
}

async fn muat(db: &SqlitePool, sesi: &Sesi, id: &str) -> Result<(i64, Aktivitas), Response> {
    let id = id_url(id)?;
    let a: Option<Aktivitas> = sqlx::query_as(
        "SELECT t.cabang_id, t.aset_id, t.jenis, t.tgl_kerja, t.keterangan, t.versi, t.dibuat_oleh,
                p.username AS teknisi, t.created_at
         FROM aktivitas t JOIN pengguna p ON p.id = t.dibuat_oleh
         WHERE t.id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(gagal_server)?;
    a.filter(|a| sesi.boleh_cabang(a.cabang_id)).map(|a| (id, a)).ok_or_else(tak_ada)
}

/// Form ubah untuk yang berhak; pengguna lain melihat isinya saja.
pub async fn form_ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    let (id, a) = match muat(&db, &sesi, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let d = a.data();
    let baca = (!boleh_ubah(&sesi, a.dibuat_oleh)).then_some((a.teknisi, a.created_at));
    tampil_form(&db, sesi, Some(id), d, baca, ("", "")).await
}

pub async fn ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<Data>) -> Response {
    if let Err(r) = sesi.cek_csrf(&f.csrf) {
        return r;
    }
    let (id, a) = match muat(&db, &sesi, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    if !boleh_ubah(&sesi, a.dibuat_oleh) {
        // AC-08.3
        return galat(StatusCode::FORBIDDEN, "Tidak punya akses", "Aktivitas hanya bisa diubah oleh pembuatnya atau Superadmin.");
    }
    let Data { aset_id, cabang_id, .. } = a.data();
    let d = Data { aset_id, cabang_id, ..f };
    match simpan(&db, &sesi, Some(id), &d).await {
        Ok(_) => ke_tempat(a.aset_id, a.cabang_id),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(&db, sesi, Some(id), d, None, (kolom, pesan)).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

pub async fn hapus(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(&f.csrf)) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match hapus_aktivitas(&db, &sesi, id).await {
        Ok(()) => Redirect::to("/aktivitas?tersimpan=hapus").into_response(),
        Err(Gagal::Db(e)) => gagal_server(e),
        Err(_) => tak_ada(),
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{Uji, data, pengguna_it, siapkan};

    fn kerja(aset: Option<i64>, cabang: i64, ket: &str, tgl: &str) -> Data {
        Data {
            aset_id: aset.map(|a| a.to_string()).unwrap_or_default(),
            cabang_id: if aset.is_none() { cabang.to_string() } else { String::new() },
            jenis: "perbaikan".into(),
            tgl_kerja: tgl.into(),
            keterangan: ket.into(),
            versi: 1,
            csrf: String::new(),
        }
    }

    async fn gagal(u: &Uji, pelaku: &Sesi, id: Option<i64>, d: Data) -> &'static str {
        match simpan(&u.db, pelaku, id, &d).await {
            Err(Gagal::Isian(_, p)) => p,
            Err(Gagal::TidakAda) => "404",
            x => panic!("{x:?}"),
        }
    }

    #[tokio::test]
    async fn ekspor_laporan() {
        let u = siapkan().await;
        let sari = pengguna_it(&u, 2, "sari", Some(1)).await;
        let printer = crate::aset::simpan(&u.db, &u.admin, None, &data("Printer Lt.2", u.medan)).await.unwrap();
        simpan(&u.db, &sari, None, &kerja(Some(printer), 0, "Ganti toner\nCek roller", "2026-12-01")).await.unwrap();
        simpan(&u.db, &sari, None, &kerja(None, u.binjai, "Tarik kabel LAN", "2026-11-15")).await.unwrap();
        simpan(&u.db, &u.admin, None, &kerja(None, u.denpasar, "Pasang AP baru", "2026-11-20")).await.unwrap();
        // AC-08.5: tanpa batas halaman, klien lain tidak ikut (BR-04)
        let b = cari(&u.db, &sari, &Filter::default(), -1, 0).await.unwrap();
        let file = buat_ekspor(&b).unwrap();
        let baris: Vec<_> = crate::impor::baca_file(&file).unwrap().into_iter().map(|(_, r)| r).collect();
        assert_eq!(baris.len(), 3);
        assert_eq!(baris[0], ["Tanggal kerja", "Jenis", "Klien", "Cabang", "Aset", "Kode aset", "Teknisi", "Keterangan"]);
        assert_eq!(baris[1], ["2026-12-01", "Perbaikan", "Klien A", "Medan", "Printer Lt.2", "AST-000001", "sari", "Ganti toner\nCek roller"]);
        assert_eq!(baris[2], ["2026-11-15", "Perbaikan", "Klien A", "Binjai", "Tanpa aset", "", "sari", "Tarik kabel LAN"]);
    }

    #[tokio::test]
    async fn ringkas_beranda() {
        let u = siapkan().await;
        for (cabang, jenis, tgl, n) in [
            (u.medan, "perbaikan", "2026-11-30", 3),
            (u.medan, "perbaikan", "2026-12-01", 1),
            (u.medan, "instalasi", "2026-12-13", 2),
            (u.denpasar, "perbaikan", "2026-12-13", 2),
            (u.medan, "perbaikan", "2026-12-14", 1),
            (u.medan, "lainnya", "2026-10-31", 9),
        ] {
            for _ in 0..n {
                sqlx::query("INSERT INTO aktivitas (cabang_id, jenis, tgl_kerja, keterangan, dibuat_oleh) VALUES (?, ?, ?, 'Ganti toner', 1)")
                    .bind(cabang)
                    .bind(jenis)
                    .bind(tgl)
                    .execute(&u.db)
                    .await
                    .unwrap();
            }
        }
        let r = ringkas(&u.db, &u.admin, None, "2026-12-14").await.unwrap();
        assert_eq!((r.bulan_ini.0, r.bulan_ini.1.as_str()), (6, "periode=bulan&tahun=2026&bulan=12&"));
        assert_eq!((r.bulan_lalu.0, r.bulan_lalu.1.as_str()), (3, "periode=bulan&tahun=2026&bulan=11&"));
        assert_eq!(r.jenis, "4 perbaikan, 2 instalasi");
        assert_eq!((r.hari.len(), r.hari[0].iso.as_str(), r.hari[0].label.as_str()), (14, "2026-12-01", "1 Des"));
        assert_eq!(r.hari.iter().map(|h| h.persen).collect::<Vec<_>>(), [25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 100, 25]);
        assert_eq!(r.maks, 4);
        // Januari dibandingkan dengan Desember tahun lalu; Viewer hanya menghitung cabangnya
        let bos = Sesi { peran: "viewer".into(), cabang_boleh: Some(vec![u.denpasar]), ..u.admin.clone() };
        let r = ringkas(&u.db, &bos, None, "2027-01-02").await.unwrap();
        assert_eq!((r.bulan_ini.0, r.bulan_lalu.0, r.jenis.as_str()), (0, 2, ""));
        assert_eq!(r.bulan_lalu.1, "periode=bulan&tahun=2026&bulan=12&");
    }

    #[tokio::test]
    async fn laporan_per_periode() {
        let u = siapkan().await;
        for (cabang, ket, tgl) in [
            (u.medan, "Ganti toner", "2025-12-31"),
            (u.medan, "Tarik kabel", "2026-01-01"),
            (u.binjai, "Servis PC", "2026-02-28"),
            (u.denpasar, "Pasang AP", "2026-02-10"),
            (u.medan, "Cek UPS", "2026-12-31"),
        ] {
            sqlx::query("INSERT INTO aktivitas (cabang_id, jenis, tgl_kerja, keterangan, dibuat_oleh) VALUES (?, 'perbaikan', ?, ?, 1)")
                .bind(cabang)
                .bind(tgl)
                .bind(ket)
                .execute(&u.db)
                .await
                .unwrap();
        }
        let f = |isian: &[(&str, &str)]| {
            let v = |k: &str| isian.iter().find(|x| x.0 == k).map(|x| x.1.to_owned());
            Filter { periode: v("periode"), tahun: v("tahun"), bulan: v("bulan"), dari: v("dari"), sampai: v("sampai"), ..Default::default() }.rapikan()
        };
        // isian tersembunyi ikut terkirim dari browser, tapi hanya periode yang dipilih yang dipakai
        let penuh = |p| f(&[("periode", p), ("tahun", "2026"), ("bulan", "2"), ("dari", "2025-12-31"), ("sampai", "2026-01-01")]);
        for (filter, jumlah, judul, query) in [
            (penuh("tahun"), 4, "Tahun 2026", "periode=tahun&tahun=2026&"),
            (penuh("bulan"), 2, "Februari 2026", "periode=bulan&tahun=2026&bulan=2&"),
            (penuh("tanggal"), 2, "31 Des 2025 – 1 Jan 2026", "periode=tanggal&dari=2025-12-31&sampai=2026-01-01&"),
            (penuh(""), 5, "Semua waktu", ""),
            (f(&[("sampai", "2026-01-01")]), 2, "Sampai 1 Jan 2026", "periode=tanggal&sampai=2026-01-01&"),
            (f(&[("periode", "bulan"), ("tahun", "2026"), ("bulan", "13")]), 4, "Tahun 2026", "periode=tahun&tahun=2026&"),
            (f(&[("periode", "tahun"), ("tahun", "x")]), 5, "Semua waktu", ""),
        ] {
            assert_eq!(cari(&u.db, &u.admin, &filter, -1, 0).await.unwrap().len(), jumlah, "{judul}");
            assert_eq!((filter.judul_periode().as_str(), filter.query().as_str()), (judul, query));
        }
        // rekap memakai saringan yang sama, termasuk batas cabang Viewer
        let bos = Sesi { peran: "viewer".into(), cabang_boleh: Some(vec![u.medan, u.denpasar]), ..u.admin.clone() };
        let r = rekap(&u.db, &bos, &penuh("tahun")).await.unwrap();
        let isi = |i: usize| r[i].baris.iter().map(|b| (b.0.as_str(), b.1)).collect::<Vec<_>>();
        assert_eq!(r.iter().map(|r| r.judul).collect::<Vec<_>>(), ["Bulan", "Jenis", "Cabang", "Teknisi"]);
        assert_eq!(isi(0), [("Januari", 1), ("Februari", 1), ("Desember", 1)]);
        assert_eq!(r[0].baris[1].2.as_deref(), Some("periode=bulan&tahun=2026&bulan=2"));
        assert_eq!((isi(1), isi(2)), (vec![("Perbaikan", 3)], vec![("Medan, Klien A", 2), ("Denpasar, Klien B", 1)]));
        assert_eq!(rekap(&u.db, &bos, &penuh("bulan")).await.unwrap().len(), 3);
        // cabang di luar akses tidak bisa diminta lewat filter
        let binjai = Filter { cabang: Some(u.binjai.to_string()), ..Default::default() };
        assert!(cari(&u.db, &bos, &binjai, -1, 0).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn catat_dan_tampil() {
        let u = siapkan().await;
        let sari = pengguna_it(&u, 2, "sari", Some(1)).await;
        let printer = crate::aset::simpan(&u.db, &u.admin, None, &data("Printer Lt.2", u.medan)).await.unwrap();
        // AC-08.1: tampil di riwayat aset dan cabang, teknisi = yang mencatat
        simpan(&u.db, &sari, None, &kerja(Some(printer), 0, "Ganti toner", "2026-12-01")).await.unwrap();
        // AC-08.4: tanpa aset
        simpan(&u.db, &sari, None, &kerja(None, u.medan, "Tarik kabel LAN lantai 2", "2026-12-02")).await.unwrap();
        let f = Filter { aset: Some(printer.to_string()), ..Default::default() };
        let b = cari(&u.db, &sari, &f, 10, 0).await.unwrap();
        assert_eq!((b.len(), b[0].judul(), b[0].teknisi.as_str(), b[0].aset.as_deref()), (1, "Ganti toner", "sari", Some("Printer Lt.2")));
        let f = Filter { cabang: Some(u.medan.to_string()), ..Default::default() };
        let b = cari(&u.db, &sari, &f, 10, 0).await.unwrap();
        assert_eq!(b.iter().map(|b| b.judul()).collect::<Vec<_>>(), ["Tarik kabel LAN lantai 2", "Ganti toner"]);

        // AC-08.2
        let di_printer = |ket: &str, tgl: &str| kerja(Some(printer), 0, ket, tgl);
        assert_eq!(gagal(&u, &sari, None, di_printer("  ", "2026-12-01")).await, "Keterangan wajib diisi");
        assert_eq!(gagal(&u, &sari, None, di_printer("Cek", "2026-12-01")).await, "Keterangan minimal 5 karakter");
        assert_eq!(gagal(&u, &sari, None, di_printer("Ganti toner", "2026-02-30")).await, "Isi tanggal kerja");
        let (hari_ini, besok): (String, String) =
            sqlx::query_as("SELECT date('now', '+420 minutes'), date('now', '+420 minutes', '+1 day')").fetch_one(&u.db).await.unwrap();
        simpan(&u.db, &sari, None, &di_printer("Ganti toner", &hari_ini)).await.unwrap();
        assert_eq!(gagal(&u, &sari, None, di_printer("Ganti toner", &besok)).await, "Tanggal kerja tidak boleh di masa depan");
        // baris baru CRLF dari browser dihitung 1 karakter
        simpan(&u.db, &sari, None, &di_printer(&"ab\r\n".repeat(666), "2026-12-01")).await.unwrap();
        assert_eq!(gagal(&u, &sari, None, di_printer(&"a".repeat(2001), "2026-12-01")).await, "Keterangan maksimal 2.000 karakter");

        // klien lain: tidak bisa dicatat dan tidak terlihat
        assert_eq!(gagal(&u, &sari, None, kerja(None, u.denpasar, "Ganti toner", "2026-12-01")).await, "404");
        simpan(&u.db, &u.admin, None, &kerja(None, u.denpasar, "Pasang AP baru", "2026-11-03")).await.unwrap();
        assert!(cari(&u.db, &sari, &Filter::default(), 50, 0).await.unwrap().iter().all(|b| b.cabang == "Medan"));
    }

    #[tokio::test]
    async fn ubah_dan_hapus() {
        let u = siapkan().await;
        let (sari, doni) = (pengguna_it(&u, 2, "sari", None).await, pengguna_it(&u, 3, "doni", None).await);
        let id = simpan(&u.db, &sari, None, &kerja(None, u.medan, "Ganti toner", "2026-12-01")).await.unwrap();
        // AC-08.3
        assert!(boleh_ubah(&sari, 2) && boleh_ubah(&u.admin, 2) && !boleh_ubah(&doni, 2));
        assert!(!boleh_ubah(&Sesi { peran: "viewer".into(), ..sari.clone() }, 2));
        simpan(&u.db, &u.admin, Some(id), &kerja(None, 0, "Ganti toner hitam", "2026-12-01")).await.unwrap();
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'aktivitas.ubah'").fetch_one(&u.db).await.unwrap();
        assert_eq!(detail, r#"{"keterangan":["Ganti toner","Ganti toner hitam"]}"#);
        // EC-12: versi lama
        assert_eq!(gagal(&u, &sari, Some(id), kerja(None, 0, "Versi lama", "2026-12-01")).await, DIUBAH_ORANG_LAIN);
        // teknisi tetap sari walau diubah admin
        let pembuat: i64 = sqlx::query_scalar("SELECT dibuat_oleh FROM aktivitas WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap();
        assert_eq!(pembuat, 2);
        hapus_aktivitas(&u.db, &u.admin, id).await.unwrap();
        assert!(matches!(hapus_aktivitas(&u.db, &u.admin, id).await, Err(Gagal::TidakAda)));
    }
}
