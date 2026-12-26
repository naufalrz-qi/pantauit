//! FR-10 backup, FR-11 restore, dan pembersihan retensi harian (BR-11). Halamannya hanya untuk Superadmin (BR-12).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{env, io};

use askama::Template;
use axum::{
    Form,
    body::Body,
    extract::{Multipart, Path as Url, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use serde_json::json;
use sqlx::{Connection, SqliteConnection, SqlitePool, migrate::MigrateError, sqlite::SqliteConnectOptions};
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;

use crate::agent::mulai_masa_tenang;
use crate::aset::{sekarang, tanggal_jam};
use crate::audit::{self, Audit};
use crate::auth::{FormCsrf, Sesi};
use crate::web::{galat, gagal_server, halaman, tak_ada};

/// Batas upload Cloudflare Free (EC-16), plus ruang untuk pembungkus multipart.
pub const BATAS_BODY: usize = 100 * 1024 * 1024 + 64 * 1024;
const SIMPAN_OTOMATIS: usize = 14;
const SIMPAN_SEBELUM_RESTORE: usize = 5;
const TIDAK_VALID: &str = "File bukan backup Arunika Netra yang valid";
const LEBIH_BARU: &str = "Backup ini dari versi aplikasi yang lebih baru";
const TERLALU_BESAR: &str = "File lebih dari 100 MB. Salin ke folder backup di server, lalu pulihkan dari daftar.";

fn folder() -> PathBuf {
    env::var("BACKUP_DIR").unwrap_or_else(|_| "backup".into()).into()
}

#[derive(Debug)]
enum GagalBackup {
    Db(sqlx::Error),
    Io(io::Error),
}

impl From<sqlx::Error> for GagalBackup {
    fn from(e: sqlx::Error) -> Self {
        GagalBackup::Db(e)
    }
}

impl From<io::Error> for GagalBackup {
    fn from(e: io::Error) -> Self {
        GagalBackup::Io(e)
    }
}

impl GagalBackup {
    /// Alasan singkat untuk banner; detailnya di log server.
    fn alasan(&self) -> &'static str {
        match self {
            GagalBackup::Db(e) => match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("13") => "disk penuh", // SQLITE_FULL
                Some("14") => "folder backup tidak bisa ditulis", // SQLITE_CANTOPEN
                _ => "lihat log server",
            },
            GagalBackup::Io(e) if e.kind() == io::ErrorKind::StorageFull => "disk penuh",
            GagalBackup::Io(_) => "folder backup tidak bisa ditulis",
        }
    }
}

/// File sementara; terhapus sendiri di semua jalur keluar (AC-10.4).
struct Sementara(PathBuf);

impl Sementara {
    fn baru(dir: &Path) -> Self {
        Sementara(dir.join(format!("{:016x}.tmp", rand::random::<u64>())))
    }
}

impl Drop for Sementara {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------- Membuat backup ----------

/// Satu backup dalam satu waktu, supaya nama file tidak bertabrakan.
static SATU_SATU: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Backup konsisten walau aplikasi sedang dipakai. Hasil = nama file di `dir`.
async fn buat(db: &SqlitePool, dir: &Path, jenis: &str) -> Result<String, GagalBackup> {
    let _satu = SATU_SATU.lock().await;
    tokio::fs::create_dir_all(dir).await?;
    let tmp = Sementara::baru(dir);
    let cap: String = sqlx::query_scalar("SELECT strftime('%Y%m%d-%H%M', 'now', '+7 hours')").fetch_one(db).await?;
    sqlx::query("VACUUM INTO ?").bind(tmp.0.to_string_lossy()).execute(db).await?;
    tokio::fs::OpenOptions::new().write(true).open(&tmp.0).await?.sync_all().await?;
    // menit yang sama: jangan menimpa, backup sebelum-restore bisa jadi satu-satunya salinan data
    let mut nama = format!("pantauit-{cap}-{jenis}.db");
    let mut n = 1;
    while dir.join(&nama).exists() {
        n += 1;
        nama = format!("pantauit-{cap}-{jenis}_{n}.db");
    }
    tokio::fs::rename(&tmp.0, dir.join(&nama)).await?;
    Ok(nama)
}

struct Berkas {
    nama: String,
    ukuran: u64,
    /// "20261218-0930" WIB, dari nama file; file yang disalin dengan nama lain memakai waktu file
    cap: String,
}

impl Berkas {
    fn ukuran(&self) -> String {
        format!("{:.1} MB", self.ukuran as f64 / 1_048_576.0).replace('.', ",")
    }
    fn waktu(&self) -> String {
        let c = &self.cap;
        tanggal_jam(&format!("{}-{}-{}T{}:{}", &c[..4], &c[4..6], &c[6..8], &c[9..11], &c[11..13]))
    }
}

fn cap_dari_nama(nama: &str) -> Option<&str> {
    let cap = nama.strip_prefix("pantauit-")?.get(..13)?;
    cap.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() }).then_some(cap)
}

/// Semua file .db di folder backup, terbaru di atas.
async fn berkas(db: &SqlitePool, dir: &Path) -> Result<Vec<Berkas>, GagalBackup> {
    let mut hasil = Vec::new();
    let mut isi = match tokio::fs::read_dir(dir).await {
        Ok(i) => i,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(hasil), // belum pernah backup
        Err(e) => return Err(e.into()),
    };
    while let Some(f) = isi.next_entry().await? {
        let (Ok(nama), meta) = (f.file_name().into_string(), f.metadata().await?) else { continue };
        if !meta.is_file() || !nama.ends_with(".db") {
            continue;
        }
        let cap = match cap_dari_nama(&nama) {
            Some(c) => c.to_owned(),
            None => {
                let detik = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                sqlx::query_scalar("SELECT strftime('%Y%m%d-%H%M', ?, 'unixepoch', '+7 hours')").bind(detik).fetch_one(db).await?
            }
        };
        hasil.push(Berkas { nama, ukuran: meta.len(), cap });
    }
    hasil.sort_by(|a, b| (&b.cap, &b.nama).cmp(&(&a.cap, &a.nama)));
    Ok(hasil)
}

/// Sisakan `simpan` backup terbaru dari satu jenis (BR-11). Backup manual dan file salinan tidak disentuh.
async fn rapikan(db: &SqlitePool, dir: &Path, jenis: &str, simpan: usize) -> Result<(), GagalBackup> {
    let milik = |b: &Berkas| {
        let sisa = b.nama.strip_prefix(&format!("pantauit-{}-{jenis}", b.cap));
        sisa.is_some_and(|s| s.starts_with('.') || s.starts_with('_'))
    };
    for b in berkas(db, dir).await?.into_iter().filter(milik).skip(simpan) {
        tokio::fs::remove_file(dir.join(b.nama)).await?;
    }
    Ok(())
}

// ---------- Backup otomatis dan pembersihan harian ----------

/// Kegagalan terakhir, juga disimpan di memori: saat disk penuh, info_sistem bisa ikut gagal ditulis.
static GAGAL: Mutex<Option<(i64, &'static str)>> = Mutex::new(None);

pub struct Info {
    /// alasan, jika backup otomatis terakhir gagal
    pub gagal: Option<String>,
    /// waktu WIB percobaan terakhir dan backup otomatis terakhir yang berhasil
    terakhir: Option<String>,
    berhasil: Option<String>,
}

pub async fn info(db: &SqlitePool) -> sqlx::Result<Info> {
    let wib = |kunci: &'static str| {
        sqlx::query_scalar::<_, String>("SELECT strftime('%Y-%m-%dT%H:%M', nilai, '+7 hours') FROM info_sistem WHERE kunci = ?").bind(kunci)
    };
    let status: Option<String> =
        sqlx::query_scalar("SELECT nilai FROM info_sistem WHERE kunci = 'backup_terakhir_status'").fetch_optional(db).await?;
    let di_memori = GAGAL.lock().ok().and_then(|g| g.map(|(_, alasan)| alasan.to_owned()));
    Ok(Info {
        gagal: di_memori.or_else(|| status.filter(|s| s != "berhasil")),
        terakhir: wib("backup_terakhir_at").fetch_optional(db).await?.map(|t| tanggal_jam(&t)),
        berhasil: wib("backup_berhasil_at").fetch_optional(db).await?.map(|t| tanggal_jam(&t)),
    })
}

fn jam_backup() -> String {
    env::var("JAM_BACKUP").unwrap_or_else(|_| "02:00".into())
}

/// Jadwal (WIB) terakhir yang sudah lewat, dalam detik unix.
fn jadwal_terakhir(kini: i64, jam: &str) -> i64 {
    let menit = jam.split_once(':').and_then(|(j, m)| Some(j.trim().parse::<i64>().ok()? * 60 + m.trim().parse::<i64>().ok()?));
    let menit = menit.filter(|m| (0..1440).contains(m)).unwrap_or(120);
    let t = (kini + 25_200).div_euclid(86_400) * 86_400 - 25_200 + menit * 60;
    if t > kini { t - 86_400 } else { t }
}

/// Jadwal terakhir belum punya backup (termasuk terlewat karena server mati, EC-10). Yang gagal dicoba lagi tiap jam.
fn perlu_backup(kini: i64, jam: &str, berhasil: Option<i64>, dicoba: Option<i64>) -> bool {
    let jadwal = jadwal_terakhir(kini, jam);
    berhasil.is_none_or(|b| b < jadwal) && dicoba.is_none_or(|d| d < jadwal || kini - d >= 3600)
}

/// Dipanggil setiap 60 detik.
pub async fn otomatis_jika_perlu(db: &SqlitePool) -> sqlx::Result<()> {
    let waktu = |kunci: &'static str| sqlx::query_scalar::<_, i64>("SELECT unixepoch(nilai) FROM info_sistem WHERE kunci = ?").bind(kunci);
    let berhasil = waktu("backup_berhasil_at").fetch_optional(db).await?;
    let dicoba = waktu("backup_terakhir_at").fetch_optional(db).await?;
    let di_memori = GAGAL.lock().ok().and_then(|g| g.map(|(t, _)| t));
    if perlu_backup(sekarang(), &jam_backup(), berhasil, dicoba.max(di_memori)) {
        otomatis(db, &folder()).await?;
    }
    Ok(())
}

async fn otomatis(db: &SqlitePool, dir: &Path) -> sqlx::Result<()> {
    let hasil = async {
        let nama = buat(db, dir, "otomatis").await?;
        rapikan(db, dir, "otomatis", SIMPAN_OTOMATIS).await?;
        Ok::<_, GagalBackup>(nama)
    };
    let hasil = hasil.await;
    let gagal = match &hasil {
        Ok(nama) => {
            tracing::info!("Backup otomatis: {nama}");
            None
        }
        Err(e) => {
            tracing::error!("Backup otomatis gagal: {e:?}");
            Some((sekarang(), e.alasan()))
        }
    };
    if let Ok(mut g) = GAGAL.lock() {
        *g = gagal;
    }
    catat_info(db, "backup_terakhir_at").await?;
    if hasil.is_ok() {
        catat_info(db, "backup_berhasil_at").await?;
    }
    sqlx::query("INSERT INTO info_sistem (kunci, nilai) VALUES ('backup_terakhir_status', ?) ON CONFLICT (kunci) DO UPDATE SET nilai = excluded.nilai")
        .bind(gagal.map_or("berhasil", |g| g.1))
        .execute(db)
        .await?;
    if let Some((_, alasan)) = gagal {
        audit::catat(db, Audit { aksi: "backup.gagal", detail: Some(json!({ "alasan": alasan })), ..Default::default() }).await?;
    }
    bersihkan(db).await
}

/// Isi = waktu sekarang.
async fn catat_info(db: &SqlitePool, kunci: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO info_sistem (kunci, nilai) VALUES (?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
         ON CONFLICT (kunci) DO UPDATE SET nilai = excluded.nilai",
    )
    .bind(kunci)
    .execute(db)
    .await?;
    Ok(())
}

/// Retensi BR-11, dijalankan setelah backup otomatis.
async fn bersihkan(db: &SqlitePool) -> sqlx::Result<()> {
    for sql in [
        "DELETE FROM riwayat_status WHERE waktu < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-90 days')",
        "DELETE FROM internet_per_jam WHERE jam < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-31 days')",
        "DELETE FROM gangguan_internet WHERE selesai < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-365 days')",
        "DELETE FROM audit_log WHERE waktu < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-365 days')",
        "DELETE FROM percobaan_akses WHERE waktu < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 day')",
        "DELETE FROM sesi WHERE terakhir_aktif_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-8 hours')",
    ] {
        sqlx::query(sql).execute(db).await?;
    }
    Ok(())
}

// ---------- Restore (FR-11) ----------

static PEMELIHARAAN: AtomicBool = AtomicBool::new(false);

/// Selama true, semua request lain dibalas 503 (web.rs) dan tugas berkala dilewati.
pub fn sedang_pemeliharaan() -> bool {
    PEMELIHARAAN.load(Ordering::SeqCst)
}

struct Pemeliharaan;

impl Pemeliharaan {
    /// None jika restore lain sedang berjalan.
    fn mulai() -> Option<Self> {
        (!PEMELIHARAAN.swap(true, Ordering::SeqCst)).then_some(Pemeliharaan)
    }
}

impl Drop for Pemeliharaan {
    fn drop(&mut self) {
        PEMELIHARAAN.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug)]
enum GagalRestore {
    /// file ditolak, data sekarang tidak berubah
    Tolak(&'static str),
    Lain(GagalBackup),
}

impl<E: Into<GagalBackup>> From<E> for GagalRestore {
    fn from(e: E) -> Self {
        GagalRestore::Lain(e.into())
    }
}

/// Cek file backup, lalu jalankan migration jika skemanya lebih lama. `file` = salinan sementara, boleh diubah.
async fn siapkan_sumber(file: &Path) -> Result<(), &'static str> {
    let mut c = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(file)).await.map_err(|_| TIDAK_VALID)?;
    let hasil = periksa_sumber(&mut c).await;
    let _ = c.close().await;
    hasil
}

async fn periksa_sumber(c: &mut SqliteConnection) -> Result<(), &'static str> {
    // bukan SQLite, atau SQLite milik aplikasi lain → tabel ini tidak ada
    let versi: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success = 1").fetch_one(&mut *c).await.map_err(|_| TIDAK_VALID)?;
    let versi = versi.ok_or(TIDAK_VALID)?;
    if crate::MIGRATOR.iter().all(|m| m.version < versi) {
        return Err(LEBIH_BARU);
    }
    let utuh: String = sqlx::query_scalar("PRAGMA integrity_check").fetch_one(&mut *c).await.map_err(|_| TIDAK_VALID)?;
    if utuh != "ok" {
        return Err(TIDAK_VALID);
    }
    crate::MIGRATOR.run(&mut *c).await.map_err(|e| match e {
        MigrateError::VersionMissing(_) => LEBIH_BARU,
        e => {
            tracing::warn!("Migration file restore gagal: {e}");
            TIDAK_VALID
        }
    })?;
    // tanpa Superadmin aktif, tidak ada yang bisa login setelah restore
    let admin: i64 = sqlx::query_scalar("SELECT count(*) FROM pengguna WHERE peran = 'superadmin' AND aktif = 1")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| TIDAK_VALID)?;
    if admin == 0 { Err(TIDAK_VALID) } else { Ok(()) }
}

/// Ganti isi semua tabel dengan isi `sumber` dalam satu transaction: gagal di langkah mana pun = data lama utuh.
/// File database sendiri tidak diganti, jadi pool koneksi tetap dipakai.
async fn ganti_isi(c: &mut SqliteConnection, db: &SqlitePool, dir: &Path, sumber: &Path, nama: &str, pelaku: &Sesi) -> Result<(), GagalRestore> {
    sqlx::query("PRAGMA foreign_keys = OFF").execute(&mut *c).await?; // urutan tabel bebas; dicek sebelum commit
    sqlx::query("ATTACH ? AS sumber").bind(sumber.to_string_lossy()).execute(&mut *c).await?;
    // kunci tulis dipegang dulu, supaya tidak ada perubahan yang terselip di antara backup dan penggantian data
    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
    buat(db, dir, "sebelum-restore").await?;

    // sesi dikosongkan; info_sistem dan percobaan_akses milik server ini, bukan data yang dipulihkan
    let tabel: Vec<(String, String)> = sqlx::query_as(
        "SELECT m.name, (SELECT group_concat('\"' || k.name || '\"') FROM pragma_table_info(m.name) k)
         FROM main.sqlite_master m
         WHERE m.type = 'table' AND m.name NOT GLOB 'sqlite_*'
           AND m.name NOT IN ('_sqlx_migrations', 'sesi', 'info_sistem', 'percobaan_akses')",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (t, kolom) in tabel {
        // nama tabel dan kolom dari skema sendiri, bukan input pengguna
        let sql = format!("DELETE FROM main.\"{t}\"; INSERT INTO main.\"{t}\" ({kolom}) SELECT {kolom} FROM sumber.\"{t}\"");
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM main.sesi").execute(&mut *tx).await?;
    // kode aset yang pernah dibuat setelah backup itu tetap tidak dipakai ulang: ambil nomor terbesar dari keduanya
    sqlx::query(
        "UPDATE main.sqlite_sequence SET seq = max(seq, coalesce((SELECT s.seq FROM sumber.sqlite_sequence s WHERE s.name = main.sqlite_sequence.name), 0))",
    )
    .execute(&mut *tx)
    .await?;
    let yatim: i64 = sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check").fetch_one(&mut *tx).await?;
    if yatim > 0 {
        return Err(GagalRestore::Tolak(TIDAK_VALID));
    }
    // pelaku belum tentu ada di data yang dipulihkan
    let pengguna_id: Option<i64> = sqlx::query_scalar("SELECT id FROM pengguna WHERE id = ? AND username = ?")
        .bind(pelaku.pengguna_id)
        .bind(&pelaku.username)
        .fetch_optional(&mut *tx)
        .await?;
    let detail = Some(json!({ "file": nama, "oleh": pelaku.username }));
    audit::catat(&mut *tx, Audit { pengguna_id, aksi: "restore", detail, ip: pelaku.ip.as_deref(), ..Default::default() }).await?;
    tx.commit().await?;
    Ok(())
}

/// `sumber` = salinan sementara dari file backup.
async fn pulihkan(db: SqlitePool, dir: PathBuf, sumber: Sementara, nama: String, pelaku: Sesi) -> Result<(), GagalRestore> {
    siapkan_sumber(&sumber.0).await.map_err(GagalRestore::Tolak)?;
    let _pemeliharaan = Pemeliharaan::mulai().ok_or(GagalRestore::Tolak("Restore lain sedang berjalan"))?;
    let mut c = db.acquire().await?.detach(); // koneksi sendiri: foreign_keys dan ATTACH tidak terbawa ke pool
    let hasil = ganti_isi(&mut c, &db, &dir, &sumber.0, &nama, &pelaku).await;
    c.close().await?;
    hasil?;
    mulai_masa_tenang(); // agent yang statusnya "online" di backup jangan langsung ditandai offline
    tracing::info!("Data dipulihkan dari {nama} oleh {}", pelaku.username);
    if let Err(e) = rapikan(&db, &dir, "sebelum-restore", SIMPAN_SEBELUM_RESTORE).await {
        tracing::error!("Merapikan backup sebelum-restore gagal: {e:?}");
    }
    Ok(())
}

// ---------- Halaman ----------

#[derive(Template)]
#[template(path = "backup.html")]
struct Halaman {
    menu: &'static str,
    sesi: Sesi,
    info: Info,
    jam: String,
    folder: String,
    berkas: Vec<Berkas>,
    galat: Option<String>,
}

async fn tampil(db: &SqlitePool, sesi: Sesi, status: StatusCode, galat: Option<String>) -> Response {
    let dir = folder();
    let info = match info(db).await {
        Ok(i) => i,
        Err(e) => return gagal_server(e),
    };
    let (berkas, galat) = match berkas(db, &dir).await {
        Ok(b) => (b, galat),
        Err(e) => {
            tracing::error!("Membaca folder backup gagal: {e:?}");
            (Vec::new(), galat.or(Some("Folder backup tidak bisa dibaca. Periksa BACKUP_DIR di file .env server.".into())))
        }
    };
    let folder = std::path::absolute(&dir).unwrap_or(dir).display().to_string();
    halaman(status, Halaman { menu: "backup", sesi, info, jam: jam_backup(), folder, berkas, galat })
}

/// GET /backup
pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r; // AC-10.5
    }
    tampil(&db, sesi, StatusCode::OK, None).await
}

/// Catat audit, lalu kirim file sebagai unduhan (dialirkan dari disk).
async fn kirim(db: &SqlitePool, sesi: &Sesi, nama: &str) -> Response {
    let a = Audit { pengguna_id: Some(sesi.pengguna_id), aksi: "backup.unduh", detail: Some(json!({ "file": nama })), ip: sesi.ip.as_deref(), ..Default::default() };
    if let Err(e) = audit::catat(db, a).await {
        return gagal_server(e);
    }
    let mut res = match ServeFile::new(folder().join(nama)).try_call(Request::new(Body::empty())).await {
        Ok(r) => r.map(Body::new),
        Err(e) => return gagal_server(e),
    };
    let lampiran = HeaderValue::from_str(&format!("attachment; filename=\"{nama}\"")).unwrap_or(HeaderValue::from_static("attachment"));
    res.headers_mut().insert(header::CONTENT_DISPOSITION, lampiran);
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    res
}

/// POST /backup: buat backup manual dan langsung unduh.
pub async fn unduh_sekarang(State(db): State<SqlitePool>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(&f.csrf)) {
        return r;
    }
    match buat(&db, &folder(), "manual").await {
        Ok(nama) => kirim(&db, &sesi, &nama).await,
        Err(e) => {
            tracing::error!("Backup manual gagal: {e:?}");
            let pesan = format!("Backup gagal: {}.", e.alasan());
            tampil(&db, sesi, StatusCode::INTERNAL_SERVER_ERROR, Some(pesan)).await
        }
    }
}

/// true jika `nama` memang ada di folder backup. Nama dari URL/form tidak pernah dipakai sebagai path langsung.
async fn ada(db: &SqlitePool, nama: &str) -> bool {
    berkas(db, &folder()).await.is_ok_and(|b| b.iter().any(|b| b.nama == nama))
}

/// GET /backup/{nama}
pub async fn unduh(State(db): State<SqlitePool>, Url(nama): Url<String>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    if !ada(&db, &nama).await {
        return tak_ada();
    }
    kirim(&db, &sesi, &nama).await
}

struct FormRestore {
    konfirmasi: String,
    /// nama file dari daftar
    pilihan: String,
    unggahan: Option<(Sementara, String)>,
}

/// Baca form multipart. File unggahan langsung ditulis ke disk, dan baru diterima setelah token CSRF cocok.
async fn baca_form(sesi: &Sesi, dir: &Path, mut mp: Multipart) -> Result<FormRestore, Response> {
    let tolak = |e: axum::extract::multipart::MultipartError| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => galat(StatusCode::PAYLOAD_TOO_LARGE, "File terlalu besar", TERLALU_BESAR),
        s => galat(s, "Unggahan gagal", "Kiriman terputus. Coba lagi."),
    };
    let mut f = FormRestore { konfirmasi: String::new(), pilihan: String::new(), unggahan: None };
    let mut sah = false;
    while let Some(mut field) = mp.next_field().await.map_err(tolak)? {
        match field.name().unwrap_or_default() {
            "csrf" => {
                sesi.cek_csrf(&field.text().await.map_err(tolak)?)?;
                sah = true;
            }
            _ if !sah => break,
            "konfirmasi" => f.konfirmasi = field.text().await.map_err(tolak)?,
            "file" => f.pilihan = field.text().await.map_err(tolak)?,
            "unggah" => {
                let nama = field.file_name().unwrap_or_default().to_owned();
                if nama.is_empty() {
                    continue;
                }
                tokio::fs::create_dir_all(dir).await.map_err(gagal_server)?;
                let tmp = Sementara::baru(dir);
                let mut file = tokio::fs::File::create(&tmp.0).await.map_err(gagal_server)?;
                while let Some(potongan) = field.chunk().await.map_err(tolak)? {
                    file.write_all(&potongan).await.map_err(gagal_server)?;
                }
                file.flush().await.map_err(gagal_server)?;
                f.unggahan = Some((tmp, nama));
            }
            _ => {}
        }
    }
    if sah { Ok(f) } else { Err(sesi.cek_csrf("").err().unwrap_or_else(tak_ada)) }
}

/// POST /backup/pulihkan
pub async fn restore(State(db): State<SqlitePool>, sesi: Sesi, mp: Multipart) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    let dir = folder();
    let f = match baca_form(&sesi, &dir, mp).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    const SALAH: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
    if f.konfirmasi != "PULIHKAN" {
        return tampil(&db, sesi, SALAH, Some("Ketik PULIHKAN untuk melanjutkan".into())).await; // AC-11.5
    }
    let (sumber, nama) = if !f.pilihan.is_empty() {
        if !ada(&db, &f.pilihan).await {
            return tampil(&db, sesi, SALAH, Some("File backup itu sudah tidak ada di folder backup.".into())).await;
        }
        let tmp = Sementara::baru(&dir);
        if let Err(e) = tokio::fs::copy(dir.join(&f.pilihan), &tmp.0).await {
            return gagal_server(e);
        }
        (tmp, f.pilihan)
    } else if let Some(u) = f.unggahan {
        u
    } else {
        return tampil(&db, sesi, SALAH, Some("Pilih file backup dulu.".into())).await;
    };
    // thread sendiri: restore tetap selesai walau browser atau tunnel memutus koneksi
    // (block_on karena future migrator sqlx belum bisa dibuktikan Send oleh compiler)
    let (rt, db2, pelaku) = (tokio::runtime::Handle::current(), db.clone(), sesi.clone());
    match tokio::task::spawn_blocking(move || rt.block_on(pulihkan(db2, dir, sumber, nama, pelaku))).await {
        Ok(Ok(())) => Redirect::to("/login?pulih=1").into_response(),
        Ok(Err(GagalRestore::Tolak(pesan))) => tampil(&db, sesi, SALAH, Some(format!("{pesan}. Data sekarang tidak berubah."))).await,
        Ok(Err(GagalRestore::Lain(e))) => {
            tracing::error!("Restore gagal: {e:?}");
            let pesan = format!("Restore gagal: {}. Data sekarang tidak berubah.", e.alasan());
            tampil(&db, sesi, StatusCode::INTERNAL_SERVER_ERROR, Some(pesan)).await
        }
        Err(e) => gagal_server(e),
    }
}

/// Balasan 503 selama restore (dipakai middleware di web.rs).
pub fn balasan_pemeliharaan(api: bool) -> Response {
    let mut res = if api {
        (StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({ "error": "Server sedang memulihkan data" }))).into_response()
    } else {
        galat(StatusCode::SERVICE_UNAVAILABLE, "Sedang memulihkan data", "Arunika Netra sedang dipulihkan dari backup. Coba lagi dalam 1 menit.")
    };
    res.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    res
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{Uji, data};

    /// Folder uji yang terhapus sendiri.
    struct Folder(PathBuf);

    impl Folder {
        fn baru() -> Self {
            let p = env::temp_dir().join(format!("pantauit-uji-{:016x}", rand::random::<u64>()));
            std::fs::create_dir_all(&p).unwrap();
            Folder(p)
        }
        fn isi(&self) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
            v.sort();
            v
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Database uji berupa file (WAL), seperti aslinya.
    async fn siapkan(f: &Folder) -> Uji {
        let db = crate::buka_db(&format!("sqlite:{}", f.0.join("utama.sqlite").display())).await.unwrap();
        crate::aset::tes::isi(db).await
    }

    async fn tunggal<T>(db: &SqlitePool, sql: &'static str) -> T
    where
        T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite>,
    {
        sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
    }

    async fn dari(dir: &Path, nama: &str) -> Sementara {
        let t = Sementara::baru(dir);
        std::fs::copy(dir.join(nama), &t.0).unwrap();
        t
    }

    #[test]
    fn jadwal() {
        const JAM_7_PAGI: i64 = 1_797_552_000; // 18 Des 2026 07:00 WIB
        let jam_2 = JAM_7_PAGI - 5 * 3600;
        assert_eq!(jadwal_terakhir(JAM_7_PAGI, "02:00"), jam_2);
        assert_eq!(jadwal_terakhir(jam_2 - 60, "02:00"), jam_2 - 86_400);
        assert_eq!(jadwal_terakhir(JAM_7_PAGI, "ngawur"), jam_2);
        // AC-10.3: terakhir berhasil 29 jam lalu → langsung; sudah berhasil jam 02:00 → tidak
        assert!(perlu_backup(JAM_7_PAGI, "02:00", Some(JAM_7_PAGI - 29 * 3600), None));
        assert!(!perlu_backup(JAM_7_PAGI, "02:00", Some(jam_2 + 5), Some(jam_2 + 5)));
        assert!(perlu_backup(JAM_7_PAGI, "02:00", None, None));
        // gagal: dicoba lagi setelah 1 jam
        assert!(!perlu_backup(JAM_7_PAGI, "02:00", None, Some(JAM_7_PAGI - 600)));
        assert!(perlu_backup(JAM_7_PAGI, "02:00", None, Some(JAM_7_PAGI - 3600)));
    }

    #[tokio::test]
    async fn otomatis_14_terbaru() {
        // AC-10.2
        let f = Folder::baru();
        let u = siapkan(&f).await;
        let dir = f.0.join("backup");
        std::fs::create_dir(&dir).unwrap();
        for i in 1..=14 {
            std::fs::write(dir.join(format!("pantauit-202612{i:02}-0200-otomatis.db")), "x").unwrap();
        }
        std::fs::write(dir.join("pantauit-20250101-0200-manual.db"), "x").unwrap();
        std::fs::write(dir.join("salinan dari server lama.db"), "x").unwrap();
        otomatis(&u.db, &dir).await.unwrap();
        let isi = berkas(&u.db, &dir).await.unwrap();
        assert_eq!(isi.iter().filter(|b| b.nama.contains("otomatis")).count(), 14);
        assert!(!isi.iter().any(|b| b.nama == "pantauit-20261201-0200-otomatis.db"));
        assert_eq!(isi.len(), 16); // manual dan salinan tidak disentuh
        assert_eq!(isi.last().unwrap().waktu(), "1 Jan 2025, 02:00");
        let i = info(&u.db).await.unwrap();
        assert!(i.gagal.is_none() && i.berhasil.is_some());

        // AC-10.4: gagal → tidak ada file tersisa, status dan audit tercatat
        let bukan_folder = f.0.join("utama.sqlite");
        otomatis(&u.db, &bukan_folder).await.unwrap();
        assert_eq!(info(&u.db).await.unwrap().gagal.as_deref(), Some("folder backup tidak bisa ditulis"));
        assert_eq!(tunggal::<String>(&u.db, "SELECT detail FROM audit_log WHERE aksi = 'backup.gagal'").await, r#"{"alasan":"folder backup tidak bisa ditulis"}"#);
        *GAGAL.lock().unwrap() = None;
    }

    #[tokio::test]
    async fn disk_penuh() {
        // AC-10.4: kode SQLITE_FULL dipancing lewat batas ukuran database
        let f = Folder::baru();
        let u = siapkan(&f).await;
        let mut c = u.db.acquire().await.unwrap().detach();
        sqlx::raw_sql("PRAGMA max_page_count = 1").execute(&mut c).await.unwrap(); // dibulatkan ke ukuran sekarang
        let isi = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
                   INSERT INTO klien (nama, catatan) SELECT 'K' || i, hex(randomblob(400)) FROM n";
        let e = sqlx::query(isi).execute(&mut c).await.unwrap_err();
        assert_eq!(GagalBackup::Db(e).alasan(), "disk penuh");
        assert_eq!(GagalBackup::Io(io::ErrorKind::StorageFull.into()).alasan(), "disk penuh");
    }

    #[tokio::test]
    async fn retensi() {
        // AC-09.3, BR-11
        let f = Folder::baru();
        let u = siapkan(&f).await;
        sqlx::raw_sql(
            "DELETE FROM audit_log;
             INSERT INTO audit_log (aksi, waktu) VALUES ('lama', strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-366 days')), ('baru', strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-364 days'));
             INSERT INTO percobaan_akses (jenis, kunci, ip, berhasil, waktu) VALUES ('login', 'a', '-', 0, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-2 days')), ('login', 'b', '-', 0, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));",
        )
        .execute(&u.db)
        .await
        .unwrap();
        crate::aset::simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO riwayat_status (aset_id, status, waktu) VALUES (1, 'online', strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-91 days')), (1, 'offline', strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-89 days'))",
        )
        .execute(&u.db)
        .await
        .unwrap();
        bersihkan(&u.db).await.unwrap();
        assert_eq!(tunggal::<i64>(&u.db, "SELECT count(*) FROM audit_log WHERE aksi IN ('lama', 'baru')").await, 1);
        assert_eq!(tunggal::<String>(&u.db, "SELECT kunci FROM percobaan_akses").await, "b");
        assert_eq!(tunggal::<String>(&u.db, "SELECT status FROM riwayat_status").await, "offline");
    }

    #[tokio::test]
    async fn pulihkan_data() {
        // AC-11.1
        let f = Folder::baru();
        let u = siapkan(&f).await;
        let dir = f.0.join("backup");
        crate::aset::simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        let nama = buat(&u.db, &dir, "manual").await.unwrap();
        assert!(cap_dari_nama(&nama).is_some() && nama.ends_with("-manual.db"));
        // backup dibuat dua kali di menit yang sama tidak saling menimpa
        assert_ne!(buat(&u.db, &dir, "manual").await.unwrap(), nama);

        crate::aset::simpan(&u.db, &u.admin, None, &data("PC-02", u.medan)).await.unwrap();
        sqlx::raw_sql("UPDATE aset SET nama = 'DIUBAH' WHERE id = 1; INSERT INTO sesi (id_hash, pengguna_id, csrf_token) VALUES ('x', 1, 'y'); INSERT INTO info_sistem VALUES ('backup_terakhir_status', 'berhasil')")
            .execute(&u.db)
            .await
            .unwrap();
        pulihkan(u.db.clone(), dir.clone(), dari(&dir, &nama).await, nama.clone(), u.admin.clone()).await.unwrap();

        assert_eq!(tunggal::<String>(&u.db, "SELECT group_concat(nama) FROM aset").await, "PC-01");
        assert_eq!(tunggal::<i64>(&u.db, "SELECT count(*) FROM sesi").await, 0);
        assert_eq!(tunggal::<i64>(&u.db, "SELECT count(*) FROM info_sistem").await, 1);
        assert_eq!(tunggal::<String>(&u.db, "SELECT detail FROM audit_log WHERE aksi = 'restore' AND pengguna_id = 1").await, format!(r#"{{"file":"{nama}","oleh":"admin"}}"#));
        assert_eq!(tunggal::<String>(&u.db, "PRAGMA integrity_check").await, "ok");
        // foreign key tetap aktif di pool, dan kode aset lama tidak dipakai ulang
        assert!(sqlx::query("INSERT INTO pengguna_klien VALUES (99, 99)").execute(&u.db).await.is_err());
        let id = crate::aset::simpan(&u.db, &u.admin, None, &data("PC-03", u.medan)).await.unwrap();
        assert_eq!(id, 3);

        // data sebelum restore tersimpan dan bisa dipulihkan lagi; file sementara bersih
        let sebelum = f_isi(&dir, "sebelum-restore");
        assert_eq!((sebelum.len(), f_isi(&dir, ".tmp").len(), sedang_pemeliharaan()), (1, 0, false));
        pulihkan(u.db.clone(), dir.clone(), dari(&dir, &sebelum[0]).await, sebelum[0].clone(), u.admin.clone()).await.unwrap();
        assert_eq!(tunggal::<String>(&u.db, "SELECT group_concat(nama) FROM aset").await, "DIUBAH,PC-02");
    }

    fn f_isi(dir: &Path, mengandung: &str) -> Vec<String> {
        Folder::isi(&std::mem::ManuallyDrop::new(Folder(dir.to_owned()))).into_iter().filter(|n| n.contains(mengandung)).collect()
    }

    #[tokio::test]
    async fn file_restore_ditolak() {
        let f = Folder::baru();
        let u = siapkan(&f).await;
        let dir = f.0.join("backup");
        let nama = buat(&u.db, &dir, "manual").await.unwrap();
        let coba = async |file: &str| match siapkan_sumber(&dari(&dir, file).await.0).await {
            Ok(()) => "diterima",
            Err(e) => e,
        };
        // AC-11.2
        std::fs::write(dir.join("foto.db"), [0xFF, 0xD8, 0xFF, 0xE0].repeat(500)).unwrap();
        std::fs::write(dir.join("kosong.db"), "").unwrap();
        assert_eq!((coba("foto.db").await, coba("kosong.db").await), (TIDAK_VALID, TIDAK_VALID));
        assert_eq!(coba(&nama).await, "diterima");

        let ubah = async |sql: &'static str| {
            let mut c = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(dir.join(&nama))).await.unwrap();
            sqlx::raw_sql(sql).execute(&mut c).await.unwrap();
            c.close().await.unwrap();
        };
        // tanpa Superadmin aktif: semua orang terkunci di luar
        ubah("UPDATE pengguna SET aktif = 0").await;
        assert_eq!(coba(&nama).await, TIDAK_VALID);
        ubah("UPDATE pengguna SET aktif = 1").await;
        // AC-11.3
        ubah("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (9999, 'nanti', 1, x'00', 0)").await;
        assert_eq!(coba(&nama).await, LEBIH_BARU);
        // skema versi yang sama tapi isinya berbeda
        ubah("DELETE FROM _sqlx_migrations WHERE version = 9999; UPDATE _sqlx_migrations SET checksum = x'00'").await;
        assert_eq!(coba(&nama).await, TIDAK_VALID);
    }
}
