//! FR-05, FR-06, FR-14: API agent, status koneksi, kondisi PC, dan cabut token.
//! Format JSON-nya ada di crate `shared`, dipakai bersama program agent.

use std::net::IpAddr;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::{
    Form, Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use pantauit_shared::{Disk, Drive, Galat, JenisDisk, Kesehatan, Laporan, Pendaftaran, Terdaftar, bersihkan_seri};
use serde_json::{Map, json};
use sqlx::{SqliteExecutor, SqlitePool};

use crate::aset::{sekarang, tanggal_jam};
use crate::audit::{self, Audit};
use crate::auth::{self, FormCsrf, Sesi};
use crate::env_angka;
use crate::web::{Gagal, gagal_server, id_url, tak_ada};

fn galat_api(status: StatusCode, pesan: &str) -> Response {
    (status, Json(Galat { error: pesan.into() })).into_response()
}

fn gagal_api(e: sqlx::Error) -> Response {
    tracing::error!("API agent: {e}");
    galat_api(StatusCode::INTERNAL_SERVER_ERROR, "Terjadi kesalahan di server")
}

// ---------- FR-05: pendaftaran ----------

#[derive(Debug, PartialEq)]
enum HasilDaftar {
    Token(String),
    KodeSalah,
    Dibatasi,
    AsetPensiun,
}

/// BR-08, BR-09, BR-17. Aset, agent, dan audit dalam satu transaction (NFR-04).
async fn coba_daftar(db: &SqlitePool, p: &Pendaftaran, ip: Option<&str>) -> sqlx::Result<HasilDaftar> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let gagal: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM percobaan_akses WHERE jenis = 'daftar_agent' AND ip = ? AND berhasil = 0
           AND waktu > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour')",
    )
    .bind(ip.unwrap_or("-"))
    .fetch_one(&mut *tx)
    .await?;
    if gagal >= 10 {
        return Ok(HasilDaftar::Dibatasi);
    }
    let cabang: Option<(i64, i64)> = sqlx::query_as(
        "SELECT c.id, c.klien_id FROM cabang c JOIN klien k ON k.id = c.klien_id
         WHERE c.kode_pendaftaran = ? AND c.aktif = 1 AND k.aktif = 1",
    )
    .bind(p.kode.trim().to_uppercase())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((cabang_id, klien_id)) = cabang else {
        sqlx::query("INSERT INTO percobaan_akses (jenis, kunci, ip, berhasil) VALUES ('daftar_agent', '-', ?, 0)")
            .bind(ip.unwrap_or("-"))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(HasilDaftar::KodeSalah);
    };

    let seri = bersihkan_seri(p.nomor_seri.as_deref());
    // Nomor seri lebih dipercaya. Token lama hanya untuk PC tanpa nomor seri, dan boleh sudah dicabut:
    // yang dibuktikan cuma "ini PC yang sama", izin mendaftarnya tetap dari kode cabang.
    let cocok: Option<(i64, bool)> = sqlx::query_as(
        "SELECT id, status = 'dipensiunkan' FROM aset
         WHERE klien_id = ?1 AND (nomor_seri = ?2 OR (?2 IS NULL AND id = (SELECT aset_id FROM agent WHERE token_hash = ?3)))",
    )
    .bind(klien_id)
    .bind(&seri)
    .bind(p.token_lama.as_deref().map(auth::hash_token))
    .fetch_optional(&mut *tx)
    .await?;
    let mut detail = Map::from_iter([("hostname".into(), json!(p.hostname))]);
    let aset_id = match cocok {
        Some((_, true)) => return Ok(HasilDaftar::AsetPensiun),
        Some((id, false)) => id,
        None => {
            detail.insert("aset".into(), json!("baru, perlu dilengkapi"));
            sqlx::query("INSERT INTO aset (klien_id, cabang_id, nama, jenis, nomor_seri, perlu_dilengkapi) VALUES (?, ?, ?, 'pc', ?, 1)")
                .bind(klien_id)
                .bind(cabang_id)
                .bind(&p.hostname)
                .bind(&seri)
                .execute(&mut *tx)
                .await?
                .last_insert_rowid()
        }
    };
    if cabut_token(&mut *tx, aset_id).await? {
        detail.insert("token_lama".into(), json!("dicabut"));
    }
    let token = auth::token_baru();
    sqlx::query(
        "INSERT INTO agent (aset_id, token_hash, aktif, hostname, nomor_seri_lapor, os, ip_publik, versi_agent) VALUES (?, ?, 1, ?, ?, ?, ?, ?)",
    )
    .bind(aset_id)
    .bind(auth::hash_token(&token))
    .bind(&p.hostname)
    .bind(&p.nomor_seri)
    .bind(&p.os)
    .bind(ip)
    .bind(&p.versi_agent)
    .execute(&mut *tx)
    .await?;
    let a = Audit { aksi: "agent.daftar", objek_tipe: Some("aset"), objek_id: Some(aset_id), klien_id: Some(klien_id), detail: Some(detail.into()), ip, ..Default::default() };
    audit::catat(&mut *tx, a).await?;
    tx.commit().await?;
    Ok(HasilDaftar::Token(token))
}

/// true jika tadinya ada agent aktif.
async fn cabut_token<'e>(db: impl SqliteExecutor<'e>, aset_id: i64) -> sqlx::Result<bool> {
    let h = sqlx::query("UPDATE agent SET aktif = 0, dicabut_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE aset_id = ? AND aktif = 1")
        .bind(aset_id)
        .execute(db)
        .await?;
    Ok(h.rows_affected() > 0)
}

/// POST /api/agent/daftar
pub async fn daftar(State(db): State<SqlitePool>, headers: HeaderMap, body: Bytes) -> Response {
    let Ok(p) = serde_json::from_slice::<Pendaftaran>(&body) else {
        return galat_api(StatusCode::BAD_REQUEST, "Isi JSON tidak sesuai format");
    };
    if let Err(e) = p.periksa() {
        return galat_api(StatusCode::BAD_REQUEST, e);
    }
    match coba_daftar(&db, &p, auth::ip(&headers).as_deref()).await {
        Ok(HasilDaftar::Token(token)) => (StatusCode::CREATED, Json(Terdaftar { token })).into_response(),
        Ok(HasilDaftar::KodeSalah) => galat_api(StatusCode::FORBIDDEN, "Kode pendaftaran salah atau tidak berlaku"),
        Ok(HasilDaftar::Dibatasi) => galat_api(StatusCode::TOO_MANY_REQUESTS, "Terlalu banyak percobaan. Coba lagi 1 jam lagi."),
        Ok(HasilDaftar::AsetPensiun) => {
            galat_api(StatusCode::CONFLICT, "Aset PC ini sudah dipensiunkan. Aktifkan dulu di PantauIT.")
        }
        Err(e) => gagal_api(e),
    }
}

// ---------- FR-06: laporan ----------

/// Batas BR-21 dari `.env`.
pub struct Batas {
    sisa: i64,
    suhu: i64,
    aus: i64,
}

impl Batas {
    pub fn baca() -> Self {
        Batas {
            sisa: env_angka("BATAS_DISK_SISA_PERSEN", 10),
            suhu: env_angka("BATAS_SUHU_DISK_C", 60),
            aus: env_angka("BATAS_AUS_SSD_PERSEN", 90),
        }
    }
}

/// BR-21: alasan aset masuk Perlu dicek. Kosong = tidak perlu. CPU dan RAM tidak memicu.
fn alasan(drive: &[Drive], disk: &[Disk], b: &Batas) -> Vec<String> {
    let mut hasil = Vec::new();
    for d in disk {
        match d.kesehatan {
            Kesehatan::Peringatan => hasil.push(format!("Disk {}: Windows memprediksi kerusakan", d.model)),
            Kesehatan::Rusak => hasil.push(format!("Disk {}: rusak menurut Windows", d.model)),
            Kesehatan::Sehat | Kesehatan::TidakDiketahui => {}
        }
        if let Some(s) = d.suhu_c.filter(|s| *s >= b.suhu) {
            hasil.push(format!("Disk {}: {s}°C", d.model));
        }
        if let Some(a) = d.aus_persen.filter(|a| *a >= b.aus) {
            hasil.push(format!("Disk {}: aus {a}%", d.model));
        }
    }
    for d in drive.iter().filter(|d| d.sisa_persen < b.sisa) {
        hasil.push(format!("Drive {}: sisa {}%", d.huruf, d.sisa_persen));
    }
    hasil
}

/// Alasan dari JSON yang tersimpan di tabel agent.
pub fn alasan_tersimpan(drive: Option<&str>, disk: Option<&str>, b: &Batas) -> Vec<String> {
    alasan(&dari_json(drive), &dari_json(disk), b)
}

fn dari_json<T: serde::de::DeserializeOwned>(s: Option<&str>) -> Vec<T> {
    s.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

/// Simpan laporan. false = token tidak dikenal atau sudah dicabut.
/// `kini` = jam server (EC-06), dalam detik unix.
async fn terima(db: &SqlitePool, token: &str, l: &Laporan, ip: Option<&str>, kini: i64) -> sqlx::Result<bool> {
    let ip_lokal = l.ip_lokal.iter().map(IpAddr::to_string).collect::<Vec<_>>().join(", ");
    let perlu_dicek = !alasan(&l.drive, &l.disk, &Batas::baca()).is_empty();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let agent: Option<(i64, i64, bool)> =
        sqlx::query_as("SELECT id, aset_id, status_koneksi = 'online' FROM agent WHERE token_hash = ? AND aktif = 1")
            .bind(auth::hash_token(token))
            .fetch_optional(&mut *tx)
            .await?;
    let Some((id, aset_id, online)) = agent else { return Ok(false) };
    sqlx::query(
        "UPDATE agent SET hostname = ?, nomor_seri_lapor = ?, os = ?, ip_lokal = ?, ip_publik = ?, uptime_detik = ?,
                cpu_persen = ?, ram_persen = ?, ram_total_mb = ?, drive = ?, disk = ?, perlu_dicek = ?, versi_agent = ?,
                status_koneksi = 'online', terakhir_melapor = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch')
         WHERE id = ?",
    )
    .bind(&l.hostname)
    .bind(&l.nomor_seri)
    .bind(&l.os)
    .bind(ip_lokal)
    .bind(ip)
    .bind(l.uptime_detik)
    .bind(l.cpu_persen)
    .bind(l.ram_persen)
    .bind(l.ram_total_mb)
    .bind(json!(l.drive).to_string())
    .bind(json!(l.disk).to_string())
    .bind(perlu_dicek)
    .bind(&l.versi_agent)
    .bind(kini)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if !online {
        sqlx::query("INSERT INTO riwayat_status (aset_id, status, waktu) VALUES (?, 'online', strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'))")
            .bind(aset_id)
            .bind(kini)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// POST /api/agent/lapor
pub async fn lapor(State(db): State<SqlitePool>, headers: HeaderMap, body: Bytes) -> Response {
    let token = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = token else {
        return galat_api(StatusCode::UNAUTHORIZED, "Token tidak berlaku");
    };
    let l: Laporan = match serde_json::from_slice(&body) {
        Ok(l) => l,
        Err(_) => return galat_api(StatusCode::BAD_REQUEST, "Isi JSON tidak sesuai format"),
    };
    if let Err(e) = l.periksa() {
        return galat_api(StatusCode::BAD_REQUEST, e);
    }
    match terima(&db, token, &l, auth::ip(&headers).as_deref(), sekarang()).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => galat_api(StatusCode::UNAUTHORIZED, "Token tidak berlaku"),
        Err(e) => gagal_api(e),
    }
}

// ---------- Tugas berkala: tandai offline (BR-01, BR-14) ----------

/// Waktu server menyala atau selesai restore. 10 menit sejak itu tidak ada agent yang ditandai offline.
static MENYALA: AtomicI64 = AtomicI64::new(0);

pub fn mulai_masa_tenang() {
    MENYALA.store(sekarang(), Ordering::Relaxed);
}

/// Dipanggil setiap 60 detik.
pub async fn periksa_status(db: &SqlitePool) -> sqlx::Result<()> {
    tandai_offline(db, sekarang(), MENYALA.load(Ordering::Relaxed)).await
}

async fn tandai_offline(db: &SqlitePool, kini: i64, menyala: i64) -> sqlx::Result<()> {
    if kini - menyala <= 600 {
        return Ok(());
    }
    let batas = kini - env_angka("BATAS_TIDAK_MELAPOR_MENIT", 5) * 60;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    // riwayat dicatat dengan waktu laporan terakhir, bukan waktu pemeriksaan (AC-06.2)
    sqlx::query(
        "INSERT INTO riwayat_status (aset_id, status, waktu)
         SELECT aset_id, 'offline', terakhir_melapor FROM agent
         WHERE aktif = 1 AND status_koneksi = 'online' AND unixepoch(terakhir_melapor) < ?",
    )
    .bind(batas)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE agent SET status_koneksi = 'offline' WHERE aktif = 1 AND status_koneksi = 'online' AND unixepoch(terakhir_melapor) < ?")
        .bind(batas)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

// ---------- Cabut token ----------

async fn cabut_agent(db: &SqlitePool, pelaku: &Sesi, aset_id: i64) -> Result<(), Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let klien_id: Option<i64> = sqlx::query_scalar("SELECT klien_id FROM aset WHERE id = ?").bind(aset_id).fetch_optional(&mut *tx).await?;
    let klien_id = klien_id.filter(|k| pelaku.boleh_klien(*k)).ok_or(Gagal::TidakAda)?;
    if cabut_token(&mut *tx, aset_id).await? {
        let a = Audit {
            pengguna_id: Some(pelaku.pengguna_id),
            aksi: "agent.cabut",
            objek_tipe: Some("aset"),
            objek_id: Some(aset_id),
            klien_id: Some(klien_id),
            ip: pelaku.ip.as_deref(),
            ..Default::default()
        };
        audit::catat(&mut *tx, a).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// POST /aset/{id}/cabut
pub async fn cabut(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.cek_csrf(&f.csrf) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match cabut_agent(&db, &sesi, id).await {
        Ok(()) => Redirect::to(&format!("/aset/{id}?tersimpan=cabut")).into_response(),
        Err(Gagal::Db(e)) => gagal_server(e),
        Err(_) => tak_ada(),
    }
}

// ---------- Panel Agent dan Kondisi PC di detail aset (FR-14) ----------

#[derive(sqlx::FromRow)]
struct Baris {
    hostname: String,
    os: String,
    ip_lokal: Option<String>,
    ip_publik: Option<String>,
    uptime_detik: Option<i64>,
    cpu_persen: Option<i64>,
    ram_persen: Option<i64>,
    ram_total_mb: Option<i64>,
    drive: Option<String>,
    disk: Option<String>,
    versi_agent: String,
    didaftarkan: String,
}

pub struct PanelDrive {
    pub huruf: char,
    pub total_gb: i64,
    pub sisa: i64,
    pub terpakai: i64,
    pub warn: bool,
}

pub struct PanelDisk {
    pub judul: &'static str,
    pub model: String,
    pub teks: String,
    pub warn: bool,
}

pub struct Panel {
    pub hostname: String,
    pub windows: String,
    pub ip_lokal: Option<String>,
    pub ip_publik: Option<String>,
    pub uptime: Option<String>,
    pub cpu: Option<i64>,
    pub ram: Option<(i64, String)>,
    pub drive: Vec<PanelDrive>,
    pub disk: Vec<PanelDisk>,
    pub versi: String,
    /// di zona cabang, tanpa nama zona
    pub didaftarkan: String,
}

/// 273600 → "3 hari 4 jam"
fn lama(detik: i64) -> String {
    let (hari, jam, menit) = (detik / 86_400, detik / 3600 % 24, detik / 60 % 60);
    match (hari, jam) {
        (0, 0) => format!("{menit} menit"),
        (0, _) => format!("{jam} jam {menit} menit"),
        _ => format!("{hari} hari {jam} jam"),
    }
}

fn teks_disk(d: &Disk) -> String {
    let mut s = match d.kesehatan {
        Kesehatan::Sehat => "Sehat",
        Kesehatan::Peringatan => "Windows memprediksi kerusakan",
        Kesehatan::Rusak => "Rusak",
        Kesehatan::TidakDiketahui => "Tidak diketahui",
    }
    .to_owned();
    s += &d.suhu_c.map_or(", suhu –".into(), |c| format!(", {c}°C"));
    if let Some(a) = d.aus_persen {
        s += &format!(", aus {a}%");
    }
    s
}

/// Agent aktif aset ini; None jika tidak dipantau.
pub async fn panel(db: &SqlitePool, aset_id: i64, offset: i64) -> sqlx::Result<Option<Panel>> {
    let b: Option<Baris> = sqlx::query_as(
        "SELECT hostname, os, ip_lokal, ip_publik, uptime_detik, cpu_persen, ram_persen, ram_total_mb, drive, disk, versi_agent,
                strftime('%Y-%m-%dT%H:%M', didaftarkan_at, ?2 || ' minutes') AS didaftarkan
         FROM agent WHERE aset_id = ?1 AND aktif = 1",
    )
    .bind(aset_id)
    .bind(offset)
    .fetch_optional(db)
    .await?;
    let Some(b) = b else { return Ok(None) };
    let batas = Batas::baca();
    let drive = dari_json::<Drive>(b.drive.as_deref())
        .into_iter()
        .map(|d| PanelDrive { huruf: d.huruf, total_gb: d.total_gb, sisa: d.sisa_persen, terpakai: 100 - d.sisa_persen, warn: d.sisa_persen < batas.sisa })
        .collect();
    let disk = dari_json::<Disk>(b.disk.as_deref())
        .into_iter()
        .map(|d| PanelDisk {
            judul: match d.jenis {
                JenisDisk::Ssd => "Disk SSD",
                JenisDisk::Hdd => "Disk HDD",
                JenisDisk::Lain => "Disk",
            },
            teks: teks_disk(&d),
            warn: !alasan(&[], std::slice::from_ref(&d), &batas).is_empty(),
            model: d.model,
        })
        .collect();
    Ok(Some(Panel {
        windows: b.os.strip_prefix("Windows ").unwrap_or(&b.os).to_owned(),
        hostname: b.hostname,
        ip_lokal: b.ip_lokal.filter(|s| !s.is_empty()),
        ip_publik: b.ip_publik,
        uptime: b.uptime_detik.map(lama),
        cpu: b.cpu_persen,
        // 16200 MB (sebagian dipakai hardware) tetap ditulis 16 GB
        ram: b.ram_persen.map(|p| (p, b.ram_total_mb.map(|m| format!(" dari {} GB", (m + 512) / 1024)).unwrap_or_default())),
        drive,
        disk,
        versi: b.versi_agent,
        didaftarkan: tanggal_jam(&b.didaftarkan),
    }))
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{Uji, data, pengguna_it, siapkan};

    async fn kode(u: &Uji, cabang: i64) -> String {
        sqlx::query_scalar("SELECT kode_pendaftaran FROM cabang WHERE id = ?").bind(cabang).fetch_one(&u.db).await.unwrap()
    }

    fn daftar(kode: &str, hostname: &str, seri: &str) -> Pendaftaran {
        Pendaftaran { kode: kode.into(), hostname: hostname.into(), nomor_seri: Some(seri.into()), os: "Windows 11 Pro 23H2".into(), versi_agent: "1.0.0".into(), token_lama: None }
    }

    async fn token(u: &Uji, p: &Pendaftaran) -> String {
        match coba_daftar(&u.db, p, Some("1.1.1.1")).await.unwrap() {
            HasilDaftar::Token(t) => t,
            x => panic!("{x:?}"),
        }
    }

    fn laporan(tambahan: serde_json::Value) -> Laporan {
        let mut j = json!({
            "hostname": "PC-01", "nomor_seri": "5CG1234XYZ", "os": "Windows 11 Pro 23H2", "ip_lokal": ["192.168.1.23"],
            "uptime_detik": 273600, "versi_agent": "1.0.0", "cpu_persen": 37, "ram_persen": 81, "ram_total_mb": 16384,
            "drive": [{"huruf": "C", "total_gb": 476, "sisa_persen": 42}],
            "disk": [{"model": "Samsung SSD 870 EVO", "jenis": "ssd", "kesehatan": "sehat", "suhu_c": 38, "aus_persen": 12}]
        });
        for (k, v) in tambahan.as_object().unwrap() {
            j[k] = v.clone();
        }
        serde_json::from_value(j).unwrap()
    }

    async fn status(u: &Uji) -> (String, Option<String>) {
        sqlx::query_as("SELECT status_koneksi, terakhir_melapor FROM agent WHERE aktif = 1").fetch_one(&u.db).await.unwrap()
    }

    async fn riwayat(u: &Uji) -> Vec<(String, String)> {
        sqlx::query_as("SELECT status, waktu FROM riwayat_status ORDER BY id").fetch_all(&u.db).await.unwrap()
    }

    const JAM_10: i64 = 1_797_562_800; // 2026-12-18T03:00:00Z = 10:00 WIB

    #[tokio::test]
    async fn pendaftaran() {
        let u = siapkan().await;
        let medan = kode(&u, u.medan).await;
        let laptop = crate::aset::simpan(&u.db, &u.admin, None, &crate::aset::Data { nomor_seri: "5CG1234XYZ".into(), ..data("LAPTOP-FIN-03", u.binjai) }).await.unwrap();
        // AC-05.1: nomor seri cocok (huruf/spasi diabaikan), walau cabangnya lain di klien yang sama
        token(&u, &daftar(&medan, "FIN03", " 5cg1234xyz ")).await;
        let a: (i64, String) = sqlx::query_as("SELECT aset_id, (SELECT nama FROM aset) FROM agent").fetch_one(&u.db).await.unwrap();
        assert_eq!(a, (laptop, "LAPTOP-FIN-03".into()));
        // AC-05.3: daftar ulang mencabut token lama
        token(&u, &daftar(&medan, "FIN03", "5CG1234XYZ")).await;
        let n: (i64, i64) = sqlx::query_as("SELECT count(*), sum(aktif) FROM agent WHERE aset_id = ?").bind(laptop).fetch_one(&u.db).await.unwrap();
        assert_eq!(n, (2, 1));
        // AC-05.2: nomor seri sampah → aset baru, dua PC tidak saling menimpa
        token(&u, &daftar(&medan, "KASIR-01", "To be filled by O.E.M.")).await;
        token(&u, &daftar(&medan, "KASIR-02", "to be filled by o.e.m.")).await;
        type Aset = (String, String, i64, bool, Option<String>);
        let baru: Vec<Aset> =
            sqlx::query_as("SELECT nama, jenis, cabang_id, perlu_dilengkapi = 1, nomor_seri FROM aset WHERE id > ? ORDER BY id").bind(laptop).fetch_all(&u.db).await.unwrap();
        assert_eq!(baru, [("KASIR-01".into(), "pc".into(), u.medan, true, None), ("KASIR-02".into(), "pc".into(), u.medan, true, None)]);
        // klien lain dengan nomor seri sama: aset terpisah
        token(&u, &daftar(&kode(&u, u.denpasar).await, "PC-DPS", "5CG1234XYZ")).await;
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM aset WHERE nomor_seri = '5CG1234XYZ'").fetch_one(&u.db).await.unwrap();
        assert_eq!(n, 2);
        let audit: (i64, i64) = sqlx::query_as("SELECT count(*), sum(instr(detail, 'token\":')) FROM audit_log WHERE aksi = 'agent.daftar'").fetch_one(&u.db).await.unwrap();
        assert_eq!(audit, (5, 0));
        // aset yang dipensiunkan tidak dihidupkan diam-diam
        sqlx::query("UPDATE aset SET status = 'dipensiunkan' WHERE id = ?").bind(laptop).execute(&u.db).await.unwrap();
        assert_eq!(coba_daftar(&u.db, &daftar(&medan, "FIN03", "5CG1234XYZ"), None).await.unwrap(), HasilDaftar::AsetPensiun);
        // cabang nonaktif: kodenya tidak berlaku
        sqlx::query("UPDATE cabang SET aktif = 0 WHERE id = ?").bind(u.medan).execute(&u.db).await.unwrap();
        assert_eq!(coba_daftar(&u.db, &daftar(&medan, "PC-03", ""), None).await.unwrap(), HasilDaftar::KodeSalah);
    }

    #[tokio::test]
    async fn pasang_ulang_tanpa_nomor_seri() {
        // AC-05.5: token lama menunjukkan PC yang sama
        let u = siapkan().await;
        let medan = kode(&u, u.medan).await;
        let pc = |kode: &str, seri: &str, lama: &str| Pendaftaran { token_lama: Some(lama.into()), ..daftar(kode, "KASIR-01", seri) };
        let aset = async || -> Vec<(i64, i64)> {
            sqlx::query_as("SELECT aset_id, sum(aktif) FROM agent GROUP BY aset_id ORDER BY aset_id").fetch_all(&u.db).await.unwrap()
        };
        let t1 = token(&u, &daftar(&medan, "KASIR-01", "Default string")).await;
        let t2 = token(&u, &pc(&medan, "Default string", &t1)).await;
        assert_eq!(aset().await, [(1, 1)]);
        assert!(!terima(&u.db, &t1, &laporan(json!({})), None, JAM_10).await.unwrap());
        // token sudah dicabut dari halaman aset: tetap PC yang sama
        cabut_agent(&u.db, &u.admin, 1).await.unwrap();
        let t3 = token(&u, &pc(&medan, "", &t2)).await;
        assert_eq!(aset().await, [(1, 1)]);
        // token ngawur, nomor seri asli, dan klien lain tidak menautkan ke aset itu
        token(&u, &pc(&medan, "", "ngawur")).await;
        token(&u, &pc(&medan, "SN-ASLI", &t3)).await;
        token(&u, &pc(&kode(&u, u.denpasar).await, "", &t3)).await;
        assert_eq!(aset().await, [(1, 1), (2, 1), (3, 1), (4, 1)]);
        // aset dipensiunkan tidak dihidupkan diam-diam
        sqlx::query("UPDATE aset SET status = 'dipensiunkan' WHERE id = 1").execute(&u.db).await.unwrap();
        assert_eq!(coba_daftar(&u.db, &pc(&medan, "", &t3), None).await.unwrap(), HasilDaftar::AsetPensiun);
    }

    #[tokio::test]
    async fn batas_percobaan_daftar() {
        // AC-05.4
        let u = siapkan().await;
        for _ in 0..10 {
            assert_eq!(coba_daftar(&u.db, &daftar("SALAHSALAH22", "PC", ""), Some("9.9.9.9")).await.unwrap(), HasilDaftar::KodeSalah);
        }
        let benar = daftar(&kode(&u, u.medan).await, "PC", "");
        assert_eq!(coba_daftar(&u.db, &benar, Some("9.9.9.9")).await.unwrap(), HasilDaftar::Dibatasi);
        assert!(matches!(coba_daftar(&u.db, &benar, Some("8.8.8.8")).await.unwrap(), HasilDaftar::Token(_)));
    }

    #[tokio::test]
    async fn online_dan_offline() {
        let u = siapkan().await;
        let t = token(&u, &daftar(&kode(&u, u.medan).await, "PC-01", "5CG1234XYZ")).await;
        assert_eq!(status(&u).await, ("offline".into(), None));
        // AC-06.1
        assert!(terima(&u.db, &t, &laporan(json!({})), None, JAM_10).await.unwrap());
        assert_eq!(status(&u).await, ("online".into(), Some("2026-12-18T03:00:00Z".into())));
        // masih dalam 5 menit
        tandai_offline(&u.db, JAM_10 + 300, 0).await.unwrap();
        assert_eq!(status(&u).await.0, "online");
        // AC-06.4: server baru menyala 10 menit lalu → belum ditandai
        tandai_offline(&u.db, JAM_10 + 1800 + 600, JAM_10 + 1800).await.unwrap();
        assert_eq!(status(&u).await.0, "online");
        // AC-06.2: offline dicatat dengan waktu laporan terakhir, sekali saja
        tandai_offline(&u.db, JAM_10 + 330, 0).await.unwrap();
        tandai_offline(&u.db, JAM_10 + 390, 0).await.unwrap();
        assert_eq!(status(&u).await.0, "offline");
        assert_eq!(riwayat(&u).await, [("online".into(), "2026-12-18T03:00:00Z".into()), ("offline".into(), "2026-12-18T03:00:00Z".into())]);

        // AC-06.3: token dicabut → ditolak, tidak ada yang berubah
        let (aset, klien): (i64, i64) = sqlx::query_as("SELECT id, klien_id FROM aset").fetch_one(&u.db).await.unwrap();
        let lain = pengguna_it(&u, 2, "doni", Some(klien + 1)).await;
        assert!(matches!(cabut_agent(&u.db, &lain, aset).await, Err(Gagal::TidakAda)));
        cabut_agent(&u.db, &u.admin, aset).await.unwrap();
        assert!(!terima(&u.db, &t, &laporan(json!({})), None, JAM_10 + 600).await.unwrap());
        assert_eq!(riwayat(&u).await.len(), 2);
    }

    #[test]
    fn isi_laporan() {
        assert!(laporan(json!({})).periksa().is_ok());
        let banyak = vec![json!({"huruf": "C", "total_gb": 1, "sisa_persen": 1}); 27];
        // AC-06.5
        for salah in [
            json!({"cpu_persen": 250}),
            json!({ "drive": banyak }),
            json!({"drive": [{"huruf": "1", "total_gb": 1, "sisa_persen": 1}]}),
            json!({"ram_total_mb": 0}),
            json!({"hostname": ""}),
            json!({"disk": [{"model": "", "jenis": "ssd", "kesehatan": "sehat", "suhu_c": null, "aus_persen": null}]}),
        ] {
            assert!(laporan(salah.clone()).periksa().is_err(), "harusnya ditolak: {salah}");
        }
    }

    #[test]
    fn perlu_dicek() {
        let b = Batas { sisa: 10, suhu: 60, aus: 90 };
        let cek = |t: serde_json::Value| {
            let l = laporan(t);
            alasan(&l.drive, &l.disk, &b)
        };
        let disk = |kesehatan: &str, suhu: Option<i64>, aus: Option<i64>| json!({"disk": [{"model": "WDC", "jenis": "hdd", "kesehatan": kesehatan, "suhu_c": suhu, "aus_persen": aus}]});
        let drive = |sisa: i64| json!({"drive": [{"huruf": "D", "total_gb": 900, "sisa_persen": sisa}]});
        assert!(cek(json!({"cpu_persen": 100, "ram_persen": 98})).is_empty()); // AC-14.7
        assert_eq!(cek(disk("peringatan", None, None)), ["Disk WDC: Windows memprediksi kerusakan"]); // AC-14.4
        assert!(cek(disk("tidak_diketahui", None, None)).is_empty()); // AC-14.3
        assert_eq!((cek(drive(9)), cek(drive(10)).len()), (vec!["Drive D: sisa 9%".to_owned()], 0)); // AC-14.5
        assert_eq!((cek(disk("sehat", Some(60), None)), cek(disk("sehat", Some(59), None)).len()), (vec!["Disk WDC: 60°C".to_owned()], 0)); // AC-14.6
        assert_eq!(cek(disk("sehat", None, Some(93))), ["Disk WDC: aus 93%"]);
    }

    #[tokio::test]
    async fn panel_kondisi() {
        let u = siapkan().await;
        let t = token(&u, &daftar(&kode(&u, u.medan).await, "PC-01", "")).await;
        let raid = json!({"disk": [
            {"model": "Samsung SSD 870 EVO", "jenis": "ssd", "kesehatan": "sehat", "suhu_c": 38, "aus_persen": 12},
            {"model": "DELL PERC", "jenis": "lain", "kesehatan": "tidak_diketahui", "suhu_c": null, "aus_persen": null}
        ]});
        terima(&u.db, &t, &laporan(raid), Some("103.1.1.1"), JAM_10).await.unwrap();
        let p = panel(&u.db, 1, 420).await.unwrap().unwrap();
        // AC-14.1
        assert_eq!((p.cpu, p.ram), (Some(37), Some((81, " dari 16 GB".into()))));
        assert_eq!((p.drive[0].huruf, p.drive[0].sisa, p.drive[0].total_gb, p.drive[0].warn), ('C', 42, 476, false));
        // AC-14.2, AC-14.3
        assert_eq!(p.disk.iter().map(|d| d.teks.as_str()).collect::<Vec<_>>(), ["Sehat, 38°C, aus 12%", "Tidak diketahui, suhu –"]);
        assert_eq!((p.windows.as_str(), p.uptime.as_deref(), p.ip_lokal.as_deref()), ("11 Pro 23H2", Some("3 hari 4 jam"), Some("192.168.1.23")));
        let dicek: bool = sqlx::query_scalar("SELECT perlu_dicek = 1 FROM agent").fetch_one(&u.db).await.unwrap();
        assert!(!dicek);
    }
}
