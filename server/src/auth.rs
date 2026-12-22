//! FR-01: login, sesi, logout, ganti password.

use std::sync::LazyLock;

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use askama::Template;
use axum::{
    Form,
    extract::{FromRequestParts, MatchedPath, Query, State},
    http::{HeaderMap, Method, StatusCode, request::Parts},
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::audit::{self, Audit};
use crate::web::{QueryTersimpan, galat, gagal_server, halaman};

const COOKIE: &str = "sesi";

/// Pengguna yang sedang login. Handler yang meminta `Sesi` otomatis wajib login;
/// tanpa sesi yang sah, request diarahkan ke /login.
#[derive(Clone)]
pub struct Sesi {
    pub id_hash: String,
    pub pengguna_id: i64,
    pub username: String,
    pub nama: String,
    /// "superadmin", "it", atau "viewer"
    pub peran: String,
    pub csrf: String,
    pub ip: Option<String>,
    /// BR-04: cabang yang boleh dilihat. None = semua (Superadmin, IT, dan Viewer dengan akses semua klien).
    pub cabang_boleh: Option<Vec<i64>>,
    /// IP address, MAC, dan hostname
    pub lihat_jaringan: bool,
    pub lihat_harga: bool,
}

/// FR-16: hanya alamat ini yang bisa dibuka Viewer. Sisanya 403, termasuk halaman yang ditambahkan nanti.
fn rute_viewer(metode: &Method, rute: &str) -> bool {
    const LIHAT: [&str; 10] = [
        "/",
        "/beranda/fragmen",
        "/lainnya",
        "/akun",
        "/aset",
        "/aset/ekspor.xlsx",
        "/aset/{id}",
        "/aktivitas",
        "/aktivitas/ekspor.xlsx",
        "/aktivitas/{id}",
    ];
    if metode == Method::POST { rute == "/akun" || rute == "/keluar" } else { LIHAT.contains(&rute) }
}

impl Sesi {
    pub fn boleh_cabang(&self, cabang_id: i64) -> bool {
        self.cabang_boleh.as_ref().is_none_or(|c| c.contains(&cabang_id))
    }

    /// Untuk filter SQL `(?1 IS NULL OR cabang_id IN (SELECT value FROM json_each(?1)))`.
    pub fn filter_cabang(&self) -> Option<String> {
        self.cabang_boleh.as_ref().map(|c| serde_json::to_string(c).expect("daftar angka selalu bisa jadi JSON"))
    }

    pub fn viewer(&self) -> bool {
        self.peran == "viewer"
    }

    pub fn label_peran(&self) -> &'static str {
        label_peran(&self.peran)
    }

    /// Halaman khusus Superadmin (bagian 9 PRD). IT mendapat 403 (AC-02.3).
    pub fn wajib_superadmin(&self) -> Result<(), Response> {
        if self.peran == "superadmin" {
            Ok(())
        } else {
            Err(galat(StatusCode::FORBIDDEN, "Tidak punya akses", "Kamu tidak punya akses ke halaman ini."))
        }
    }

    /// Token CSRF dari form harus sama dengan milik sesi (NFR-01).
    pub fn cek_csrf(&self, dari_form: &str) -> Result<(), Response> {
        if sama(dari_form, &self.csrf) {
            Ok(())
        } else {
            Err(galat(StatusCode::FORBIDDEN, "Formulir kedaluwarsa", "Muat ulang halaman, lalu coba lagi."))
        }
    }
}

pub fn label_peran(peran: &str) -> &'static str {
    match peran {
        "superadmin" => "Superadmin",
        "viewer" => "Viewer",
        _ => "IT",
    }
}

impl FromRequestParts<SqlitePool> for Sesi {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, db: &SqlitePool) -> Result<Self, Response> {
        let ke_login = || Redirect::to("/login").into_response();
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar.get(COOKIE).ok_or_else(ke_login)?.value();
        let mut sesi = cek_sesi(db, token).await.map_err(gagal_server)?.ok_or_else(ke_login)?;
        sesi.ip = ip(&parts.headers);
        let rute = parts.extensions.get::<MatchedPath>().map_or("", |m| m.as_str());
        if sesi.viewer() && !rute_viewer(&parts.method, rute) {
            return Err(galat(StatusCode::FORBIDDEN, "Tidak punya akses", "Akun Viewer hanya bisa melihat beranda, aset, dan aktivitas."));
        }
        Ok(sesi)
    }
}

/// IP asli pengguna dari Cloudflare Tunnel (NFR-02). Kosong saat dibuka langsung tanpa tunnel.
pub fn ip(headers: &HeaderMap) -> Option<String> {
    headers.get("cf-connecting-ip")?.to_str().ok().map(str::to_owned)
}

pub fn hash_password(password: &str) -> String {
    Argon2::default().hash_password(password.as_bytes()).expect("argon2 gagal membuat hash").to_string()
}

fn password_cocok(password: &str, hash: &str) -> bool {
    Argon2::default().verify_password(password.as_bytes(), hash).is_ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn token_baru() -> String {
    hex(&rand::random::<[u8; 32]>()) // 256-bit (NFR-01)
}

pub fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// Perbandingan waktu-konstan, supaya token tidak bisa ditebak dari lama respons.
fn sama(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Sesi sah jika ada, penggunanya aktif, dan terakhir aktif ≤ 8 jam lalu (AC-01.4, AC-01.5).
/// Sesi yang tidak sah langsung dihapus; yang sah diperbarui waktu aktifnya.
pub async fn cek_sesi(db: &SqlitePool, token: &str) -> sqlx::Result<Option<Sesi>> {
    let id_hash = hash_token(token);
    type Row = (i64, String, String, String, String, bool, Option<String>, bool, bool);
    let baris: Option<Row> = sqlx::query_as(
        "SELECT p.id, p.username, p.nama, iif(p.viewer IS NULL, p.peran, 'viewer'), s.csrf_token,
                p.aktif = 1 AND s.terakhir_aktif_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-8 hours'),
                CASE WHEN p.viewer = 'terbatas' THEN
                  (SELECT json_group_array(c.id) FROM cabang c
                   WHERE c.klien_id IN (SELECT klien_id FROM pengguna_klien WHERE pengguna_id = p.id)
                      OR c.id IN (SELECT cabang_id FROM pengguna_cabang WHERE pengguna_id = p.id)) END,
                p.lihat_jaringan = 1, p.lihat_harga = 1
         FROM sesi s JOIN pengguna p ON p.id = s.pengguna_id
         WHERE s.id_hash = ?",
    )
    .bind(&id_hash)
    .fetch_optional(db)
    .await?;
    let Some((pengguna_id, username, nama, peran, csrf, sah, cabang, lihat_jaringan, lihat_harga)) = baris else { return Ok(None) };
    if !sah {
        sqlx::query("DELETE FROM sesi WHERE id_hash = ?").bind(&id_hash).execute(db).await?;
        return Ok(None);
    }
    sqlx::query("UPDATE sesi SET terakhir_aktif_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id_hash = ?")
        .bind(&id_hash)
        .execute(db)
        .await?;
    // gagal dibaca = tidak ada cabang yang boleh, bukan semua
    let cabang_boleh = cabang.map(|c| serde_json::from_str(&c).unwrap_or_default());
    Ok(Some(Sesi { id_hash, pengguna_id, username, nama, peran, csrf, ip: None, cabang_boleh, lihat_jaringan, lihat_harga }))
}

#[derive(Debug, PartialEq)]
pub enum HasilLogin {
    Masuk { token: String },
    Salah,
    Dikunci,
}

/// Hash pengganti untuk username yang tidak ada, supaya lama respons sama
/// dan username yang terdaftar tidak bisa ditebak.
static HASH_PALSU: LazyLock<String> = LazyLock::new(|| hash_password("tidak-dipakai"));

pub async fn coba_login(db: &SqlitePool, username: &str, password: &str, ip: Option<&str>) -> sqlx::Result<HasilLogin> {
    let username: String = username.trim().to_lowercase().chars().take(30).collect();

    // BR-13: 5 gagal dalam 15 menit terakhir untuk username yang sama → tolak tanpa cek password.
    let gagal: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM percobaan_akses
         WHERE jenis = 'login' AND kunci = ? AND berhasil = 0
           AND waktu > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-15 minutes')",
    )
    .bind(&username)
    .fetch_one(db)
    .await?;
    if gagal >= 5 {
        audit::catat(db, Audit { aksi: "login.gagal", detail: Some(json!({"username": username, "alasan": "dikunci"})), ip, ..Default::default() }).await?;
        return Ok(HasilLogin::Dikunci);
    }

    let pengguna: Option<(i64, String)> =
        sqlx::query_as("SELECT id, password_hash FROM pengguna WHERE username = ? AND aktif = 1")
            .bind(&username)
            .fetch_optional(db)
            .await?;
    let hash = pengguna.as_ref().map_or_else(|| HASH_PALSU.clone(), |(_, h)| h.clone());
    let password = password.to_owned();
    let cocok = tokio::task::spawn_blocking(move || password_cocok(&password, &hash)).await.unwrap_or(false);
    let pengguna_id = pengguna.filter(|_| cocok).map(|(id, _)| id);

    sqlx::query("INSERT INTO percobaan_akses (jenis, kunci, ip, berhasil) VALUES ('login', ?, ?, ?)")
        .bind(&username)
        .bind(ip.unwrap_or("-"))
        .bind(pengguna_id.is_some())
        .execute(db)
        .await?;

    let Some(pengguna_id) = pengguna_id else {
        audit::catat(db, Audit { aksi: "login.gagal", detail: Some(json!({"username": username})), ip, ..Default::default() }).await?;
        return Ok(HasilLogin::Salah);
    };

    let token = token_baru();
    sqlx::query("INSERT INTO sesi (id_hash, pengguna_id, csrf_token, ip) VALUES (?, ?, ?, ?)")
        .bind(hash_token(&token))
        .bind(pengguna_id)
        .bind(token_baru())
        .bind(ip)
        .execute(db)
        .await?;
    audit::catat(db, Audit { pengguna_id: Some(pengguna_id), aksi: "login.sukses", ip, ..Default::default() }).await?;
    Ok(HasilLogin::Masuk { token })
}

// ---------- Halaman ----------

#[derive(Template)]
#[template(path = "login.html")]
struct HalamanLogin {
    username: String,
    pesan: Option<&'static str>,
    /// baru saja restore: semua sesi dihapus
    pulih: bool,
}

#[derive(Deserialize)]
pub struct QueryLogin {
    pulih: Option<String>,
}

pub async fn login_form(State(db): State<SqlitePool>, jar: CookieJar, Query(q): Query<QueryLogin>) -> Response {
    if let Some(c) = jar.get(COOKIE) {
        match cek_sesi(&db, c.value()).await {
            Ok(Some(_)) => return Redirect::to("/").into_response(),
            Ok(None) => {}
            Err(e) => return gagal_server(e),
        }
    }
    halaman(StatusCode::OK, HalamanLogin { username: String::new(), pesan: None, pulih: q.pulih.is_some() })
}

#[derive(Deserialize)]
pub struct FormLogin {
    username: String,
    password: String,
}

pub async fn login(State(db): State<SqlitePool>, headers: HeaderMap, jar: CookieJar, Form(f): Form<FormLogin>) -> Response {
    let (status, pesan) = match coba_login(&db, &f.username, &f.password, ip(&headers).as_deref()).await {
        Ok(HasilLogin::Masuk { token }) => {
            let cookie = Cookie::build((COOKIE, token)).http_only(true).secure(true).same_site(SameSite::Lax).path("/");
            return (jar.add(cookie), Redirect::to("/")).into_response();
        }
        Ok(HasilLogin::Salah) => (StatusCode::UNAUTHORIZED, "Username atau password salah"),
        Ok(HasilLogin::Dikunci) => (StatusCode::TOO_MANY_REQUESTS, "Akun dikunci sementara. Coba lagi dalam 15 menit."),
        Err(e) => return gagal_server(e),
    };
    halaman(status, HalamanLogin { username: f.username, pesan: Some(pesan), pulih: false })
}

#[derive(Deserialize)]
pub struct FormCsrf {
    pub csrf: String,
}

pub async fn keluar(State(db): State<SqlitePool>, sesi: Sesi, jar: CookieJar, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.cek_csrf(&f.csrf) {
        return r;
    }
    let hasil = async {
        sqlx::query("DELETE FROM sesi WHERE id_hash = ?").bind(&sesi.id_hash).execute(&db).await?;
        audit::catat(&db, Audit { pengguna_id: Some(sesi.pengguna_id), aksi: "logout", ip: sesi.ip.as_deref(), ..Default::default() }).await
    };
    if let Err(e) = hasil.await {
        return gagal_server(e);
    }
    (jar.remove(Cookie::build(COOKIE).path("/")), Redirect::to("/login")).into_response()
}

#[derive(Template)]
#[template(path = "akun.html")]
struct HalamanAkun {
    menu: &'static str,
    sesi: Sesi,
    tersimpan: bool,
    err_lama: Option<&'static str>,
    err_baru: Option<&'static str>,
    err_ulang: Option<&'static str>,
}

impl HalamanAkun {
    fn baru(sesi: Sesi) -> Self {
        HalamanAkun { menu: "akun", sesi, tersimpan: false, err_lama: None, err_baru: None, err_ulang: None }
    }
}

pub async fn akun(sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    halaman(StatusCode::OK, HalamanAkun { tersimpan: q.tersimpan.is_some(), ..HalamanAkun::baru(sesi) })
}

#[derive(Deserialize)]
pub struct FormPassword {
    csrf: String,
    lama: String,
    baru: String,
    ulang: String,
}

pub async fn ganti_password(State(db): State<SqlitePool>, sesi: Sesi, Form(f): Form<FormPassword>) -> Response {
    if let Err(r) = sesi.cek_csrf(&f.csrf) {
        return r;
    }
    let mut h = HalamanAkun::baru(sesi);
    if f.baru.chars().count() < 10 {
        h.err_baru = Some("Password minimal 10 karakter");
    } else if f.baru != f.ulang {
        h.err_ulang = Some("Password baru tidak sama");
    }
    if h.err_baru.is_none() && h.err_ulang.is_none() {
        match ganti(&db, &h.sesi, f.lama, f.baru).await {
            Ok(true) => return Redirect::to("/akun?tersimpan=1").into_response(),
            Ok(false) => h.err_lama = Some("Password sekarang salah"),
            Err(e) => return gagal_server(e),
        }
    }
    halaman(StatusCode::UNPROCESSABLE_ENTITY, h)
}

/// Ganti password jika password lama benar. Sesi lain milik pengguna ini diakhiri.
async fn ganti(db: &SqlitePool, sesi: &Sesi, lama: String, baru: String) -> sqlx::Result<bool> {
    let hash_lama: String = sqlx::query_scalar("SELECT password_hash FROM pengguna WHERE id = ?")
        .bind(sesi.pengguna_id)
        .fetch_one(db)
        .await?;
    let hash_baru = tokio::task::spawn_blocking(move || password_cocok(&lama, &hash_lama).then(|| hash_password(&baru)))
        .await
        .unwrap_or(None);
    let Some(hash_baru) = hash_baru else { return Ok(false) };

    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("UPDATE pengguna SET password_hash = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(&hash_baru)
        .bind(sesi.pengguna_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sesi WHERE pengguna_id = ? AND id_hash <> ?")
        .bind(sesi.pengguna_id)
        .bind(&sesi.id_hash)
        .execute(&mut *tx)
        .await?;
    audit::catat(
        &mut *tx,
        Audit {
            pengguna_id: Some(sesi.pengguna_id),
            aksi: "pengguna.ganti_password",
            objek_tipe: Some("pengguna"),
            objek_id: Some(sesi.pengguna_id),
            ip: sesi.ip.as_deref(),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tes {
    use super::*;

    async fn siapkan() -> SqlitePool {
        let db = crate::buka_db("sqlite::memory:").await.unwrap();
        sqlx::query("INSERT INTO pengguna (username, nama, password_hash, peran) VALUES ('budi', 'Budi', ?, 'it')")
            .bind(hash_password("password-benar"))
            .execute(&db)
            .await
            .unwrap();
        db
    }

    async fn hitung(db: &SqlitePool, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
    }

    #[tokio::test]
    async fn login_salah_dan_kunci() {
        let db = siapkan().await;
        // AC-01.2: password salah dan username tidak ada → hasil sama
        assert_eq!(coba_login(&db, "budi", "salah", None).await.unwrap(), HasilLogin::Salah);
        assert_eq!(coba_login(&db, "tidakada", "salah", None).await.unwrap(), HasilLogin::Salah);
        assert_eq!(hitung(&db, "SELECT count(*) FROM audit_log WHERE aksi = 'login.gagal'").await, 2);
        assert_eq!(hitung(&db, "SELECT count(*) FROM audit_log WHERE detail LIKE '%salah%'").await, 0, "password tidak boleh masuk audit");
        // AC-01.3: gagal ke-5, lalu password benar tetap ditolak
        for _ in 0..4 {
            coba_login(&db, "BUDI ", "salah", None).await.unwrap();
        }
        assert_eq!(coba_login(&db, "budi", "password-benar", None).await.unwrap(), HasilLogin::Dikunci);
        // 15 menit kemudian boleh lagi
        sqlx::query("UPDATE percobaan_akses SET waktu = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-16 minutes')").execute(&db).await.unwrap();
        assert!(matches!(coba_login(&db, "budi", "password-benar", None).await.unwrap(), HasilLogin::Masuk { .. }));
    }

    #[tokio::test]
    async fn sesi_berakhir() {
        let db = siapkan().await;
        // AC-01.1: login sukses tercatat dengan IP
        let HasilLogin::Masuk { token } = coba_login(&db, "budi", "password-benar", Some("203.0.113.5")).await.unwrap() else { panic!() };
        assert_eq!(hitung(&db, "SELECT count(*) FROM audit_log WHERE aksi = 'login.sukses' AND ip = '203.0.113.5'").await, 1);
        assert_eq!(cek_sesi(&db, &token).await.unwrap().unwrap().username, "budi");
        assert!(cek_sesi(&db, "token-ngawur").await.unwrap().is_none());

        // AC-01.4: 8 jam 1 menit tidak aktif → sesi hilang
        sqlx::query("UPDATE sesi SET terakhir_aktif_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-8 hours', '-1 minutes')").execute(&db).await.unwrap();
        assert!(cek_sesi(&db, &token).await.unwrap().is_none());
        assert_eq!(hitung(&db, "SELECT count(*) FROM sesi").await, 0);

        // AC-01.5: akun dinonaktifkan saat login → sesi berakhir
        let HasilLogin::Masuk { token } = coba_login(&db, "budi", "password-benar", None).await.unwrap() else { panic!() };
        sqlx::query("UPDATE pengguna SET aktif = 0").execute(&db).await.unwrap();
        assert!(cek_sesi(&db, &token).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn ganti_password_mengakhiri_sesi_lain() {
        let db = siapkan().await;
        let HasilLogin::Masuk { token: hp } = coba_login(&db, "budi", "password-benar", None).await.unwrap() else { panic!() };
        let HasilLogin::Masuk { token: laptop } = coba_login(&db, "budi", "password-benar", None).await.unwrap() else { panic!() };
        let sesi = cek_sesi(&db, &laptop).await.unwrap().unwrap();
        assert!(!ganti(&db, &sesi, "keliru".into(), "password-baru-123".into()).await.unwrap());
        assert!(ganti(&db, &sesi, "password-benar".into(), "password-baru-123".into()).await.unwrap());
        assert!(cek_sesi(&db, &hp).await.unwrap().is_none());
        assert!(cek_sesi(&db, &laptop).await.unwrap().is_some());
        assert!(matches!(coba_login(&db, "budi", "password-baru-123", None).await.unwrap(), HasilLogin::Masuk { .. }));
        // AC-09.4: audit tanpa password/hash
        let detail: Option<String> = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'pengguna.ganti_password'").fetch_one(&db).await.unwrap();
        assert_eq!(detail, None);
    }

    #[test]
    fn banding_token() {
        assert!(sama("abc", "abc"));
        assert!(!sama("abc", "abd"));
        assert!(!sama("abc", "abcd"));
    }
}
