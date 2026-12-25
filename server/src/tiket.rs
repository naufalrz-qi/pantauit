//! FR-25: tiket, yaitu masalah yang belum beres. Dicatat IT, atau dikirim orang cabang lewat link laporan tanpa login (BR-29).
//! Begitu selesai, pekerjaannya tercatat sendiri sebagai aktivitas (BR-28). Viewer tidak melihat tiket.

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, XlsxError};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{SqliteConnection, SqlitePool};

use crate::agent::lama;
use crate::aktivitas::{self, PilihanAset, Tempat, muat_tempat};
use crate::aset::{DIUBAH_ORANG_LAIN, Grup, Opsi, PER_HALAMAN, label, opsi, panjang, pilihan_cabang, tanggal_jam};
use crate::audit::{self, Audit, beda};
use crate::auth::{self, FormCsrf, Sesi};
use crate::impor::kirim_xlsx;
use crate::klien::{kode_baru, url_publik, zona};
use crate::web::{Gagal, QueryTersimpan, angka, gagal_server, halaman, id_url, isi, query, tak_ada};

const STATUS: [(&str, &str); 4] = [("baru", "Baru"), ("dikerjakan", "Dikerjakan"), ("selesai", "Selesai"), ("batal", "Batal")];
const STATUS_FILTER: [(&str, &str); 5] = [STATUS[0], STATUS[1], STATUS[2], STATUS[3], ("semua", "Semua tiket")];
/// Laporan lewat link dalam satu jam, per cabang (BR-29).
const BATAS_LAPORAN: i64 = 10;
/// Form tanpa login: 2.000 karakter masalah, paling besar 12 byte per karakter setelah di-encode browser.
pub const BATAS_BODY: usize = 32 * 1024;

/// Teks dari form: CRLF dihitung satu karakter seperti maxlength, karakter kendali jadi spasi.
fn rapi(s: &str) -> String {
    s.replace("\r\n", "\n").replace(|c: char| c.is_control() && c != '\n', " ").trim().to_owned()
}

/// Jadi satu baris, supaya isian pelapor tidak bisa menyelipkan baris palsu di pesan Telegram.
fn satu_baris(s: &str) -> String {
    rapi(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------- Daftar (juga dipakai detail aset dan cabang) ----------

#[derive(sqlx::FromRow)]
pub struct Baris {
    pub id: i64,
    masalah: String,
    pub status: String,
    pub pelapor: String,
    /// nama asetnya, atau yang ditulis pelapor
    pub perangkat: Option<String>,
    kode_aset: Option<String>,
    klien: String,
    cabang: String,
    pub teknisi: Option<String>,
    keterangan: Option<String>,
    pub created_at: String,
    /// "2026-12-25T10:05:00" di zona cabang, untuk ekspor
    dilaporkan: String,
    ditutup: Option<String>,
    /// sejak dilaporkan sampai ditutup, atau sampai sekarang
    detik: i64,
    total: i64,
}

impl Baris {
    /// Baris pertama; isi lengkapnya di halaman tiket.
    pub fn judul(&self) -> &str {
        self.masalah.lines().next().unwrap_or_default()
    }
    pub fn label_status(&self) -> &'static str {
        label(&STATUS, &self.status)
    }
    /// "3 hari", cukup satuan terbesarnya; lengkapnya di halaman tiket.
    fn lama(&self) -> String {
        lama(self.detik).split(' ').take(2).collect::<Vec<_>>().join(" ")
    }
}

#[derive(Deserialize, Default)]
pub struct Filter {
    pub klien: Option<String>,
    pub cabang: Option<String>,
    pub aset: Option<String>,
    /// kosong = yang belum ditutup
    pub status: Option<String>,
    pub hal: Option<String>,
    pub tersimpan: Option<String>,
}

/// Yang baru dulu, lalu yang dikerjakan, masing-masing dari yang paling lama menunggu. Yang sudah ditutup: terbaru dulu.
pub async fn cari(db: &SqlitePool, sesi: &Sesi, f: &Filter, batas: i64, lewati: i64) -> sqlx::Result<Vec<Baris>> {
    sqlx::query_as(
        "SELECT t.id, t.masalah, t.status, t.pelapor, coalesce(a.nama, t.perangkat) AS perangkat, a.kode_aset, k.nama AS klien,
                c.nama AS cabang, p.username AS teknisi, t.keterangan, t.created_at,
                strftime('%Y-%m-%dT%H:%M:%S', t.created_at, c.utc_offset_menit || ' minutes') AS dilaporkan,
                strftime('%Y-%m-%dT%H:%M:%S', t.ditutup_at, c.utc_offset_menit || ' minutes') AS ditutup,
                unixepoch(coalesce(t.ditutup_at, 'now')) - unixepoch(t.created_at) AS detik, count(*) OVER () AS total
         FROM tiket t
         JOIN cabang c ON c.id = t.cabang_id
         JOIN klien k ON k.id = c.klien_id
         LEFT JOIN aset a ON a.id = t.aset_id
         LEFT JOIN pengguna p ON p.id = t.teknisi_id
         WHERE (?1 IS NULL OR t.cabang_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR c.klien_id = ?2)
           AND (?3 IS NULL OR t.cabang_id = ?3)
           AND (?4 IS NULL OR t.aset_id = ?4)
           AND CASE WHEN ?5 IS NULL THEN t.ditutup_at IS NULL WHEN ?5 = 'semua' THEN 1 ELSE t.status = ?5 END
         ORDER BY t.ditutup_at IS NOT NULL, t.status = 'dikerjakan', t.ditutup_at DESC, t.id LIMIT ?6 OFFSET ?7",
    )
    .bind(sesi.filter_cabang())
    .bind(angka(&f.klien))
    .bind(angka(&f.cabang))
    .bind(angka(&f.aset))
    .bind(isi(&f.status))
    .bind(batas)
    .bind(lewati)
    .fetch_all(db)
    .await
}

/// Untuk beranda: tiket yang belum ditutup.
pub async fn terbuka(db: &SqlitePool, klien: Option<i64>) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM tiket t JOIN cabang c ON c.id = t.cabang_id WHERE t.ditutup_at IS NULL AND (?1 IS NULL OR c.klien_id = ?1)",
    )
    .bind(klien)
    .fetch_one(db)
    .await
}

/// Laporan dari link yang belum ditutup, untuk Telegram.
#[derive(sqlx::FromRow)]
pub struct DariLink {
    pub id: i64,
    /// "Klien A, Medan"
    pub tempat: String,
    pub pelapor: String,
    perangkat: Option<String>,
    masalah: String,
    pub baru: bool,
}

impl DariLink {
    /// "printer kasir, kertasnya nyangkut terus", satu baris, maksimal 300 karakter.
    pub fn ringkas(&self) -> String {
        let teks = satu_baris(&[self.perangkat.as_deref(), Some(&self.masalah)].into_iter().flatten().collect::<Vec<_>>().join(", "));
        if panjang(&teks) > 300 { teks.chars().take(299).chain(['…']).collect() } else { teks }
    }
}

/// Yang dicatat IT sendiri tidak ikut, karena sudah diketahui.
pub async fn dari_link(db: &SqlitePool) -> sqlx::Result<Vec<DariLink>> {
    sqlx::query_as(
        "SELECT t.id, k.nama || ', ' || c.nama AS tempat, t.pelapor, t.perangkat, t.masalah, t.status = 'baru' AS baru
         FROM tiket t JOIN cabang c ON c.id = t.cabang_id JOIN klien k ON k.id = c.klien_id
         WHERE t.ditutup_at IS NULL AND t.dibuat_oleh IS NULL ORDER BY t.id",
    )
    .fetch_all(db)
    .await
}

/// Aset yang dilaporkan lebih dari sekali dalam 90 hari: (id, nama, "Medan, Klien A", jumlah), 5 teratas.
async fn sering(db: &SqlitePool, sesi: &Sesi, f: &Filter) -> sqlx::Result<Vec<(i64, String, String, i64)>> {
    sqlx::query_as(
        "SELECT a.id, a.nama, c.nama || ', ' || k.nama, count(*) AS n
         FROM tiket t JOIN aset a ON a.id = t.aset_id JOIN cabang c ON c.id = a.cabang_id JOIN klien k ON k.id = c.klien_id
         WHERE t.status <> 'batal' AND t.created_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-90 days')
           AND (?1 IS NULL OR c.id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR k.id = ?2)
           AND (?3 IS NULL OR c.id = ?3)
         GROUP BY a.id HAVING n > 1 ORDER BY n DESC, a.nama LIMIT 5",
    )
    .bind(sesi.filter_cabang())
    .bind(angka(&f.klien))
    .bind(angka(&f.cabang))
    .fetch_all(db)
    .await
}

#[derive(Template)]
#[template(path = "tiket.html")]
struct HalamanDaftar {
    menu: &'static str,
    sesi: Sesi,
    klien_dipilih: i64,
    cabang_dipilih: i64,
    /// filter dari halaman aset atau dari yang sering dilaporkan: (id, nama)
    aset: Option<(i64, String)>,
    status: Vec<Opsi>,
    jumlah_filter: usize,
    grup: Vec<Grup>,
    sering: Vec<(i64, String, String, i64)>,
    baris: Vec<Baris>,
    total: i64,
    dari: i64,
    sampai: i64,
    hal: i64,
    query: String,
    pesan: Option<&'static str>,
}

/// GET /tiket
pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let hal = angka(&f.hal).unwrap_or(1).clamp(1, 100_000);
    let dari = (hal - 1) * PER_HALAMAN as i64;
    let aset = sqlx::query_as("SELECT id, nama FROM aset WHERE id = ?").bind(angka(&f.aset)).fetch_optional(&db);
    let hasil = tokio::try_join!(pilihan_cabang(&db, &sesi, false, None, 0), cari(&db, &sesi, &f, PER_HALAMAN as i64, dari), sering(&db, &sesi, &f), aset);
    let (grup, baris, sering, aset) = match hasil {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let h = HalamanDaftar {
        menu: "tiket",
        sesi,
        klien_dipilih: angka(&f.klien).unwrap_or(0),
        cabang_dipilih: angka(&f.cabang).unwrap_or(0),
        aset,
        status: opsi(&STATUS_FILTER, isi(&f.status).unwrap_or_default()),
        jumlah_filter: [&f.klien, &f.cabang, &f.aset, &f.status].iter().filter(|v| isi(v).is_some()).count(),
        grup,
        sering,
        total: baris.first().map_or(0, |b| b.total),
        dari,
        sampai: dari + baris.len() as i64,
        baris,
        hal,
        query: query(&[("klien", &f.klien), ("cabang", &f.cabang), ("aset", &f.aset), ("status", &f.status)]),
        pesan: f.tersimpan.is_some().then_some("Tiket dihapus"),
    };
    halaman(StatusCode::OK, h)
}

// ---------- Ekspor ----------

/// Bukti untuk klien: kapan dilaporkan, kapan selesai, dan berapa lama. Waktunya di zona cabang.
fn buat_ekspor(baris: &[Baris]) -> Result<Vec<u8>, XlsxError> {
    const KOLOM: [(&str, f64); 13] = [
        ("Nomor", 8.0),
        ("Dilaporkan", 17.0),
        ("Pelapor", 18.0),
        ("Klien", 18.0),
        ("Cabang", 18.0),
        ("Perangkat", 22.0),
        ("Kode aset", 14.0),
        ("Masalah", 50.0),
        ("Status", 12.0),
        ("Teknisi", 12.0),
        ("Ditutup", 17.0),
        ("Lama (jam)", 11.0),
        ("Keterangan", 50.0),
    ];
    let mut buku = Workbook::new();
    let judul = Format::new().set_bold();
    let atas = || Format::new().set_align(FormatAlign::Top);
    let (teks, waktu, jam) = (atas().set_num_format("@").set_text_wrap(), atas().set_num_format("dd/mm/yyyy hh:mm"), atas().set_num_format("0.0"));
    let lembar = buku.add_worksheet().set_name("Tiket")?;
    for (c, (k, lebar)) in KOLOM.iter().enumerate() {
        lembar.set_column_width(c as u16, *lebar)?;
        lembar.write_string_with_format(0, c as u16, *k, &judul)?;
    }
    for (i, b) in baris.iter().enumerate() {
        let r = i as u32 + 1;
        let kosong = String::new();
        lembar.write_number_with_format(r, 0, b.id as f64, &atas())?;
        lembar.write_datetime_with_format(r, 1, ExcelDateTime::parse_from_str(&b.dilaporkan)?, &waktu)?;
        let sel = [
            (2, &b.pelapor),
            (3, &b.klien),
            (4, &b.cabang),
            (5, b.perangkat.as_ref().unwrap_or(&kosong)),
            (6, b.kode_aset.as_ref().unwrap_or(&kosong)),
            (7, &b.masalah),
            (9, b.teknisi.as_ref().unwrap_or(&kosong)),
            (12, b.keterangan.as_ref().unwrap_or(&kosong)),
        ];
        for (c, isi) in sel {
            lembar.write_string_with_format(r, c, isi, &teks)?;
        }
        lembar.write_string_with_format(r, 8, b.label_status(), &teks)?;
        if let Some(t) = &b.ditutup {
            lembar.write_datetime_with_format(r, 10, ExcelDateTime::parse_from_str(t)?, &waktu)?;
            lembar.write_number_with_format(r, 11, b.detik as f64 / 3600.0, &jam)?;
        }
    }
    lembar.autofilter(0, 0, baris.len() as u32, KOLOM.len() as u16 - 1)?;
    lembar.set_freeze_panes(1, 0)?;
    buku.save_to_buffer()
}

/// GET /tiket/ekspor.xlsx, sesuai filter halaman Tiket
pub async fn ekspor(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let (baris, waktu) = match tokio::try_join!(
        cari(&db, &sesi, &f, -1, 0),
        sqlx::query_scalar::<_, String>("SELECT strftime('%Y%m%d-%H%M', 'now', '+7 hours')").fetch_one(&db)
    ) {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    kirim_xlsx(&format!("tiket-{waktu}.xlsx"), buat_ekspor(&baris))
}

// ---------- Catat laporan ----------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct DataBaru {
    csrf: String,
    /// kosong = tanpa aset; hanya dari form IT
    aset_id: String,
    cabang_id: String,
    pelapor: String,
    /// hanya dari link laporan, karena daftar aset tidak ditampilkan di sana
    perangkat: String,
    masalah: String,
}

/// `pelaku` None = lewat link laporan. Tempatnya dari aset, atau dari cabang jika asetnya kosong.
/// Mengembalikan id tiket dan kode halaman statusnya.
async fn buat(db: &SqlitePool, pelaku: Option<&Sesi>, ip: Option<&str>, aset: Option<i64>, cabang: Option<i64>, d: &DataBaru) -> Result<(i64, String), Gagal> {
    let (pelapor, perangkat, masalah) = (satu_baris(&d.pelapor), satu_baris(&d.perangkat), rapi(&d.masalah));
    if !(1..=100).contains(&panjang(&pelapor)) {
        return Err(Gagal::Isian("pelapor", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if panjang(&perangkat) > 100 {
        return Err(Gagal::Isian("perangkat", "Maksimal 100 karakter"));
    }
    match panjang(&masalah) {
        0..5 => return Err(Gagal::Isian("masalah", "Tulis masalahnya, minimal 5 karakter")),
        5..=2000 => {}
        _ => return Err(Gagal::Isian("masalah", "Maksimal 2.000 karakter")),
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let tempat: Option<(i64, i64)> = sqlx::query_as(
        "SELECT id, klien_id FROM cabang WHERE id = CASE WHEN ?1 IS NOT NULL THEN (SELECT cabang_id FROM aset WHERE id = ?1) ELSE ?2 END",
    )
    .bind(aset)
    .bind(cabang)
    .fetch_optional(&mut *tx)
    .await?;
    let (cabang_id, klien_id) = tempat.filter(|t| pelaku.is_none_or(|p| p.boleh_cabang(t.0))).ok_or(Gagal::TidakAda)?;
    if pelaku.is_none() {
        let sejam: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tiket WHERE cabang_id = ? AND dibuat_oleh IS NULL AND created_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour')",
        )
        .bind(cabang_id)
        .fetch_one(&mut *tx)
        .await?;
        if sejam >= BATAS_LAPORAN {
            return Err(Gagal::Isian("umum", "Laporan dari link ini sudah terlalu banyak. Coba lagi satu jam lagi, atau hubungi IT langsung."));
        }
    }
    let kode = kode_baru();
    let id = sqlx::query("INSERT INTO tiket (cabang_id, aset_id, kode, pelapor, perangkat, masalah, dibuat_oleh) VALUES (?, ?, ?, ?, nullif(?, ''), ?, ?)")
        .bind(cabang_id)
        .bind(aset)
        .bind(&kode)
        .bind(&pelapor)
        .bind(&perangkat)
        .bind(&masalah)
        .bind(pelaku.map(|p| p.pengguna_id))
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    catat(&mut tx, pelaku, ip, "tiket.buat", id, klien_id, isi_laporan(&pelapor, &masalah)).await?;
    tx.commit().await?;
    Ok((id, kode))
}

fn isi_laporan(pelapor: &str, masalah: &str) -> Map<String, Value> {
    Map::from_iter([("pelapor".into(), json!(pelapor)), ("masalah".into(), json!(masalah))])
}

async fn catat(tx: &mut SqliteConnection, pelaku: Option<&Sesi>, ip: Option<&str>, aksi: &str, id: i64, klien_id: i64, detail: Map<String, Value>) -> sqlx::Result<()> {
    let a = Audit {
        pengguna_id: pelaku.map(|p| p.pengguna_id),
        aksi,
        objek_tipe: Some("tiket"),
        objek_id: Some(id),
        klien_id: Some(klien_id),
        detail: Some(detail.into()),
        ip,
    };
    audit::catat(tx, a).await
}

#[derive(Template)]
#[template(path = "tiket-form.html")]
struct HalamanForm {
    menu: &'static str,
    sesi: Sesi,
    /// None = langkah pilih cabang
    tempat: Option<Tempat>,
    grup: Vec<Grup>,
    aset: PilihanAset,
    d: DataBaru,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

impl HalamanForm {
    fn kembali(&self) -> String {
        match &self.tempat {
            Some(t) if t.aset.is_some() => format!("/aset/{}", self.d.aset_id),
            Some(t) => format!("/cabang/{}", t.cabang_id),
            None => "/tiket".into(),
        }
    }
}

async fn tampil_form(db: &SqlitePool, sesi: Sesi, d: DataBaru, err: (&'static str, &'static str)) -> Response {
    let (tempat, grup, aset) = match muat_tempat(db, &sesi, d.aset_id.parse().ok(), d.cabang_id.parse().ok(), true).await {
        Ok(x) => x,
        Err(Gagal::Db(e)) => return gagal_server(e),
        Err(_) => return tak_ada(),
    };
    let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    halaman(status, HalamanForm { menu: "tiket", sesi, tempat, grup, aset, d, err_kolom: err.0, err_pesan: err.1 })
}

#[derive(Deserialize)]
pub struct QueryBaru {
    aset: Option<String>,
    cabang: Option<String>,
}

/// GET /tiket/baru. `?aset=` dari detail aset, `?cabang=` dari halaman cabang; tanpa keduanya, pilih cabang dulu.
pub async fn form_baru(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryBaru>) -> Response {
    let d = DataBaru { aset_id: q.aset.unwrap_or_default(), cabang_id: q.cabang.unwrap_or_default(), ..Default::default() };
    tampil_form(&db, sesi, d, ("", "")).await
}

pub async fn tambah(State(db): State<SqlitePool>, sesi: Sesi, Form(d): Form<DataBaru>) -> Response {
    if let Err(r) = sesi.cek_csrf(&d.csrf) {
        return r;
    }
    let d = DataBaru { perangkat: String::new(), ..d };
    match buat(&db, Some(&sesi), sesi.ip.as_deref(), d.aset_id.parse().ok(), d.cabang_id.parse().ok(), &d).await {
        Ok((id, _)) => Redirect::to(&format!("/tiket/{id}?tersimpan=1")).into_response(),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(&db, sesi, d, (kolom, pesan)).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

// ---------- Tangani ----------

#[derive(sqlx::FromRow)]
struct Tiket {
    id: i64,
    cabang_id: i64,
    cabang: String,
    klien_id: i64,
    klien: String,
    offset: i64,
    aset_id: Option<i64>,
    aset: Option<String>,
    kode: String,
    pelapor: String,
    perangkat: Option<String>,
    masalah: String,
    status: String,
    teknisi_id: Option<i64>,
    teknisi: Option<String>,
    keterangan: Option<String>,
    /// None = lewat link laporan
    pencatat: Option<String>,
    aktivitas_id: Option<i64>,
    versi: i64,
    /// di zona cabang
    dilaporkan: String,
    ditutup: Option<String>,
    detik: i64,
}

impl Tiket {
    fn label_status(&self) -> &'static str {
        label(&STATUS, &self.status)
    }
    /// "25 Des 2026, 10:05 WIB"
    fn waktu(&self, iso: &str) -> String {
        format!("{} {}", tanggal_jam(iso), zona(self.offset))
    }
    fn lama(&self) -> String {
        lama(self.detik)
    }
}

async fn muat(c: &mut SqliteConnection, sesi: &Sesi, id: i64) -> Result<Tiket, Gagal> {
    let t: Option<Tiket> = sqlx::query_as(
        "SELECT t.id, t.cabang_id, c.nama AS cabang, c.klien_id, k.nama AS klien, c.utc_offset_menit AS offset, t.aset_id, a.nama AS aset,
                t.kode, t.pelapor, t.perangkat, t.masalah, t.status, t.teknisi_id, p.username AS teknisi, t.keterangan, o.username AS pencatat,
                t.aktivitas_id, t.versi, strftime('%Y-%m-%dT%H:%M', t.created_at, c.utc_offset_menit || ' minutes') AS dilaporkan,
                strftime('%Y-%m-%dT%H:%M', t.ditutup_at, c.utc_offset_menit || ' minutes') AS ditutup,
                unixepoch(coalesce(t.ditutup_at, 'now')) - unixepoch(t.created_at) AS detik
         FROM tiket t
         JOIN cabang c ON c.id = t.cabang_id
         JOIN klien k ON k.id = c.klien_id
         LEFT JOIN aset a ON a.id = t.aset_id
         LEFT JOIN pengguna p ON p.id = t.teknisi_id
         LEFT JOIN pengguna o ON o.id = t.dibuat_oleh
         WHERE t.id = ?",
    )
    .bind(id)
    .fetch_optional(c)
    .await?;
    t.filter(|t| sesi.boleh_cabang(t.cabang_id)).ok_or(Gagal::TidakAda) // EC-13
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Data {
    csrf: String,
    status: String,
    /// kosong = tanpa aset
    aset_id: String,
    /// untuk "dikerjakan"; kosong = yang menyimpan
    teknisi_id: String,
    /// jenis dan tanggal untuk "selesai", jadi isi aktivitasnya
    jenis: String,
    tgl_kerja: String,
    keterangan: String,
    versi: i64,
}

/// BR-28. Selesai = pekerjaannya dicatat sebagai aktivitas di transaction yang sama. Laporannya sendiri tidak bisa diubah.
async fn tangani(db: &SqlitePool, pelaku: &Sesi, id: i64, d: &Data) -> Result<(), Gagal> {
    let tulis = rapi(&d.keterangan);
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let t = muat(&mut tx, pelaku, id).await?;
    if t.versi != d.versi {
        return Err(Gagal::Isian("umum", DIUBAH_ORANG_LAIN)); // EC-12
    }
    let (selesai, batal) = (d.status == "selesai", d.status == "batal");
    // yang sudah ditutup hanya bisa dibuka lagi
    if label(&STATUS, &d.status).is_empty() || t.ditutup.is_some() && (selesai || batal) {
        return Err(Gagal::Isian("status", "Pilih status tiket ini"));
    }
    if batal && tulis.is_empty() {
        return Err(Gagal::Isian("keterangan", "Tulis alasannya, supaya pelapor tahu"));
    }
    if panjang(&tulis) > 2000 {
        return Err(Gagal::Isian("keterangan", "Keterangan maksimal 2.000 karakter"));
    }
    let aset: Option<(i64, String)> = match d.aset_id.parse::<i64>() {
        Err(_) => None,
        // yang sudah tertaut boleh tetap, walau asetnya pindah cabang
        Ok(a) => {
            let ada = sqlx::query_as("SELECT id, nama FROM aset WHERE id = ?1 AND (cabang_id = ?2 OR id IS ?3)");
            Some(ada.bind(a).bind(t.cabang_id).bind(t.aset_id).fetch_optional(&mut *tx).await?.ok_or(Gagal::Isian("aset_id", "Pilih aset di cabang ini"))?)
        }
    };
    let sekarang = t.teknisi_id.zip(t.teknisi.clone());
    let saya = (pelaku.pengguna_id, pelaku.username.clone());
    let teknisi = match d.teknisi_id.parse::<i64>() {
        _ if d.status == "baru" => None,
        _ if batal => sekarang,
        _ if selesai => sekarang.or(Some(saya)),
        Ok(p) if p != saya.0 => {
            let ada = sqlx::query_as("SELECT id, username FROM pengguna WHERE id = ?1 AND (aktif = 1 AND viewer IS NULL OR id IS ?2)");
            Some(ada.bind(p).bind(t.teknisi_id).fetch_optional(&mut *tx).await?.ok_or(Gagal::Isian("teknisi_id", "Pilih teknisinya"))?)
        }
        _ => Some(saya),
    };
    let aktivitas_id = if selesai {
        let kerja = aktivitas::Data {
            aset_id: aset.as_ref().map(|a| a.0.to_string()).unwrap_or_default(),
            cabang_id: t.cabang_id.to_string(),
            jenis: d.jenis.clone(),
            tgl_kerja: d.tgl_kerja.clone(),
            keterangan: tulis.clone(),
            ..Default::default()
        };
        Some(aktivitas::simpan_di(&mut tx, pelaku, None, &kerja).await?)
    } else {
        t.aktivitas_id
    };
    // kosong = kabar lama tetap berlaku, kecuali tiketnya dibuka lagi
    let keterangan = if tulis.is_empty() { t.keterangan.clone().filter(|_| t.ditutup.is_none()) } else { Some(tulis) };
    sqlx::query(
        "UPDATE tiket SET aset_id = ?2, status = ?3, teknisi_id = ?4, keterangan = ?5, aktivitas_id = ?6, versi = versi + 1,
                ditutup_at = iif(?3 IN ('selesai', 'batal'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), NULL) WHERE id = ?1",
    )
    .bind(id)
    .bind(aset.as_ref().map(|a| a.0))
    .bind(&d.status)
    .bind(teknisi.as_ref().map(|p| p.0))
    .bind(&keterangan)
    .bind(aktivitas_id)
    .execute(&mut *tx)
    .await?;
    let mut detail = Map::new();
    beda(&mut detail, "status", &t.status, &d.status);
    beda(&mut detail, "aset", &t.aset, &aset.map(|a| a.1));
    beda(&mut detail, "teknisi", &t.teknisi, &teknisi.map(|p| p.1));
    beda(&mut detail, "keterangan", &t.keterangan, &keterangan);
    if !detail.is_empty() {
        catat(&mut tx, Some(pelaku), pelaku.ip.as_deref(), "tiket.ubah", id, t.klien_id, detail).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Untuk laporan iseng atau salah catat. Pengecekan Superadmin di handler.
async fn hapus_tiket(db: &SqlitePool, pelaku: &Sesi, id: i64) -> Result<(), Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let t = muat(&mut tx, pelaku, id).await?;
    sqlx::query("DELETE FROM tiket WHERE id = ?").bind(id).execute(&mut *tx).await?;
    catat(&mut tx, Some(pelaku), pelaku.ip.as_deref(), "tiket.hapus", id, t.klien_id, isi_laporan(&t.pelapor, &t.masalah)).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Template)]
#[template(path = "tiket-detail.html")]
struct HalamanDetail {
    menu: &'static str,
    sesi: Sesi,
    t: Tiket,
    status: Vec<Opsi>,
    aset: PilihanAset,
    /// (id, username, terpilih)
    teknisi: Vec<(i64, String, bool)>,
    jenis: Vec<Opsi>,
    hari_ini: String,
    d: Data,
    /// halaman status untuk pelapor
    link: String,
    pesan: Option<&'static str>,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

type IsiDetail = (Tiket, Data, String, PilihanAset, Vec<(i64, String, bool)>);

/// `d` None = isi form dari database.
async fn muat_detail(db: &SqlitePool, sesi: &Sesi, id: i64, d: Option<Data>) -> Result<IsiDetail, Gagal> {
    let t = muat(&mut *db.acquire().await?, sesi, id).await?;
    let ada = d.is_some();
    let mut d = d.unwrap_or_else(|| Data {
        // tiket baru dibuka untuk dikerjakan
        status: if t.status == "baru" { "dikerjakan".into() } else { t.status.clone() },
        aset_id: t.aset_id.map(|a| a.to_string()).unwrap_or_default(),
        teknisi_id: t.teknisi_id.unwrap_or(sesi.pengguna_id).to_string(),
        jenis: "perbaikan".into(),
        versi: t.versi,
        ..Default::default()
    });
    let (tempat, _, aset) = muat_tempat(db, sesi, d.aset_id.parse().ok(), Some(t.cabang_id), true).await?;
    let hari_ini = tempat.ok_or(Gagal::TidakAda)?.hari_ini;
    if !ada {
        d.tgl_kerja.clone_from(&hari_ini);
    }
    let teknisi = sqlx::query_as("SELECT id, username, id = ?1 FROM pengguna WHERE aktif = 1 AND viewer IS NULL OR id IS ?2 ORDER BY username")
        .bind(d.teknisi_id.parse::<i64>().unwrap_or(sesi.pengguna_id))
        .bind(t.teknisi_id)
        .fetch_all(db)
        .await?;
    Ok((t, d, hari_ini, aset, teknisi))
}

async fn tampil(db: &SqlitePool, sesi: Sesi, id: i64, d: Option<Data>, err: (&'static str, &'static str), pesan: Option<&'static str>) -> Response {
    let (t, d, hari_ini, aset, teknisi) = match muat_detail(db, &sesi, id, d).await {
        Ok(x) => x,
        Err(Gagal::Db(e)) => return gagal_server(e),
        Err(_) => return tak_ada(),
    };
    let h = HalamanDetail {
        menu: "tiket",
        sesi,
        status: opsi(&STATUS, &d.status),
        jenis: opsi(&aktivitas::JENIS, &d.jenis),
        link: format!("{}/lapor/tiket/{}", url_publik(), t.kode),
        t,
        aset,
        teknisi,
        hari_ini,
        d,
        pesan,
        err_kolom: err.0,
        err_pesan: err.1,
    };
    halaman(if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY }, h)
}

/// GET /tiket/{id}
pub async fn detail(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let pesan = q.tersimpan.map(|t| if t == "selesai" { "Tiket selesai dan tercatat di Aktivitas" } else { "Tiket disimpan" });
    tampil(&db, sesi, id, None, ("", ""), pesan).await
}

pub async fn ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(d): Form<Data>) -> Response {
    if let Err(r) = sesi.cek_csrf(&d.csrf) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match tangani(&db, &sesi, id, &d).await {
        Ok(()) => Redirect::to(&format!("/tiket/{id}?tersimpan={}", if d.status == "selesai" { "selesai" } else { "1" })).into_response(),
        Err(Gagal::Isian(kolom, pesan)) => tampil(&db, sesi, id, Some(d), (kolom, pesan), None).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// POST /tiket/{id}/hapus
pub async fn hapus(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(&f.csrf)) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match hapus_tiket(&db, &sesi, id).await {
        Ok(()) => Redirect::to("/tiket?tersimpan=hapus").into_response(),
        Err(Gagal::Db(e)) => gagal_server(e),
        Err(_) => tak_ada(),
    }
}

// ---------- Halaman tanpa login (BR-29) ----------

/// Laporan yang sudah dikirim, sebatas yang boleh dilihat siapa pun yang memegang link-nya.
#[derive(sqlx::FromRow)]
struct Terkirim {
    id: i64,
    tempat: String,
    perangkat: Option<String>,
    masalah: String,
    status: String,
    keterangan: Option<String>,
    created_at: String,
    ditutup_at: Option<String>,
}

impl Terkirim {
    fn judul(&self) -> &'static str {
        match self.status.as_str() {
            "baru" => "Laporan sudah masuk",
            "dikerjakan" => "Sedang dikerjakan",
            "selesai" => "Sudah selesai",
            _ => "Ditutup tanpa dikerjakan",
        }
    }
}

#[derive(Template)]
#[template(path = "lapor.html")]
struct HalamanLapor {
    /// None = form
    terkirim: Option<Terkirim>,
    /// "Medan, Klien A" untuk form; None = link-nya tidak berlaku
    tempat: Option<String>,
    link: String,
    d: DataBaru,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

fn tampil_lapor(tempat: Option<String>, d: DataBaru, err: (&'static str, &'static str)) -> Response {
    let status = match (&tempat, err.0) {
        (None, _) => StatusCode::NOT_FOUND,
        (_, "") => StatusCode::OK,
        (_, "umum") => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    halaman(status, HalamanLapor { terkirim: None, tempat, link: String::new(), d, err_kolom: err.0, err_pesan: err.1 })
}

/// Cabang pemilik link: (id, "Medan, Klien A"). Tidak berlaku selama cabang atau kliennya nonaktif.
async fn cabang_link(db: &SqlitePool, kode: &str) -> sqlx::Result<Option<(i64, String)>> {
    sqlx::query_as(
        "SELECT c.id, c.nama || ', ' || k.nama FROM cabang c JOIN klien k ON k.id = c.klien_id
         WHERE c.kode_laporan = ? AND c.aktif = 1 AND k.aktif = 1",
    )
    .bind(kode.to_ascii_uppercase()) // boleh diketik huruf kecil
    .fetch_optional(db)
    .await
}

/// GET /lapor/{kode}
pub async fn lapor_form(State(db): State<SqlitePool>, Path(kode): Path<String>) -> Response {
    match cabang_link(&db, &kode).await {
        Ok(c) => tampil_lapor(c.map(|c| c.1), DataBaru::default(), ("", "")),
        Err(e) => gagal_server(e),
    }
}

pub async fn lapor(State(db): State<SqlitePool>, Path(kode): Path<String>, headers: HeaderMap, Form(d): Form<DataBaru>) -> Response {
    let (cabang, tempat) = match cabang_link(&db, &kode).await {
        Ok(Some(c)) => c,
        Ok(None) => return tampil_lapor(None, d, ("", "")),
        Err(e) => return gagal_server(e),
    };
    match buat(&db, None, auth::ip(&headers).as_deref(), None, Some(cabang), &d).await {
        Ok((_, kode)) => Redirect::to(&format!("/lapor/tiket/{kode}")).into_response(),
        Err(Gagal::Isian(kolom, pesan)) => tampil_lapor(Some(tempat), d, (kolom, pesan)),
        Err(Gagal::TidakAda) => tampil_lapor(None, d, ("", "")),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// GET /lapor/tiket/{kode}
pub async fn lapor_status(State(db): State<SqlitePool>, Path(kode): Path<String>) -> Response {
    let kode = kode.to_ascii_uppercase();
    let t = sqlx::query_as(
        "SELECT t.id, c.nama || ', ' || k.nama AS tempat, t.perangkat, t.masalah, t.status, t.keterangan, t.created_at, t.ditutup_at
         FROM tiket t JOIN cabang c ON c.id = t.cabang_id JOIN klien k ON k.id = c.klien_id WHERE t.kode = ?",
    )
    .bind(&kode)
    .fetch_optional(&db)
    .await;
    match t {
        Ok(None) => tampil_lapor(None, DataBaru::default(), ("", "")),
        Ok(terkirim) => {
            let link = format!("{}/lapor/tiket/{kode}", url_publik());
            halaman(StatusCode::OK, HalamanLapor { terkirim, tempat: None, link, d: DataBaru::default(), err_kolom: "", err_pesan: "" })
        }
        Err(e) => gagal_server(e),
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{Uji, data, pengguna_it, siapkan};

    fn laporan(pelapor: &str, masalah: &str) -> DataBaru {
        DataBaru { pelapor: pelapor.into(), masalah: masalah.into(), ..Default::default() }
    }

    fn kerja(status: &str, keterangan: &str, versi: i64) -> Data {
        Data { status: status.into(), jenis: "perbaikan".into(), tgl_kerja: "2026-12-01".into(), keterangan: keterangan.into(), versi, ..Default::default() }
    }

    fn salah<T>(r: Result<T, Gagal>) -> &'static str {
        match r {
            Err(Gagal::Isian(kolom, _)) => kolom,
            Err(Gagal::TidakAda) => "404",
            Err(e) => panic!("{e:?}"),
            Ok(_) => panic!("harusnya ditolak"),
        }
    }

    async fn ambil(u: &Uji, id: i64) -> Tiket {
        muat(&mut *u.db.acquire().await.unwrap(), &u.admin, id).await.unwrap()
    }

    async fn hitung(u: &Uji, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&u.db).await.unwrap()
    }

    #[tokio::test]
    async fn dari_laporan_sampai_selesai() {
        const AKTIVITAS: &str = "SELECT count(*) FROM aktivitas";
        let u = siapkan().await;
        let sari = pengguna_it(&u, 2, "sari", None).await;
        let printer = crate::aset::simpan(&u.db, &u.admin, None, &data("PRN-KASIR", u.medan)).await.unwrap();
        let jauh = crate::aset::simpan(&u.db, &u.admin, None, &data("PC-DPS", u.denpasar)).await.unwrap();
        let catat = async |aset, cabang, d: DataBaru| buat(&u.db, Some(&u.admin), None, aset, cabang, &d).await;

        // AC-25.1: dicatat IT; cabangnya ikut aset
        assert_eq!(salah(catat(Some(printer), None, laporan(" \n ", "Kertas nyangkut")).await), "pelapor");
        assert_eq!(salah(catat(Some(printer), None, laporan("Rina", " rusk ")).await), "masalah");
        assert_eq!(salah(catat(Some(printer), None, laporan("Rina", &"x".repeat(2001))).await), "masalah");
        assert_eq!(salah(catat(None, Some(999), laporan("Rina", "Kertas nyangkut")).await), "404");
        let (id, _) = catat(Some(printer), None, laporan(" Rina,\r\n kasir", "Kertas nyangkut\r\nsejak pagi ")).await.unwrap();
        let t = ambil(&u, id).await;
        assert_eq!((t.cabang_id, t.pelapor.as_str(), t.masalah.as_str(), t.status.as_str()), (u.medan, "Rina, kasir", "Kertas nyangkut\nsejak pagi", "baru"));

        // AC-25.4: dikerjakan → atas nama yang menyimpan atau yang dipilih; keterangan kosong tidak menghapus yang lama
        tangani(&u.db, &u.admin, id, &Data { aset_id: printer.to_string(), ..kerja("dikerjakan", "Menunggu roller", 1) }).await.unwrap();
        assert_eq!(ambil(&u, id).await.teknisi.as_deref(), Some("admin"));
        assert_eq!(salah(tangani(&u.db, &u.admin, id, &kerja("dikerjakan", "", 1)).await), "umum"); // EC-12
        assert_eq!(salah(tangani(&u.db, &u.admin, id, &Data { aset_id: jauh.to_string(), ..kerja("dikerjakan", "", 2) }).await), "aset_id");
        sqlx::query("INSERT INTO pengguna (id, username, nama, password_hash, peran, viewer) VALUES (9, 'bos', 'Bos', 'x', 'it', 'semua')").execute(&u.db).await.unwrap();
        assert_eq!(salah(tangani(&u.db, &u.admin, id, &Data { teknisi_id: "9".into(), ..kerja("dikerjakan", "", 2) }).await), "teknisi_id");
        let ke_sari = Data { aset_id: printer.to_string(), teknisi_id: "2".into(), ..kerja("dikerjakan", " ", 2) };
        tangani(&u.db, &u.admin, id, &ke_sari).await.unwrap();
        let t = ambil(&u, id).await;
        assert_eq!((t.teknisi.as_deref(), t.keterangan.as_deref()), (Some("sari"), Some("Menunggu roller")));

        // AC-25.5: selesai = tepat satu aktivitas di aset itu; yang gagal tidak mengubah apa pun
        let beres = |ket: &str, tgl: &str, versi| Data { aset_id: printer.to_string(), tgl_kerja: tgl.into(), ..kerja("selesai", ket, versi) };
        assert_eq!(salah(tangani(&u.db, &sari, id, &beres("", "2026-12-01", 3)).await), "keterangan");
        assert_eq!(salah(tangani(&u.db, &sari, id, &beres("Ganti roller", "2999-01-01", 3)).await), "tgl_kerja");
        assert_eq!((ambil(&u, id).await.versi, hitung(&u, AKTIVITAS).await), (3, 0));
        tangani(&u.db, &sari, id, &beres("Ganti roller", "2026-12-01", 3)).await.unwrap();
        let t = ambil(&u, id).await;
        assert!(t.ditutup.is_some() && t.status == "selesai" && t.keterangan.as_deref() == Some("Ganti roller"));
        let a: (Option<i64>, i64, String, String, i64) =
            sqlx::query_as("SELECT aset_id, cabang_id, jenis, keterangan, dibuat_oleh FROM aktivitas WHERE id = ?").bind(t.aktivitas_id).fetch_one(&u.db).await.unwrap();
        assert_eq!(a, (Some(printer), u.medan, "perbaikan".into(), "Ganti roller".into(), 2));
        assert_eq!(terbuka(&u.db, None).await.unwrap(), 0);

        // AC-25.6: yang sudah ditutup hanya bisa dibuka lagi; aktivitasnya tetap
        assert_eq!(salah(tangani(&u.db, &sari, id, &beres("Ganti roller", "2026-12-01", 4)).await), "status");
        tangani(&u.db, &u.admin, id, &Data { aset_id: printer.to_string(), ..kerja("dikerjakan", "", 4) }).await.unwrap();
        let t = ambil(&u, id).await;
        assert_eq!((t.ditutup, t.keterangan, t.teknisi.as_deref(), t.aktivitas_id.is_some()), (None, None, Some("admin"), true));
        assert_eq!((terbuka(&u.db, Some(1)).await.unwrap(), terbuka(&u.db, Some(2)).await.unwrap()), (1, 0));
        // batal: wajib beralasan, tanpa aktivitas
        assert_eq!(salah(tangani(&u.db, &u.admin, id, &kerja("batal", " ", 5)).await), "keterangan");
        tangani(&u.db, &u.admin, id, &Data { aset_id: printer.to_string(), ..kerja("batal", "Salah lapor", 5) }).await.unwrap();
        assert_eq!(hitung(&u, AKTIVITAS).await, 1);

        // aset yang pernah dilaporkan tidak bisa dihapus, sama seperti yang punya aktivitas
        catat(Some(jauh), None, laporan("Made", "Tidak bisa nyala")).await.unwrap();
        assert_eq!(salah(crate::aset::hapus_aset(&u.db, &u.admin, jauh).await), "umum");
        // EC-13: yang dibatasi ke Klien A tidak bisa menyentuh tiket Denpasar
        let terbatas = pengguna_it(&u, 3, "budi", Some(1)).await;
        assert_eq!(salah(tangani(&u.db, &terbatas, 2, &kerja("dikerjakan", "", 1)).await), "404");
        assert_eq!(salah(buat(&u.db, Some(&terbatas), None, Some(jauh), None, &laporan("Made", "Tidak bisa nyala")).await), "404");
        hapus_tiket(&u.db, &u.admin, 2).await.unwrap();
        assert_eq!(salah(hapus_tiket(&u.db, &u.admin, 2).await), "404");
        // AC-25.9: tiap langkah tercatat, yang gagal tidak
        let aksi: Vec<(String, i64)> =
            sqlx::query_as("SELECT aksi, count(*) FROM audit_log WHERE objek_tipe = 'tiket' GROUP BY aksi ORDER BY aksi").fetch_all(&u.db).await.unwrap();
        assert_eq!(aksi, [("tiket.buat".into(), 2), ("tiket.hapus".into(), 1), ("tiket.ubah".into(), 5)]);
    }

    #[tokio::test]
    async fn daftar_dan_ekspor() {
        let u = siapkan().await;
        let printer = crate::aset::simpan(&u.db, &u.admin, None, &data("PRN-KASIR", u.medan)).await.unwrap();
        // id, aset, cabang, status, dibuat, ditutup (UTC)
        for (id, aset, cabang, status, dibuat, tutup) in [
            (1, Some(printer), u.medan, "selesai", "2026-12-01T02:00:00Z", Some("2026-12-01T05:30:00Z")),
            (2, None, u.medan, "dikerjakan", "2026-12-02T02:00:00Z", None),
            (3, None, u.denpasar, "baru", "2026-12-03T02:00:00Z", None),
            (4, Some(printer), u.medan, "baru", "2026-12-04T02:00:00Z", None),
            (5, Some(printer), u.medan, "batal", "2026-12-05T02:00:00Z", Some("2026-12-06T02:00:00Z")),
        ] {
            sqlx::query("INSERT INTO tiket (id, aset_id, cabang_id, kode, pelapor, perangkat, masalah, status, created_at, ditutup_at, dibuat_oleh) VALUES (?1, ?2, ?3, printf('%012d', ?1), 'Rina', 'printer', '=1+1' || char(10) || 'nyangkut', ?4, ?5, ?6, 1)")
                .bind(id)
                .bind(aset)
                .bind(cabang)
                .bind(status)
                .bind(dibuat)
                .bind(tutup)
                .execute(&u.db)
                .await
                .unwrap();
        }
        // AC-25.7: bawaan = belum selesai, yang baru dan paling lama menunggu di atas
        let urut = async |f: Filter| cari(&u.db, &u.admin, &f, -1, 0).await.unwrap().iter().map(|b| b.id).collect::<Vec<_>>();
        let s = |v: &str| Some(v.to_owned());
        assert_eq!(urut(Filter::default()).await, [3, 4, 2]);
        assert_eq!(urut(Filter { status: s("semua"), ..Default::default() }).await, [3, 4, 2, 5, 1]);
        assert_eq!(urut(Filter { status: s("selesai"), klien: s("1"), ..Default::default() }).await, [1]);
        assert_eq!(urut(Filter { aset: Some(printer.to_string()), status: s("semua"), ..Default::default() }).await, [4, 5, 1]);
        assert_eq!(urut(Filter { cabang: Some(u.denpasar.to_string()), ..Default::default() }).await, [3]);
        // yang batal tidak dihitung sebagai perangkat yang sering bermasalah
        sqlx::query("UPDATE tiket SET created_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-100 days') WHERE id = 1").execute(&u.db).await.unwrap();
        sqlx::query("UPDATE tiket SET created_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = 4").execute(&u.db).await.unwrap();
        assert!(sering(&u.db, &u.admin, &Filter::default()).await.unwrap().is_empty());
        sqlx::query("UPDATE tiket SET aset_id = ?, created_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = 2").bind(printer).execute(&u.db).await.unwrap();
        assert_eq!(sering(&u.db, &u.admin, &Filter::default()).await.unwrap(), [(printer, "PRN-KASIR".into(), "Medan, Klien A".into(), 2)]);

        // AC-25.8: waktu di zona cabang, lamanya angka, isian pelapor tidak jadi rumus
        sqlx::query("UPDATE tiket SET created_at = '2026-12-01T02:00:00Z' WHERE id = 1").execute(&u.db).await.unwrap();
        let b = cari(&u.db, &u.admin, &Filter { status: s("selesai"), ..Default::default() }, -1, 0).await.unwrap();
        assert_eq!((b[0].dilaporkan.as_str(), b[0].ditutup.as_deref(), b[0].lama().as_str()), ("2026-12-01T09:00:00", Some("2026-12-01T12:30:00"), "3 jam"));
        let baris: Vec<_> = crate::impor::baca_file(&buat_ekspor(&b).unwrap()).unwrap().into_iter().map(|(_, r)| r).collect();
        assert_eq!(baris.len(), 2);
        assert_eq!(baris[1][2..9], ["Rina", "Klien A", "Medan", "PRN-KASIR", "AST-000001", "=1+1\nnyangkut", "Selesai"]);
        assert_eq!((baris[1][0].as_str(), baris[1][11].as_str()), ("1", "3.5"));
    }
}
