//! FR-05, FR-06, FR-14, FR-15, FR-19: API agent, status koneksi, kondisi dan spesifikasi PC, penjaga cabang, dan cabut token.
//! Format JSON-nya ada di crate `shared`, dipakai bersama program agent.

use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicI64, Ordering};

use axum::{
    Form, Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use pantauit_shared::{Disk, Drive, Galat, HasilCek, JenisDisk, Kesehatan, Laporan, MAKS_CEK, Pendaftaran, Spek, Terdaftar, Tugas, bersihkan_seri};
use serde_json::{Map, json};
use sqlx::{SqliteConnection, SqliteExecutor, SqlitePool};

use crate::aset::{sekarang, tanggal, tanggal_jam};
use crate::audit::{self, Audit};
use crate::auth::{self, FormCsrf, Sesi};
use crate::env_angka;
use crate::{jaringan, komponen};
use crate::web::{Gagal, gagal_server, id_url, tak_ada};

fn galat_api(status: StatusCode, pesan: &str) -> Response {
    (status, Json(Galat { error: pesan.into() })).into_response()
}

fn gagal_api(e: sqlx::Error) -> Response {
    tracing::error!("API agent: {e}");
    galat_api(StatusCode::INTERNAL_SERVER_ERROR, "Terjadi kesalahan di server")
}

/// Android menidurkan aplikasi saat layar mati, jadi agent-nya melapor tiap 5 menit dan boleh terlambat lebih lama.
const KELONGGARAN_ANDROID: i64 = 15 * 60;

/// BR-01: berapa detik tanpa laporan (atau tanpa hasil cek dari penjaga, BR-23) sebelum datanya dianggap basi.
pub fn batas_lapor() -> i64 {
    env_angka("BATAS_TIDAK_MELAPOR_MENIT", 5) * 60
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
            let hp = p.os.starts_with("Android"); // biasa dimatikan kapan saja, jadi tidak ikut jadwal cabang (FR-23)
            sqlx::query("INSERT INTO aset (klien_id, cabang_id, nama, jenis, nomor_seri, ikut_cabang, perlu_dilengkapi) VALUES (?, ?, ?, ?, ?, ?, 1)")
                .bind(klien_id)
                .bind(cabang_id)
                .bind(&p.hostname)
                .bind(if hp { "hp" } else { "pc" })
                .bind(&seri)
                .bind(!hp)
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
            galat_api(StatusCode::CONFLICT, "Aset PC ini sudah dipensiunkan. Aktifkan dulu di Arunika Netra.")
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
            Kesehatan::Peringatan => hasil.push(format!("Disk {}: diprediksi akan rusak", d.model)),
            Kesehatan::Rusak => hasil.push(format!("Disk {}: rusak", d.model)),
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
        hasil.push(format!("{} sisa {}%", nama_drive(&d.huruf), d.sisa_persen));
    }
    hasil
}

/// "C" → "Drive C:"; "/home" apa adanya
fn nama_drive(huruf: &str) -> String {
    if huruf.len() == 1 && huruf != "/" { format!("Drive {huruf}:") } else { huruf.to_owned() }
}

fn dari_json<T: serde::de::DeserializeOwned>(s: Option<&str>) -> Vec<T> {
    s.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

/// Alasan Perlu dicek per aset, untuk notifikasi (FR-24).
pub async fn semua_alasan(db: &SqlitePool) -> sqlx::Result<HashMap<i64, Vec<String>>> {
    let rows: Vec<(i64, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT aset_id, drive, disk FROM agent WHERE aktif = 1 AND perlu_dicek = 1").fetch_all(db).await?;
    let b = Batas::baca();
    Ok(rows.into_iter().map(|(id, drive, disk)| (id, alasan(&dari_json(drive.as_deref()), &dari_json(disk.as_deref()), &b))).collect())
}

#[derive(Debug, PartialEq)]
enum Terima {
    Tersimpan,
    /// dari penjaga cabang (FR-19): balasannya berisi tugas
    Penjaga(Tugas),
    /// token tidak dikenal atau sudah dicabut
    TokenMati,
}

/// Simpan laporan. `kini` = jam server (EC-06), dalam detik unix.
async fn terima(db: &SqlitePool, token: &str, l: &Laporan, ip: Option<&str>, kini: i64) -> sqlx::Result<Terima> {
    let ip_lokal = l.ip_lokal.iter().map(IpAddr::to_string).collect::<Vec<_>>().join(", ");
    let perlu_dicek = !alasan(&l.drive, &l.disk, &Batas::baca()).is_empty();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let agent: Option<(i64, i64, bool, Option<i64>)> =
        sqlx::query_as("SELECT id, aset_id, status_koneksi = 'online', unixepoch(terakhir_melapor) FROM agent WHERE token_hash = ? AND aktif = 1")
            .bind(auth::hash_token(token))
            .fetch_optional(&mut *tx)
            .await?;
    let Some((id, aset_id, online, sebelumnya)) = agent else { return Ok(Terima::TokenMati) };
    sqlx::query(
        "UPDATE agent SET hostname = ?, nomor_seri_lapor = ?, os = ?, ip_lokal = ?, ip_publik = ?, uptime_detik = ?,
                cpu_persen = ?, ram_persen = ?, ram_total_mb = ?, drive = ?, disk = ?, perlu_dicek = ?, versi_agent = ?,
                spek = coalesce(?, spek), status_koneksi = 'online', terakhir_melapor = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch')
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
    .bind(l.spek.as_ref().map(|s| json!(s).to_string()))
    .bind(kini)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if let Some(s) = &l.spek {
        isi_aset(&mut tx, aset_id, s, ip).await?;
    }
    komponen::samakan(&mut tx, aset_id, l, ip, kini).await?;
    if !online {
        sqlx::query("INSERT INTO riwayat_status (aset_id, status, waktu) VALUES (?, 'online', strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'))")
            .bind(aset_id)
            .bind(kini)
            .execute(&mut *tx)
            .await?;
    }
    let cabang: Option<i64> =
        sqlx::query_scalar("SELECT cabang_id FROM aset WHERE id = ? AND penjaga = 1 AND status <> 'dipensiunkan'").bind(aset_id).fetch_optional(&mut *tx).await?;
    let hasil = match cabang {
        Some(cabang_id) => {
            // alamat yang pindah diikuti dulu, supaya cek berikutnya sudah ke alamat baru
            if let Some(p) = &l.pindai {
                jaringan::simpan_temuan(&mut tx, cabang_id, p, kini, ip).await?;
            }
            let cek = jaga_cabang(&mut tx, cabang_id, &l.cek, kini).await?;
            let mut pindai = false;
            // hanya agent yang mengukur internet yang bisa mencari perangkat
            if let Some(i) = &l.internet {
                jaringan::simpan_ukuran(&mut tx, cabang_id, i, sebelumnya, kini).await?;
                pindai = jaringan::perlu_pindai(&mut tx, cabang_id, kini).await?;
            }
            Terima::Penjaga(Tugas { cek, pindai })
        }
        None => Terima::Tersimpan,
    };
    tx.commit().await?;
    Ok(hasil)
}

/// FR-15, FR-18: merek, model, dan ID RustDesk aset yang masih kosong diisi dari spesifikasi. Isian manual tidak pernah ditimpa.
async fn isi_aset(tx: &mut SqliteConnection, aset_id: i64, s: &Spek, ip: Option<&str>) -> sqlx::Result<()> {
    let (merek, model, rustdesk, klien_id): (Option<String>, Option<String>, Option<String>, i64) =
        sqlx::query_as("SELECT merek, model, rustdesk_id, klien_id FROM aset WHERE id = ?").bind(aset_id).fetch_one(&mut *tx).await?;
    let merek_baru = merek.clone().or_else(|| s.pabrikan.as_deref().map(|p| p.chars().take(50).collect()));
    let model_baru = model.clone().or_else(|| s.model.clone());
    let rustdesk_baru = rustdesk.clone().or_else(|| s.rustdesk.clone());
    let mut detail = Map::new();
    audit::beda(&mut detail, "merek", &merek, &merek_baru);
    audit::beda(&mut detail, "model", &model, &model_baru);
    audit::beda(&mut detail, "rustdesk_id", &rustdesk, &rustdesk_baru);
    if detail.is_empty() {
        return Ok(());
    }
    // versi naik supaya form yang sedang dibuka tidak diam-diam mengosongkannya lagi (EC-12)
    sqlx::query("UPDATE aset SET merek = ?, model = ?, rustdesk_id = ?, versi = versi + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(&merek_baru)
        .bind(&model_baru)
        .bind(&rustdesk_baru)
        .bind(aset_id)
        .execute(&mut *tx)
        .await?;
    let a = Audit { aksi: "agent.isi_aset", objek_tipe: Some("aset"), objek_id: Some(aset_id), klien_id: Some(klien_id), detail: Some(detail.into()), ip, ..Default::default() };
    audit::catat(&mut *tx, a).await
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
        Ok(Terima::Tersimpan) => StatusCode::NO_CONTENT.into_response(),
        Ok(Terima::Penjaga(t)) => Json(t).into_response(),
        Ok(Terima::TokenMati) => galat_api(StatusCode::UNAUTHORIZED, "Token tidak berlaku"),
        Err(e) => gagal_api(e),
    }
}

// ---------- FR-19: penjaga cabang ----------

/// Cek berturut-turut yang tidak dijawab sebelum perangkat dianggap mati, sekitar 3 menit. Satu ping yang hilang, atau
/// penjaga yang jaringannya belum siap setelah bangun dari sleep, tidak membuat semuanya merah.
const CEK_GAGAL_MAKS: i64 = 3;

#[derive(sqlx::FromRow)]
struct Perangkat {
    id: i64,
    alamat_ip: String,
    cek_status: Option<String>,
    dicek: Option<i64>,
    menjawab: Option<i64>,
    cek_gagal: i64,
}

/// Catat hasil cek dari penjaga cabang ini, lalu susun alamat untuk cek berikutnya.
/// Hanya menyentuh perangkat di cabang itu sendiri (BR-23); hasil untuk alamat lain diabaikan.
async fn jaga_cabang(tx: &mut SqliteConnection, cabang_id: i64, hasil: &HasilCek, kini: i64) -> sqlx::Result<Vec<Ipv4Addr>> {
    let perangkat: Vec<Perangkat> = sqlx::query_as(
        "SELECT p.id, p.alamat_ip, p.cek_status, unixepoch(p.dicek_at) AS dicek, unixepoch(p.menjawab_at) AS menjawab, p.cek_gagal
         FROM aset p WHERE p.cabang_id = ? AND p.alamat_ip IS NOT NULL AND p.status <> 'dipensiunkan'
           AND NOT EXISTS (SELECT 1 FROM agent WHERE aset_id = p.id AND aktif = 1)
         ORDER BY p.id",
    )
    .bind(cabang_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut cek: BTreeSet<Ipv4Addr> = BTreeSet::new();
    for p in &perangkat {
        let Ok(ip) = p.alamat_ip.parse() else { continue };
        cek.insert(ip);
        let hidup = hasil.hidup.contains(&ip);
        if !hidup && !hasil.mati.contains(&ip) {
            continue;
        }
        let gagal = match p.dicek {
            _ if hidup => 0,
            Some(t) if t >= kini - batas_lapor() => p.cek_gagal + 1,
            _ => 1, // cek pertama, atau penjaganya baru kembali: hitungan lama tidak berlaku
        };
        let lama = p.cek_status.as_deref();
        let status = if hidup {
            Some("online")
        } else if gagal >= CEK_GAGAL_MAKS {
            Some("offline")
        } else {
            lama
        };
        sqlx::query(
            "UPDATE aset SET cek_status = ?2, cek_gagal = ?3, dicek_at = strftime('%Y-%m-%dT%H:%M:%SZ', ?4, 'unixepoch'),
                    menjawab_at = iif(?3 = 0, strftime('%Y-%m-%dT%H:%M:%SZ', ?4, 'unixepoch'), menjawab_at)
             WHERE id = ?1",
        )
        .bind(p.id)
        .bind(status)
        .bind(gagal)
        .bind(kini)
        .execute(&mut *tx)
        .await?;
        // seperti agent: mati dicatat dengan waktu terakhir menjawab; yang belum pernah menjawab tidak dicatat
        let waktu = if hidup { Some(kini) } else { p.menjawab };
        if let (Some(waktu), true) = (waktu, status != lama) {
            sqlx::query("INSERT INTO riwayat_status (aset_id, status, waktu) VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'))")
                .bind(p.id)
                .bind(status)
                .bind(waktu)
                .execute(&mut *tx)
                .await?;
        }
    }
    Ok(cek.into_iter().take(MAKS_CEK).collect())
}

/// Penjaga satu cabang, untuk ditampilkan.
#[derive(sqlx::FromRow)]
pub struct Penjaga {
    pub id: i64,
    pub nama: String,
    pub online: bool,
    /// perangkat beralamat IP di cabangnya
    pub jumlah: i64,
}

pub async fn penjaga(db: &SqlitePool, cabang_id: i64) -> sqlx::Result<Option<Penjaga>> {
    sqlx::query_as(
        "SELECT a.id, a.nama, coalesce(g.status_koneksi, '') = 'online' AS online,
                (SELECT count(*) FROM aset p WHERE p.cabang_id = a.cabang_id AND p.alamat_ip IS NOT NULL AND p.status <> 'dipensiunkan') AS jumlah
         FROM aset a LEFT JOIN agent g ON g.aset_id = a.id AND g.aktif = 1
         WHERE a.cabang_id = ? AND a.penjaga = 1 AND a.status <> 'dipensiunkan'",
    )
    .bind(cabang_id)
    .fetch_optional(db)
    .await
}

// ---------- Tugas berkala: tandai offline (BR-01, BR-14) ----------

/// Waktu server menyala atau selesai restore. 10 menit sejak itu tidak ada agent yang ditandai offline.
static MENYALA: AtomicI64 = AtomicI64::new(0);
const MASA_TENANG: i64 = 600;

pub fn mulai_masa_tenang() {
    MENYALA.store(sekarang(), Ordering::Relaxed);
}

/// BR-14: statusnya belum bisa dipercaya selagi agent menyusul melapor.
pub fn masa_tenang() -> bool {
    sekarang() - MENYALA.load(Ordering::Relaxed) <= MASA_TENANG
}

/// Dipanggil setiap 60 detik.
pub async fn periksa_status(db: &SqlitePool) -> sqlx::Result<()> {
    jaringan::tutup_basi(db, sekarang()).await?;
    tandai_offline(db, sekarang(), MENYALA.load(Ordering::Relaxed)).await
}

async fn tandai_offline(db: &SqlitePool, kini: i64, menyala: i64) -> sqlx::Result<()> {
    if kini - menyala <= MASA_TENANG {
        return Ok(());
    }
    let batas = kini - batas_lapor();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    // riwayat dicatat dengan waktu laporan terakhir, bukan waktu pemeriksaan (AC-06.2)
    sqlx::query(
        "INSERT INTO riwayat_status (aset_id, status, waktu)
         SELECT aset_id, 'offline', terakhir_melapor FROM agent
         WHERE aktif = 1 AND status_koneksi = 'online' AND unixepoch(terakhir_melapor) < ? - iif(os LIKE 'Android%', ?, 0)",
    )
    .bind(batas)
    .bind(KELONGGARAN_ANDROID)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE agent SET status_koneksi = 'offline'
         WHERE aktif = 1 AND status_koneksi = 'online' AND unixepoch(terakhir_melapor) < ? - iif(os LIKE 'Android%', ?, 0)",
    )
    .bind(batas)
    .bind(KELONGGARAN_ANDROID)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

// ---------- Cabut token ----------

async fn cabut_agent(db: &SqlitePool, pelaku: &Sesi, aset_id: i64) -> Result<(), Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let aset: Option<(i64, i64)> = sqlx::query_as("SELECT klien_id, cabang_id FROM aset WHERE id = ?").bind(aset_id).fetch_optional(&mut *tx).await?;
    let (klien_id, _) = aset.filter(|a| pelaku.boleh_cabang(a.1)).ok_or(Gagal::TidakAda)?;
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
    spek: Option<String>,
    versi_agent: String,
    didaftarkan: String,
    hari_ini: String,
}

pub struct PanelDrive {
    /// "Drive C:" atau "/home"
    pub nama: String,
    pub total_gb: i64,
    pub sisa: i64,
    pub terpakai: i64,
    pub warn: bool,
}

pub struct PanelDisk {
    pub judul: &'static str,
    pub model: String,
    /// " · 512 GB"; kosong dari agent 1.0.0
    pub ukuran: String,
    pub teks: String,
    pub warn: bool,
}

pub struct Panel {
    /// None jika pengguna tidak boleh melihat data jaringan; IP dan MAC ikut kosong
    pub hostname: Option<String>,
    /// ("Windows", "11 Pro 23H2") atau ("Sistem operasi", "Ubuntu 24.04.1 LTS")
    pub os: (&'static str, String),
    pub ip_lokal: Option<String>,
    pub ip_publik: Option<String>,
    pub uptime: Option<String>,
    pub cpu: Option<i64>,
    pub ram: Option<(i64, String)>,
    pub drive: Vec<PanelDrive>,
    pub disk: Vec<PanelDisk>,
    /// FR-15: baris (judul, isi) panel Spesifikasi; kosong = agent belum mengirimnya
    pub spek: Vec<(&'static str, String)>,
    /// FR-22: tanggal terakhir Windows-nya didukung, dan apakah sudah lewat
    pub dukungan: Option<(String, bool)>,
    pub versi: String,
    /// di zona cabang, tanpa nama zona
    pub didaftarkan: String,
}

/// FR-22: hari terakhir versi Windows ini dapat update keamanan (learn.microsoft.com/lifecycle, dibaca 25 Des 2026).
/// None = bukan Windows, atau versinya belum ada di sini.
// ponytail: tabel di kode. Versi baru Windows 11 keluar setahun sekali, jadi cukup ditambah lewat rilis; sebelum itu versinya tidak ditandai.
pub fn dukungan_windows(os: &str) -> Option<&'static str> {
    /// yang lebih khusus di atas. Nama dari WMI tidak menyebut tahun LTSC, jadi dibaca dari versinya; LTSC 2019 tidak punya versi.
    const PER_NAMA: [(&[&str], &str); 17] = [
        (&["SERVER 2025"], "2034-11-14"),
        (&["SERVER 2022"], "2031-10-14"),
        (&["SERVER 2019"], "2029-01-09"),
        (&["SERVER 2016"], "2027-01-12"),
        (&["SERVER 2012"], "2023-10-10"),
        (&["SERVER 2008"], "2020-01-14"),
        (&["LTSC", "24H2", "IOT"], "2034-10-10"),
        (&["LTSC", "24H2"], "2029-10-09"),
        (&["LTSC", "21H2", "IOT"], "2032-01-13"),
        (&["LTSC", "21H2"], "2027-01-12"),
        (&["LTSC"], "2029-01-09"),
        (&["LTSB"], "2026-10-13"),
        (&["WINDOWS 10 "], "2025-10-14"),
        (&["WINDOWS 8.1 "], "2023-01-10"),
        (&["WINDOWS 8 "], "2016-01-12"),
        (&["WINDOWS 7 "], "2020-01-14"),
        (&["WINDOWS VISTA "], "2017-04-11"),
    ];
    /// Windows 11: versi, Home dan Pro, Enterprise dan Education
    const PER_VERSI: [(&str, &str, &str); 7] = [
        ("21H2", "2023-10-10", "2024-10-08"),
        ("22H2", "2024-10-08", "2025-10-14"),
        ("23H2", "2025-11-11", "2026-11-10"),
        ("24H2", "2026-10-13", "2027-10-12"),
        ("25H2", "2027-10-12", "2028-10-10"),
        ("26H1", "2028-03-14", "2029-03-13"),
        ("26H2", "2028-10-10", "2029-10-09"),
    ];
    let os = os.to_uppercase() + " ";
    if !os.starts_with("WINDOWS ") {
        return None;
    }
    if let Some(p) = PER_NAMA.iter().find(|p| p.0.iter().all(|k| os.contains(k))) {
        return Some(p.1);
    }
    let versi = PER_VERSI.iter().find(|v| os.starts_with("WINDOWS 11 ") && os.contains(v.0))?;
    let perusahaan = os.contains("ENTERPRISE") || os.contains("EDUCATION") && !os.contains("PRO EDUCATION");
    Some(if perusahaan { versi.2 } else { versi.1 })
}

/// 273600 → "3 hari 4 jam"
pub fn lama(detik: i64) -> String {
    let (hari, jam, menit) = (detik / 86_400, detik / 3600 % 24, detik / 60 % 60);
    match (hari, jam) {
        (0, 0) => format!("{menit} menit"),
        (0, _) if menit == 0 => format!("{jam} jam"),
        (0, _) => format!("{jam} jam {menit} menit"),
        (_, 0) => format!("{hari} hari"),
        _ => format!("{hari} hari {jam} jam"),
    }
}

fn teks_disk(d: &Disk) -> String {
    let mut s = match d.kesehatan {
        Kesehatan::Sehat => "Sehat",
        Kesehatan::Peringatan => "Diprediksi akan rusak",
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

pub fn gb(mb: i64) -> String {
    format!("{} GB", (mb + 512) / 1024)
}

/// "4 × 8 GB, 2400 MHz" atau "8 GB + 16 GB"
fn teks_ram(ram: &[pantauit_shared::Ram]) -> String {
    let mut s = match ram {
        [r, sisa @ ..] if sisa.iter().all(|x| x.kapasitas_mb == r.kapasitas_mb) => format!("{} × {}", ram.len(), gb(r.kapasitas_mb)),
        _ => ram.iter().map(|r| gb(r.kapasitas_mb)).collect::<Vec<_>>().join(" + "),
    };
    // keping berbeda kecepatan berjalan di kecepatan yang paling lambat
    if let Some(mhz) = ram.iter().filter_map(|r| r.kecepatan_mhz).min() {
        s += &format!(", {mhz} MHz");
    }
    s
}

/// Baris panel Spesifikasi. Yang tidak diketahui tidak ditampilkan.
fn baris_spek(s: &Spek, os: &(&'static str, String), disk: &[Disk]) -> Vec<(&'static str, String)> {
    let mut b: Vec<(&'static str, Option<String>)> = vec![
        ("Pabrikan", s.pabrikan.clone()),
        ("Model", s.model.clone()),
        ("Motherboard", s.motherboard.clone()),
        ("BIOS", s.bios.clone()),
        (
            "Prosesor",
            s.cpu.as_ref().map(|c| match (s.cpu_core, s.cpu_thread) {
                (Some(core), Some(thread)) => format!("{c} ({core} core, {thread} thread)"),
                _ => c.clone(),
            }),
        ),
        ("RAM", (!s.ram.is_empty()).then(|| format!("{} ({})", gb(s.ram.iter().map(|r| r.kapasitas_mb).sum()), teks_ram(&s.ram)))),
    ];
    b.extend(s.gpu.iter().map(|g| ("GPU", Some(g.clone()))));
    let penyimpanan: Vec<String> = disk
        .iter()
        .filter_map(|d| {
            let jenis = match d.jenis {
                JenisDisk::Ssd => " SSD",
                JenisDisk::Hdd => " HDD",
                JenisDisk::Lain => "",
            };
            Some(format!("{} GB{jenis}", d.total_gb?))
        })
        .collect();
    b.push(("Penyimpanan", (!penyimpanan.is_empty()).then(|| penyimpanan.join(" + "))));
    b.push((os.0, Some(s.os_build.as_ref().map_or(os.1.clone(), |o| format!("{}, {o}", os.1)))));
    b.extend(s.nic.iter().map(|n| ("MAC", Some(format!("{} ({})", n.mac, n.nama)))));
    b.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
}

/// Agent aktif aset ini; None jika tidak dipantau. `jaringan` = boleh melihat hostname, IP, dan MAC (FR-16).
pub async fn panel(db: &SqlitePool, aset_id: i64, offset: i64, jaringan: bool) -> sqlx::Result<Option<Panel>> {
    let b: Option<Baris> = sqlx::query_as(
        "SELECT hostname, os, ip_lokal, ip_publik, uptime_detik, cpu_persen, ram_persen, ram_total_mb, drive, disk, spek, versi_agent,
                strftime('%Y-%m-%dT%H:%M', didaftarkan_at, ?2 || ' minutes') AS didaftarkan, date('now', ?2 || ' minutes') AS hari_ini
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
        .map(|d| PanelDrive { nama: nama_drive(&d.huruf), total_gb: d.total_gb, sisa: d.sisa_persen, terpakai: 100 - d.sisa_persen, warn: d.sisa_persen < batas.sisa })
        .collect();
    let disk_mentah = dari_json::<Disk>(b.disk.as_deref());
    let os = b.os.strip_prefix("Windows ").map_or(("Sistem operasi", b.os.clone()), |w| ("Windows", w.to_owned()));
    let spek = b.spek.as_deref().and_then(|s| serde_json::from_str::<Spek>(s).ok());
    let spek = spek.map(|s| if jaringan { s } else { Spek { nic: Vec::new(), ..s } });
    let spek = spek.map(|s| baris_spek(&s, &os, &disk_mentah)).unwrap_or_default();
    let disk = disk_mentah
        .into_iter()
        .map(|d| PanelDisk {
            judul: match d.jenis {
                JenisDisk::Ssd => "Disk SSD",
                JenisDisk::Hdd => "Disk HDD",
                JenisDisk::Lain => "Disk",
            },
            ukuran: d.total_gb.map(|g| format!(" · {g} GB")).unwrap_or_default(),
            teks: teks_disk(&d),
            warn: !alasan(&[], std::slice::from_ref(&d), &batas).is_empty(),
            model: d.model,
        })
        .collect();
    Ok(Some(Panel {
        os,
        hostname: jaringan.then_some(b.hostname),
        ip_lokal: b.ip_lokal.filter(|s| jaringan && !s.is_empty()),
        ip_publik: b.ip_publik.filter(|_| jaringan),
        uptime: b.uptime_detik.map(lama),
        cpu: b.cpu_persen,
        // 16200 MB (sebagian dipakai hardware) tetap ditulis 16 GB
        ram: b.ram_persen.map(|p| (p, b.ram_total_mb.map(|m| format!(" dari {} GB", (m + 512) / 1024)).unwrap_or_default())),
        drive,
        disk,
        spek,
        dukungan: dukungan_windows(&b.os).map(|t| (tanggal(t), *t < *b.hari_ini)),
        versi: b.versi_agent,
        didaftarkan: tanggal_jam(&b.didaftarkan),
    }))
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{Uji, data, pengguna_it, siapkan};

    #[test]
    fn dukungan_per_versi_windows() {
        for (os, sampai) in [
            ("Windows 11 Pro 24H2", "2026-10-13"),
            ("Windows 11 Home Single Language 25H2", "2027-10-12"),
            ("Windows 11 Pro Education 23H2", "2025-11-11"),
            ("Windows 11 Enterprise 24H2", "2027-10-12"),
            ("Windows 11 Education 26H2", "2029-10-09"),
            ("Windows 11 Enterprise LTSC 2024 24H2", "2029-10-09"),
            ("Windows 10 Pro N 22H2", "2025-10-14"),
            ("Windows 10 Home", "2025-10-14"),
            ("Windows 10 Enterprise LTSC 2021 21H2", "2027-01-12"),
            ("Windows 10 IoT Enterprise LTSC 21H2", "2032-01-13"),
            ("Windows 10 Enterprise LTSC", "2029-01-09"),
            ("Windows 10 Enterprise 2016 LTSB", "2026-10-13"),
            ("Windows 7 Professional SP1", "2020-01-14"),
            ("Windows 8.1 Pro", "2023-01-10"),
            ("Windows Server 2012 R2 Standard", "2023-10-10"),
            ("Windows Server 2022 Datacenter 21H2", "2031-10-14"),
        ] {
            assert_eq!(dukungan_windows(os), Some(sampai), "{os}");
        }
        for os in ["Windows 11 Pro 29H2", "Windows", "Ubuntu 24.04.1 LTS", "Android 14", "macOS 15.1", "FreeBSD 13.3-RELEASE"] {
            assert_eq!(dukungan_windows(os), None, "{os}");
        }
    }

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
        assert_eq!(terima(&u.db, &t1, &laporan(json!({})), None, JAM_10).await.unwrap(), Terima::TokenMati);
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
        assert_eq!(terima(&u.db, &t, &laporan(json!({})), None, JAM_10).await.unwrap(), Terima::Tersimpan);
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
        assert_eq!(terima(&u.db, &t, &laporan(json!({})), None, JAM_10 + 600).await.unwrap(), Terima::TokenMati);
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
            json!({"drive": [{"huruf": "", "total_gb": 1, "sisa_persen": 1}]}),
            json!({"ram_total_mb": 0}),
            json!({"hostname": ""}),
            json!({"disk": [{"model": "", "jenis": "ssd", "kesehatan": "sehat", "suhu_c": null, "aus_persen": null}]}),
            json!({"spek": {"cpu": ""}}),
            json!({"spek": {"ram": [{"kapasitas_mb": 0}]}}),
            json!({"spek": {"gpu": ["a", "b", "c", "d", "e"]}}),
            json!({"spek": {"nic": [{"nama": "Realtek", "mac": ""}]}}),
            json!({"spek": {"rustdesk": "123/../456"}}),
            json!({"cek": {"hidup": vec!["10.0.0.1"; 60], "mati": vec!["10.0.0.2"; 41]}}),
            json!({"internet": {"router": null, "luar": {"kirim": 5, "terima": 6, "ms": 1}}}),
            json!({"internet": {"router": null, "luar": {"kirim": 5, "terima": 0, "ms": 1}}}),
            json!({"internet": {"router": null, "luar": null, "putus": [{"mulai": 10, "selesai": 20, "router": null}]}}),
            json!({"pindai": {"jaringan": "8.8.8.0", "router": null, "alat": []}}),
            json!({"pindai": {"jaringan": "10.0.0.0", "router": null, "alat": [{"ip": "9.9.9.9", "mac": "AA-BB-CC-DD-EE-FF"}]}}),
            json!({"pindai": {"jaringan": "10.0.0.0", "router": null, "alat": [{"ip": "10.0.0.5", "mac": "aa:bb:cc:dd:ee:ff"}]}}),
            json!({"pindai": {"jaringan": "10.0.0.0", "router": null, "alat": [{"ip": "10.0.0.5", "mac": "AA-BB-CC-DD-EE-FF", "nama": ""}]}}),
            json!({"pindai": {"jaringan": "10.0.0.0", "router": null, "alat": vec![json!({"ip": "10.0.0.5", "mac": "AA-BB-CC-DD-EE-FF"}); 255]}}),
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
        assert_eq!(cek(disk("peringatan", None, None)), ["Disk WDC: diprediksi akan rusak"]); // AC-14.4
        assert!(cek(disk("tidak_diketahui", None, None)).is_empty()); // AC-14.3
        assert_eq!((cek(drive(9)), cek(drive(10)).len()), (vec!["Drive D: sisa 9%".to_owned()], 0)); // AC-14.5
        assert_eq!((cek(disk("sehat", Some(60), None)), cek(disk("sehat", Some(59), None)).len()), (vec!["Disk WDC: 60°C".to_owned()], 0)); // AC-14.6
        assert_eq!(cek(disk("sehat", None, Some(93))), ["Disk WDC: aus 93%"]);
    }

    /// FR-17: laporan contoh dari agent Linux dan Android. Yang Linux sekaligus hasil yang diharapkan `agent-unix/tes.sh`.
    #[tokio::test]
    async fn linux_dan_android() {
        let u = siapkan().await;
        let kode = kode(&u, u.medan).await;
        let linux: Laporan = serde_json::from_str(include_str!("../../agent-unix/contoh.json")).unwrap();
        assert_eq!(linux.periksa(), Ok(()));
        for contoh in [include_str!("../../agent-unix/contoh-bsd.json"), include_str!("../../agent-unix/contoh-penjaga.json"), include_str!("../../agent-win7/contoh.json")] {
            assert_eq!(serde_json::from_str::<Laporan>(contoh).unwrap().periksa(), Ok(()));
        }
        let t = token(&u, &Pendaftaran { os: linux.os.clone(), ..daftar(&kode, "srv-web", "SN-LNX") }).await;
        terima(&u.db, &t, &linux, None, JAM_10).await.unwrap();
        let p = panel(&u.db, 1, 420, true).await.unwrap().unwrap();
        assert_eq!(p.drive.iter().map(|d| d.nama.as_str()).collect::<Vec<_>>(), ["/", "/home"]);
        assert_eq!(p.os.0, "Sistem operasi");
        assert_eq!(alasan(&linux.drive, &[], &Batas { sisa: 10, suhu: 60, aus: 90 }), ["/home sisa 5%"]);

        let android: Laporan = serde_json::from_value(json!({
            "hostname": "Galaxy Tab A9", "nomor_seri": "ANDROID-9774D56D682E549C", "os": "Android 14", "ip_lokal": ["192.168.1.40"],
            "uptime_detik": 86400, "versi_agent": "1.0.0", "cpu_persen": null, "ram_persen": 61, "ram_total_mb": 3700,
            "drive": [{"huruf": "Penyimpanan", "total_gb": 50, "sisa_persen": 40}], "disk": [],
            "spek": {"pabrikan": "samsung", "model": "SM-X110", "cpu": "MediaTek MT8781", "cpu_core": 8, "os_build": "API 34, patch 2024-05-01"}
        }))
        .unwrap();
        assert_eq!(android.periksa(), Ok(()));
        let t = token(&u, &Pendaftaran { os: android.os.clone(), ..daftar(&kode, "Galaxy Tab A9", "ANDROID-9774D56D682E549C") }).await;
        terima(&u.db, &t, &android, None, JAM_10).await.unwrap();
        let jenis: Vec<String> = sqlx::query_scalar("SELECT jenis FROM aset ORDER BY id").fetch_all(&u.db).await.unwrap();
        assert_eq!(jenis, ["pc", "hp"]);

        // Android boleh diam 20 menit, komputer 5 menit
        let online = async || -> Vec<bool> { sqlx::query_scalar("SELECT status_koneksi = 'online' FROM agent ORDER BY id").fetch_all(&u.db).await.unwrap() };
        tandai_offline(&u.db, JAM_10 + 20 * 60, 0).await.unwrap();
        assert_eq!(online().await, [false, true]);
        tandai_offline(&u.db, JAM_10 + 20 * 60 + 1, 0).await.unwrap();
        assert_eq!(online().await, [false, false]);
        assert_eq!(riwayat(&u).await.len(), 4);

        // FR-18: ID RustDesk dari agent mengisi yang kosong, isian manual tidak ditimpa
        let id = async || -> Option<String> { sqlx::query_scalar("SELECT rustdesk_id FROM aset WHERE id = 1").fetch_one(&u.db).await.unwrap() };
        assert_eq!(id().await.as_deref(), Some("123456789"));
        sqlx::query("UPDATE aset SET rustdesk_id = 'server-web' WHERE id = 1").execute(&u.db).await.unwrap();
        let mut tx = u.db.begin().await.unwrap();
        isi_aset(&mut tx, 1, &linux.spek.unwrap(), None).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(id().await.as_deref(), Some("server-web"));
    }

    /// FR-19, BR-23
    #[tokio::test]
    async fn penjaga_cabang() {
        use crate::aset::{Data, simpan};
        let u = siapkan().await;
        let alat = async |nama: &str, cabang, ip: &str| {
            let d = Data { jenis: "printer".into(), alamat_ip: ip.into(), ..data(nama, cabang) };
            simpan(&u.db, &u.admin, None, &d).await.unwrap()
        };
        let printer = alat("PRN-MDN", u.medan, "192.168.1.50").await;
        let cctv = alat("CCTV-MDN", u.medan, "192.168.1.51").await;
        let binjai = alat("PRN-BJI", u.binjai, "192.168.1.50").await; // IP sama di cabang lain
        let t = token(&u, &daftar(&kode(&u, u.medan).await, "PC-01", "")).await;
        let pc: i64 = sqlx::query_scalar("SELECT aset_id FROM agent").fetch_one(&u.db).await.unwrap();
        let lapor = async |menit: i64, hidup: &[&str], mati: &[&str]| -> Vec<String> {
            let l = laporan(json!({"cek": {"hidup": hidup, "mati": mati}}));
            let Terima::Penjaga(tugas) = terima(&u.db, &t, &l, None, JAM_10 + menit * 60).await.unwrap() else { return Vec::new() };
            assert!(!tugas.pindai); // agent lama: tidak mengirim ukuran internet, jadi tidak bisa mencari perangkat
            tugas.cek.iter().map(Ipv4Addr::to_string).collect()
        };
        type Hasil = (Option<String>, Option<String>);
        let hasil = async |id: i64| -> Hasil {
            sqlx::query_as("SELECT cek_status, strftime('%H:%M', menjawab_at) FROM aset WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap()
        };
        let mati_jam = |jam: &str| (Some("offline".to_owned()), Some(jam.to_owned()));
        let hidup_jam = |jam: &str| (Some("online".to_owned()), Some(jam.to_owned()));
        let (a, b) = ("192.168.1.50", "192.168.1.51");

        // AC-19.2: bukan penjaga → tidak diberi tugas, dan hasil cek yang dikirimnya diabaikan
        assert!(lapor(0, &[a], &[]).await.is_empty());
        assert_eq!(hasil(printer).await, (None, None));
        sqlx::query("UPDATE aset SET penjaga = 1 WHERE id = ?").bind(pc).execute(&u.db).await.unwrap();
        assert_eq!(lapor(1, &[], &[]).await, [a, b]);

        // AC-19.1: yang menjawab langsung online; yang tidak, baru mati setelah 3 cek berturut-turut
        lapor(2, &[a, "10.0.0.9"], &[b]).await;
        lapor(3, &[a], &[b]).await;
        assert_eq!((hasil(printer).await, hasil(cctv).await), (hidup_jam("03:03"), (None, None)));
        lapor(4, &[a], &[b]).await;
        assert_eq!(hasil(cctv).await, (Some("offline".into()), None));
        assert_eq!(hasil(binjai).await, (None, None)); // AC-19.2: cabang lain tidak tersentuh
        // satu cek gagal lalu menjawab lagi: hitungannya mulai dari nol
        lapor(5, &[b], &[a]).await;
        lapor(6, &[a, b], &[]).await;
        lapor(7, &[b], &[a]).await;
        lapor(8, &[b], &[a]).await;
        assert_eq!(hasil(printer).await, hidup_jam("03:06"));

        // AC-19.4: penjaga hilang 2 jam. Cek pertamanya gagal semua (jaringannya belum siap) → belum ada yang mati
        lapor(128, &[], &[a, b]).await;
        assert_eq!((hasil(printer).await, hasil(cctv).await), (hidup_jam("03:06"), hidup_jam("03:08")));
        lapor(129, &[b], &[a]).await;
        lapor(130, &[b], &[a]).await;
        assert_eq!((hasil(printer).await, hasil(cctv).await), (mati_jam("03:06"), hidup_jam("05:10")));
        // riwayat: mati dicatat dengan waktu terakhir menjawab, yang belum pernah menjawab tidak dicatat
        let riwayat = async |id: i64| -> Vec<String> {
            sqlx::query_scalar("SELECT status || strftime(' %H:%M', waktu) FROM riwayat_status WHERE aset_id = ? ORDER BY id").bind(id).fetch_all(&u.db).await.unwrap()
        };
        assert_eq!(riwayat(printer).await, ["online 03:02", "offline 03:06"]);
        assert_eq!(riwayat(cctv).await, ["online 03:05"]);

        // dipensiunkan atau punya agent sendiri → tidak dicek lagi
        sqlx::query("UPDATE aset SET status = 'dipensiunkan' WHERE id = ?").bind(cctv).execute(&u.db).await.unwrap();
        assert_eq!(lapor(131, &[], &[]).await, [a]);
        sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent) VALUES (?, 'x', 1, 'NAS', 'Linux', '1.1.0')").bind(printer).execute(&u.db).await.unwrap();
        assert!(lapor(132, &[a], &[]).await.is_empty());
        assert_eq!(hasil(printer).await, mati_jam("03:06"));
    }

    /// FR-26, FR-27: penjaga yang mengukur internet diminta mencari perangkat, dan alamat yang pindah langsung dipakai
    #[tokio::test]
    async fn penjaga_mencari_perangkat() {
        let u = siapkan().await;
        let printer = crate::aset::Data { jenis: "printer".into(), alamat_ip: "192.168.1.50".into(), ..data("PRN-01", u.medan) };
        crate::aset::simpan(&u.db, &u.admin, None, &printer).await.unwrap();
        let t = token(&u, &daftar(&kode(&u, u.medan).await, "PC-01", "")).await;
        sqlx::query("UPDATE aset SET penjaga = 1 WHERE nama = 'PC-01'").execute(&u.db).await.unwrap();
        let lapor = async |menit: i64, isi: serde_json::Value| -> (Vec<String>, bool) {
            let l = laporan(isi);
            assert_eq!(l.periksa(), Ok(()));
            match terima(&u.db, &t, &l, None, JAM_10 + menit * 60).await.unwrap() {
                Terima::Penjaga(t) => (t.cek.iter().map(Ipv4Addr::to_string).collect(), t.pindai),
                x => panic!("{x:?}"),
            }
        };
        let internet = json!({"router": {"kirim": 5, "terima": 5, "ms": 1}, "luar": {"kirim": 10, "terima": 10, "ms": 20}, "putus": []});
        let temuan = |ip: &str| json!({"jaringan": "192.168.1.0", "router": "192.168.1.1", "alat": [{"ip": ip, "mac": "AA-BB-CC-00-00-50", "port": [9100]}]});
        let alamat = |ip: &str, pindai| (vec![ip.to_owned()], pindai);
        assert_eq!(lapor(0, json!({})).await, alamat("192.168.1.50", false));
        assert_eq!(lapor(1, json!({"internet": internet})).await, alamat("192.168.1.50", true));
        assert_eq!(lapor(2, json!({"internet": internet, "pindai": temuan("192.168.1.50")})).await, alamat("192.168.1.50", false));
        assert_eq!(lapor(3, json!({"internet": internet, "pindai": temuan("192.168.1.60")})).await, alamat("192.168.1.60", false));
        // balasan ke agent lama tidak boleh berisi isian yang tidak dikenalnya
        assert_eq!(json!(Tugas { cek: vec![Ipv4Addr::new(10, 0, 0, 5)], pindai: false }).to_string(), r#"{"cek":["10.0.0.5"]}"#);
        assert_eq!(json!(Tugas { cek: vec![], pindai: true }).to_string(), r#"{"cek":[],"pindai":true}"#);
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
        let p = panel(&u.db, 1, 420, true).await.unwrap().unwrap();
        // AC-14.1
        assert_eq!((p.cpu, p.ram), (Some(37), Some((81, " dari 16 GB".into()))));
        assert_eq!((p.drive[0].nama.as_str(), p.drive[0].sisa, p.drive[0].total_gb, p.drive[0].warn), ("Drive C:", 42, 476, false));
        // AC-14.2, AC-14.3
        assert_eq!(p.disk.iter().map(|d| d.teks.as_str()).collect::<Vec<_>>(), ["Sehat, 38°C, aus 12%", "Tidak diketahui, suhu –"]);
        assert_eq!((p.os.1.as_str(), p.uptime.as_deref(), p.ip_lokal.as_deref()), ("11 Pro 23H2", Some("3 hari 4 jam"), Some("192.168.1.23")));
        let dicek: bool = sqlx::query_scalar("SELECT perlu_dicek = 1 FROM agent").fetch_one(&u.db).await.unwrap();
        assert!(!dicek);
        // AC-15.3: agent 1.0.0 tidak mengirim spesifikasi
        assert!(p.spek.is_empty() && p.disk[0].ukuran.is_empty());
    }

    #[tokio::test]
    async fn spesifikasi_dan_isi_aset() {
        let u = siapkan().await;
        let t = token(&u, &daftar(&kode(&u, u.medan).await, "PC-01", "")).await;
        let spek = json!({
            "spek": {"pabrikan": "Dell Inc.", "model": "OptiPlex 7090", "cpu": "Intel Core i5-10500", "cpu_core": 6, "cpu_thread": 12,
                     "ram": [{"kapasitas_mb": 8192, "kecepatan_mhz": 3200}, {"kapasitas_mb": 8192, "kecepatan_mhz": 2666}],
                     "gpu": ["Intel UHD Graphics 630"], "os_build": "64-bit, build 22631",
                     "nic": [{"nama": "Intel Ethernet I219-LM", "mac": "AA-BB-CC-DD-EE-FF"}]},
            "disk": [{"model": "Samsung SSD 870 EVO", "jenis": "ssd", "kesehatan": "sehat", "suhu_c": 38, "aus_persen": 12, "total_gb": 500}]
        });
        // AC-15.2: model yang diisi manual tidak ditimpa, merek yang kosong diisi
        sqlx::query("UPDATE aset SET model = 'Manual' WHERE id = 1").execute(&u.db).await.unwrap();
        terima(&u.db, &t, &laporan(spek.clone()), None, JAM_10).await.unwrap();
        let aset: (Option<String>, Option<String>, i64) = sqlx::query_as("SELECT merek, model, versi FROM aset WHERE id = 1").fetch_one(&u.db).await.unwrap();
        assert_eq!(aset, (Some("Dell Inc.".into()), Some("Manual".into()), 2));
        let audit = async || -> Vec<String> {
            sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'agent.isi_aset'").fetch_all(&u.db).await.unwrap()
        };
        assert_eq!(audit().await, [r#"{"merek":[null,"Dell Inc."]}"#]);
        // AC-15.1
        let p = panel(&u.db, 1, 420, true).await.unwrap().unwrap();
        let s = |k: &'static str, v: &str| (k, v.to_owned());
        assert_eq!(
            p.spek,
            [
                s("Pabrikan", "Dell Inc."),
                s("Model", "OptiPlex 7090"),
                s("Prosesor", "Intel Core i5-10500 (6 core, 12 thread)"),
                s("RAM", "16 GB (2 × 8 GB, 2666 MHz)"),
                s("GPU", "Intel UHD Graphics 630"),
                s("Penyimpanan", "500 GB SSD"),
                s("Windows", "11 Pro 23H2, 64-bit, build 22631"),
                s("MAC", "AA-BB-CC-DD-EE-FF (Intel Ethernet I219-LM)"),
            ]
        );
        assert_eq!(p.disk[0].ukuran, " · 500 GB");
        // AC-15.2: laporan berikutnya tidak mengisi lagi; laporan tanpa spesifikasi tidak menghapus yang lama
        terima(&u.db, &t, &laporan(spek), None, JAM_10 + 60).await.unwrap();
        terima(&u.db, &t, &laporan(json!({})), None, JAM_10 + 120).await.unwrap();
        assert_eq!(audit().await.len(), 1);
        assert_eq!(panel(&u.db, 1, 420, true).await.unwrap().unwrap().spek[0], s("Pabrikan", "Dell Inc."));
        // RAM beda ukuran
        let ram = |mb: &[i64]| teks_ram(&mb.iter().map(|m| pantauit_shared::Ram { kapasitas_mb: *m, ..Default::default() }).collect::<Vec<_>>());
        assert_eq!((ram(&[8192, 16384]), ram(&[4096])), ("8 GB + 16 GB".into(), "1 × 4 GB".into()));
    }
}
