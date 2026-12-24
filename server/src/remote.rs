//! FR-20: remote desktop. Browser IT terhubung lewat WebSocket, agent lewat HTTP biasa; server hanya meneruskan.
//! Izin diminta dan diputuskan di PC-nya (agent), bukan di sini, jadi server yang dibobol tidak bisa membuka layar diam-diam.
//! Gambar layar dan ketikan tidak pernah disimpan atau ditulis ke log.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use askama::Template;
use axum::{
    Json,
    body::Bytes,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use pantauit_shared::{AkhirRemote, Masukan, MintaRemote};
use serde_json::json;
use sqlx::SqlitePool;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, interval, sleep_until, timeout, timeout_at};

use crate::agent;
use crate::audit::{self, Audit};
use crate::auth::{self, Sesi};
use crate::web::{gagal_server, halaman, id_url, tak_ada};

/// Satu kiriman gambar. Layar 4K penuh sekitar 2 MB.
pub const BATAS_LAYAR: usize = 16 * 1024 * 1024;

/// Di bawah batas 100 detik milik Cloudflare.
const TAHAN_TUNGGU: Duration = Duration::from_secs(50);
const TAHAN_MASUKAN: Duration = Duration::from_secs(20);
/// Agent selalu menunggu di `tunggu`, jadi permintaan diambil seketika; lebih dari ini berarti agent-nya mati atau lama.
const BATAS_DIAMBIL: Duration = Duration::from_secs(15);
/// Pertanyaan izin di PC tertutup sendiri setelah 60 detik.
const BATAS_IZIN: Duration = Duration::from_secs(80);
/// Selama remote agent meminta masukan terus-menerus; lebih lama dari ini berarti PC-nya hilang.
const BATAS_DIAM: Duration = Duration::from_secs(45);
/// Browser yang tidak menggambar selama ini dianggap sudah pergi (laptop ditutup, HP tidur).
const BATAS_BROWSER: Duration = Duration::from_secs(30);

enum Kabar {
    Diambil,
    Hidup,
    Akhir(AkhirRemote),
}

struct Remote {
    aset_id: i64,
    nama: String,
    diambil: bool,
    kabar: mpsc::Sender<Kabar>,
    /// kapasitas 1: agent menunggu sampai gambar sebelumnya diambil browser, jadi kecepatannya mengikuti jaringan
    layar: mpsc::Sender<Bytes>,
    masukan: Arc<tokio::sync::Mutex<mpsc::Receiver<Masukan>>>,
}

/// Remote yang sedang berjalan, per kunci sesi. Hanya di memori: server yang mati memutus semuanya.
static JALAN: LazyLock<Mutex<HashMap<String, Remote>>> = LazyLock::new(Default::default);
/// ponytail: satu bel untuk semua agent yang menunggu; pisahkan per aset jika agent-nya sudah ribuan.
static BEL: Notify = Notify::const_new();
static BERHENTI: AtomicBool = AtomicBool::new(false);

fn jalan() -> MutexGuard<'static, HashMap<String, Remote>> {
    JALAN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lepaskan agent yang sedang menunggu, supaya service bisa berhenti tanpa menunggu 10 detik.
pub fn berhenti() {
    BERHENTI.store(true, Ordering::SeqCst);
    BEL.notify_waiters();
}

/// Hanya `pantauit-agent.exe` 1.5.0 ke atas. Agent cmd (Windows 7) dan agent OS lain memakai nomor versi sendiri yang lebih rendah
/// atau `os` yang bukan Windows.
pub fn bisa(os: &str, versi: &str) -> bool {
    let v: Vec<u32> = versi.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    os.starts_with("Windows") && v.as_slice() >= [1, 5].as_slice()
}

// ---------- Sisi agent ----------

/// GET /api/agent/remote: menunggu sampai ada yang meminta remote ke PC ini.
pub async fn tunggu(State(db): State<SqlitePool>, headers: HeaderMap) -> Response {
    let aset_id = match agent::aset_dari_token(&db, &headers).await {
        Ok(Some(id)) => id,
        Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(e) => {
            tracing::error!("Remote: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let batas = Instant::now() + TAHAN_TUNGGU;
    loop {
        let mut bel = std::pin::pin!(BEL.notified());
        bel.as_mut().enable(); // sebelum mengecek, supaya permintaan yang masuk di antaranya tidak terlewat
        if BERHENTI.load(Ordering::SeqCst) {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if let Some((sesi, r)) = jalan().iter_mut().find(|(_, r)| r.aset_id == aset_id && !r.diambil) {
            r.diambil = true;
            let _ = r.kabar.try_send(Kabar::Diambil);
            return Json(MintaRemote { sesi: sesi.clone(), nama: r.nama.clone() }).into_response();
        }
        if timeout_at(batas, bel).await.is_err() {
            return StatusCode::NO_CONTENT.into_response();
        }
    }
}

// Tiga alamat di bawah dikenali dari kunci sesinya (256-bit acak), yang hanya diberikan ke agent pemilik token di `tunggu`.

/// POST /api/agent/remote/{sesi}/layar: gambar bagian layar yang berubah. Dibalas setelah ada tempat untuk gambar ini.
pub async fn layar(Path(sesi): Path<String>, isi: Bytes) -> StatusCode {
    let Some(tx) = jalan().get(&sesi).map(|r| r.layar.clone()) else { return StatusCode::GONE };
    if tx.send(isi).await.is_ok() { StatusCode::NO_CONTENT } else { StatusCode::GONE }
}

/// GET /api/agent/remote/{sesi}/masukan: menunggu mouse dan keyboard dari browser.
pub async fn masukan(Path(sesi): Path<String>) -> Response {
    let Some((rx, kabar)) = jalan().get(&sesi).map(|r| (r.masukan.clone(), r.kabar.clone())) else {
        return StatusCode::GONE.into_response();
    };
    let _ = kabar.try_send(Kabar::Hidup);
    let mut banyak = Vec::new();
    match timeout(TAHAN_MASUKAN, async { rx.lock().await.recv_many(&mut banyak, 256).await }).await {
        Ok(0) => StatusCode::GONE.into_response(),
        Ok(_) => Json(banyak).into_response(),
        Err(_) => StatusCode::NO_CONTENT.into_response(),
    }
}

/// POST /api/agent/remote/{sesi}/akhir
pub async fn akhir(Path(sesi): Path<String>, Json(sebab): Json<AkhirRemote>) -> StatusCode {
    let Some(kabar) = jalan().get(&sesi).map(|r| r.kabar.clone()) else { return StatusCode::GONE };
    let _ = kabar.send(Kabar::Akhir(sebab)).await;
    StatusCode::NO_CONTENT
}

// ---------- Sisi browser ----------

#[derive(sqlx::FromRow)]
struct Aset {
    id: i64,
    nama: String,
    klien_id: i64,
    cabang_id: i64,
    os: String,
    versi_agent: String,
}

/// Aset yang boleh di-remote pengguna ini. Viewer sudah ditolak di `Sesi` (FR-16).
async fn aset(db: &SqlitePool, sesi: &Sesi, id: &str) -> Result<Aset, Response> {
    let id = id_url(id)?;
    let a: Option<Aset> = sqlx::query_as(
        "SELECT a.id, a.nama, a.klien_id, a.cabang_id, g.os, g.versi_agent
         FROM aset a JOIN agent g ON g.aset_id = a.id AND g.aktif = 1 WHERE a.id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(gagal_server)?;
    a.filter(|a| sesi.boleh_cabang(a.cabang_id) && bisa(&a.os, &a.versi_agent)).ok_or_else(tak_ada)
}

#[derive(Template)]
#[template(path = "aset-remote.html")]
struct HalamanRemote {
    menu: &'static str,
    sesi: Sesi,
    a: Aset,
}

/// GET /aset/{id}/remote
pub async fn halaman_remote(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    match aset(&db, &sesi, &id).await {
        Ok(a) => halaman(StatusCode::OK, HalamanRemote { menu: "aset", sesi, a }),
        Err(r) => r,
    }
}

/// WebSocket tidak dijaga aturan lintas situs browser, jadi asalnya harus diperiksa di sini.
fn dari_sini(h: &HeaderMap) -> bool {
    let teks = |k| h.get(k).and_then(|v| v.to_str().ok());
    let asal = teks(header::ORIGIN).and_then(|o| o.split_once("://")).map(|(_, host)| host);
    asal.is_some() && asal == teks(header::HOST)
}

/// GET /aset/{id}/remote/ws: meminta remote, lalu meneruskan gambar dan masukan sampai salah satu pihak selesai.
pub async fn ws(sesi: Sesi, State(db): State<SqlitePool>, Path(id): Path<String>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if !dari_sini(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match aset(&db, &sesi, &id).await {
        Ok(a) => ws.max_message_size(1024).on_upgrade(move |s| layani(s, db, sesi, a)),
        Err(r) => r,
    }
}

/// Dihapus dari daftar saat selesai, juga jika task-nya dihentikan di tengah jalan.
struct Terdaftar(String);

impl Drop for Terdaftar {
    fn drop(&mut self) {
        jalan().remove(&self.0);
    }
}

fn teks_akhir(a: AkhirRemote) -> &'static str {
    match a {
        AkhirRemote::Ditolak => "Permintaan ditolak di perangkat itu.",
        AkhirRemote::TidakDijawab => "Tidak ada yang menjawab permintaan di perangkat itu.",
        AkhirRemote::TidakAdaOrang => "Belum ada yang login di perangkat itu, jadi tidak ada yang bisa memberi izin.",
        AkhirRemote::Diakhiri => "Diakhiri orang di perangkat itu.",
        AkhirRemote::Terputus => TERPUTUS,
    }
}

const TERPUTUS: &str = "Koneksi ke perangkat itu terputus.";

/// Akun masih boleh me-remote, dan agent-nya belum dicabut.
async fn masih_boleh(db: &SqlitePool, sesi: &Sesi, aset_id: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sesi s JOIN pengguna p ON p.id = s.pengguna_id WHERE s.id_hash = ? AND p.aktif = 1 AND p.viewer IS NULL)
            AND EXISTS (SELECT 1 FROM agent WHERE aset_id = ? AND aktif = 1)",
    )
    .bind(&sesi.id_hash)
    .bind(aset_id)
    .fetch_one(db)
    .await
}

async fn layani(mut s: WebSocket, db: SqlitePool, sesi: Sesi, a: Aset) {
    let (kabar_tx, kabar) = mpsc::channel(4);
    let (layar_tx, layar) = mpsc::channel(1);
    let (masukan, masukan_rx) = mpsc::channel(256);
    let kunci = auth::token_baru();
    let baru = Remote { aset_id: a.id, nama: sesi.nama.clone(), diambil: false, kabar: kabar_tx, layar: layar_tx, masukan: Arc::new(masukan_rx.into()) };
    let sibuk = {
        let mut j = jalan();
        let sibuk = j.values().find(|r| r.aset_id == a.id).map(|r| r.nama.clone());
        if sibuk.is_none() {
            j.insert(kunci.clone(), baru);
        }
        sibuk
    };
    if let Some(nama) = sibuk {
        return tutup(s, &format!("Perangkat ini sedang di-remote oleh {nama}.")).await;
    }
    let terdaftar = Terdaftar(kunci);
    let catat = async |aksi, detail| {
        let a = Audit { pengguna_id: Some(sesi.pengguna_id), aksi, objek_tipe: Some("aset"), objek_id: Some(a.id), klien_id: Some(a.klien_id), detail, ip: sesi.ip.as_deref() };
        audit::catat(&db, a).await
    };
    // tanpa jejak audit, tidak ada remote
    if let Err(e) = catat("remote.mulai", None).await {
        tracing::error!("Remote: {e}");
        return tutup(s, "Terjadi kesalahan di server. Coba lagi sebentar lagi.").await;
    }
    BEL.notify_waiters();
    let (sebab, mulai) = teruskan(&mut s, &db, &sesi, a.id, kabar, layar, masukan).await;
    drop(terdaftar); // agent berhenti di permintaan berikutnya
    let lama = mulai.map_or(0, |m| m.elapsed().as_secs());
    if let Err(e) = catat("remote.selesai", Some(json!({"hasil": sebab, "lama_detik": lama}))).await {
        tracing::error!("Remote: {e}");
    }
    tutup(s, sebab).await;
}

/// Hasilnya sebab berakhir, dan kapan gambar pertama terkirim (None = tidak pernah diizinkan).
async fn teruskan(
    s: &mut WebSocket,
    db: &SqlitePool,
    sesi: &Sesi,
    aset_id: i64,
    mut kabar: mpsc::Receiver<Kabar>,
    mut layar: mpsc::Receiver<Bytes>,
    masukan: mpsc::Sender<Masukan>,
) -> (&'static str, Option<Instant>) {
    let mut mulai = None;
    let mut digambar: Option<Instant> = None; // gambar terakhir yang belum selesai digambar browser
    let mut batas = Instant::now() + BATAS_DIAMBIL;
    let mut telat = "Agent di perangkat itu tidak menjawab. Coba lagi satu menit lagi.";
    let mut detak = interval(Duration::from_secs(15));
    let sebab = loop {
        tokio::select! {
            m = s.recv() => match m {
                Some(Ok(Message::Text(t))) if t.as_str() == "ok" => digambar = None,
                Some(Ok(Message::Text(t))) => {
                    // sebelum gambar pertama belum ada izin, jadi tidak ada yang diteruskan
                    if mulai.is_some() && let Ok(m) = serde_json::from_str(&t) {
                        let _ = masukan.try_send(m);
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break "Diakhiri IT.",
                Some(Ok(_)) => {}
            },
            Some(g) = layar.recv(), if digambar.is_none() => {
                mulai.get_or_insert_with(Instant::now);
                digambar = Some(Instant::now());
                if s.send(Message::Binary(g)).await.is_err() {
                    break "Diakhiri IT.";
                }
            }
            Some(k) = kabar.recv() => match k {
                Kabar::Diambil => {
                    (batas, telat) = (Instant::now() + BATAS_IZIN, teks_akhir(AkhirRemote::TidakDijawab));
                    if s.send(Message::text(r#"{"izin":true}"#)).await.is_err() {
                        break "Diakhiri IT.";
                    }
                }
                Kabar::Hidup => (batas, telat) = (Instant::now() + BATAS_DIAM, TERPUTUS),
                Kabar::Akhir(a) => break teks_akhir(a),
            },
            () = sleep_until(batas) => break telat,
            _ = detak.tick() => {
                if digambar.is_some_and(|t| t.elapsed() > BATAS_BROWSER) {
                    break "Koneksi ke browser terputus.";
                }
                if !masih_boleh(db, sesi, aset_id).await.unwrap_or(false) {
                    break "Akses dicabut.";
                }
                // Cloudflare memutus WebSocket yang diam 100 detik
                if s.send(Message::Ping(Bytes::new())).await.is_err() {
                    break "Diakhiri IT.";
                }
            }
        }
    };
    (sebab, mulai)
}

/// Kirim sebabnya ke browser, lalu tutup. Browser yang sudah pergi tidak apa-apa.
async fn tutup(mut s: WebSocket, sebab: &str) {
    let _ = s.send(Message::text(json!({ "akhir": sebab }).to_string())).await;
    let _ = s.send(Message::Close(None)).await;
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn syarat_agent() {
        assert!(bisa("Windows 11 Pro 23H2", "1.5.0") && bisa("Windows 10 Pro", "1.10.0") && bisa("Windows 10 Pro", "2.0.0"));
        assert!(!bisa("Windows 10 Pro", "1.4.1")); // agent master, tanpa remote
        assert!(!bisa("Windows 7 Professional", "1.0.0")); // agent cmd
        assert!(!bisa("Ubuntu 24.04", "1.5.0") && !bisa("Windows 10 Pro", "x"));
    }

    #[test]
    fn asal_websocket() {
        let h = |asal: Option<&str>| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, "it.domainmu.com".parse().unwrap());
            if let Some(a) = asal {
                h.insert(header::ORIGIN, a.parse().unwrap());
            }
            h
        };
        assert!(dari_sini(&h(Some("https://it.domainmu.com"))));
        assert!(!dari_sini(&h(Some("https://jahat.domainmu.com"))) && !dari_sini(&h(Some("null"))) && !dari_sini(&h(None)));
    }
}
