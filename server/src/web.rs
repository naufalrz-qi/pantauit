use std::fmt::Display;

use askama::Template;
use axum::{
    Router,
    extract::{DefaultBodyLimit, Request},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use sqlx::SqlitePool;
use tower_http::services::ServeDir;

use crate::auth::{self, Sesi};
use crate::{agent, aktivitas, aset, audit, backup, beranda, impor, jaringan, klien, komponen, libur, pengguna, tiket};

pub fn router(db: SqlitePool) -> Router {
    Router::new()
        .route("/", get(beranda::beranda))
        .route("/beranda/fragmen", get(beranda::fragmen))
        .route("/login", get(auth::login_form).post(auth::login))
        .route("/keluar", post(auth::keluar))
        .route("/akun", get(auth::akun).post(auth::ganti_password))
        .route("/lainnya", get(lainnya))
        .route("/aset", get(aset::daftar))
        .route("/aset/baru", get(aset::form_baru).post(aset::tambah))
        .route(
            "/aset/impor",
            get(impor::halaman_impor).post(impor::unggah).layer(DefaultBodyLimit::max(impor::BATAS_BODY)),
        )
        .route("/aset/impor/template.csv", get(impor::template_csv))
        .route("/aset/impor/template.xlsx", get(impor::template_xlsx))
        .route("/aset/ekspor.xlsx", get(impor::ekspor))
        .route("/aset/status", post(aset::ubah_status))
        .route("/aset/{id}", get(aset::detail))
        .route("/aset/{id}/ubah", get(aset::form_ubah).post(aset::ubah))
        .route("/aset/{id}/hapus", post(aset::hapus))
        .route("/aset/{id}/cabut", post(agent::cabut))
        .route("/sparepart", get(komponen::daftar))
        .route("/komponen/baru", get(komponen::form_baru).post(komponen::tambah))
        .route("/komponen/{id}", get(komponen::form_ubah).post(komponen::ubah))
        .route("/komponen/{id}/hapus", post(komponen::hapus))
        .route("/libur", get(libur::daftar).post(libur::tambah))
        .route("/libur/{id}/hapus", post(libur::hapus))
        .route("/tiket", get(tiket::daftar))
        .route("/tiket/ekspor.xlsx", get(tiket::ekspor))
        .route("/tiket/baru", get(tiket::form_baru).post(tiket::tambah))
        .route("/tiket/{id}", get(tiket::detail).post(tiket::ubah))
        .route("/tiket/{id}/hapus", post(tiket::hapus))
        .route("/lapor/{kode}", get(tiket::lapor_form).post(tiket::lapor).layer(DefaultBodyLimit::max(tiket::BATAS_BODY)))
        .route("/lapor/tiket/{kode}", get(tiket::lapor_status))
        .route("/aktivitas", get(aktivitas::daftar))
        .route("/aktivitas/ekspor.xlsx", get(aktivitas::ekspor))
        .route("/aktivitas/baru", get(aktivitas::form_baru).post(aktivitas::tambah))
        .route("/aktivitas/{id}", get(aktivitas::form_ubah).post(aktivitas::ubah))
        .route("/aktivitas/{id}/hapus", post(aktivitas::hapus))
        .route("/klien", get(klien::daftar))
        .route("/klien/baru", get(klien::form_klien_baru).post(klien::tambah_klien))
        .route("/klien/{id}", get(klien::form_klien_ubah).post(klien::ubah_klien))
        .route("/klien/{id}/cabang-baru", get(klien::form_cabang_baru).post(klien::tambah_cabang))
        .route("/cabang/{id}", get(klien::detail_cabang))
        .route("/cabang/{id}/ubah", get(klien::form_cabang_ubah).post(klien::ubah_cabang))
        .route("/cabang/{id}/jaringan", get(jaringan::daftar).post(jaringan::cari))
        .route("/cabang/{id}/kode", post(klien::buat_ulang_kode))
        .route("/cabang/{id}/link-laporan", post(klien::link_laporan))
        .route("/pengguna", get(pengguna::daftar))
        .route("/pengguna/baru", get(pengguna::form_baru).post(pengguna::tambah))
        .route("/pengguna/{id}", get(pengguna::form_ubah).post(pengguna::ubah))
        .route("/audit", get(audit::daftar))
        .route("/backup", get(backup::daftar).post(backup::unduh_sekarang))
        .route("/backup/pulihkan", post(backup::restore).layer(DefaultBodyLimit::max(backup::BATAS_BODY)))
        .route("/backup/{nama}", get(backup::unduh))
        .route("/api/agent/daftar", post(agent::daftar).layer(DefaultBodyLimit::max(pantauit_shared::BATAS_BODY)))
        .route("/api/agent/lapor", post(agent::lapor).layer(DefaultBodyLimit::max(pantauit_shared::BATAS_BODY)))
        .nest_service("/static", ServeDir::new("static"))
        .fallback(tidak_ditemukan)
        .layer(middleware::from_fn(keamanan))
        .with_state(db)
}

/// Berlaku untuk semua request:
/// - POST dari situs lain ditolak (header Sec-Fetch-Site dari browser). Melengkapi token CSRF, termasuk untuk form login.
/// - Halaman tidak disimpan di cache browser, supaya tombol Back setelah keluar tidak menampilkan data.
/// - Halaman tidak boleh dimuat di dalam frame situs lain.
async fn keamanan(req: Request, next: Next) -> Response {
    let lintas_situs = req.method() == Method::POST
        && req.headers().get("sec-fetch-site").is_some_and(|v| v != "same-origin");
    if lintas_situs {
        return galat(StatusCode::FORBIDDEN, "Permintaan ditolak", "Formulir ini harus dikirim dari halaman Arunika Netra sendiri.");
    }
    let statis = req.uri().path().starts_with("/static/");
    if backup::sedang_pemeliharaan() && !statis {
        return backup::balasan_pemeliharaan(req.uri().path().starts_with("/api/")); // FR-11, EC-09
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    // static: boleh disimpan, tapi ditanyakan dulu (304), supaya CSS/JS lama tidak terpakai setelah aplikasi di-update
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(if statis { "no-cache" } else { "no-store" }));
    // browser baru mengirim versi OS aslinya kalau diminta; dipakai klien::agent_cocok
    h.insert("accept-ch", HeaderValue::from_static("Sec-CH-UA-Platform-Version, Sec-CH-UA-Bitness"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=31536000")); // diabaikan browser di http://localhost
    res
}

/// Hasil gagal dari fungsi simpan: isian salah (form ditampilkan lagi), data tidak ada (404), atau error database (500).
#[derive(Debug)]
pub enum Gagal {
    /// (kolom, pesan untuk pengguna). Kolom "umum" = pesan di atas form.
    Isian(&'static str, &'static str),
    TidakAda,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for Gagal {
    fn from(e: sqlx::Error) -> Self {
        Gagal::Db(e)
    }
}

impl Gagal {
    /// Pelanggaran UNIQUE → pesan isian; error lain tetap error database.
    pub fn unik(e: sqlx::Error, kolom: &'static str, pesan: &'static str) -> Gagal {
        match e.as_database_error() {
            Some(d) if d.is_unique_violation() => Gagal::Isian(kolom, pesan),
            _ => Gagal::Db(e),
        }
    }
}

/// `?tersimpan=1` setelah simpan berhasil (redirect), untuk menampilkan pesan sukses.
#[derive(serde::Deserialize)]
pub struct QueryTersimpan {
    pub tersimpan: Option<String>,
}

/// Isi form apa adanya, untuk form yang punya beberapa checkbox bernama sama
/// (`Form` biasa tidak bisa membaca nama kembar menjadi daftar).
pub type Isian = Vec<(String, String)>;

pub fn isian<'a>(f: &'a Isian, kunci: &str) -> &'a str {
    f.iter().find(|(k, _)| k == kunci).map_or("", |(_, v)| v.as_str())
}

// ---------- Query string filter daftar ----------

/// Nilai filter yang terisi; kosong atau spasi saja dianggap tidak difilter.
pub fn isi(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

pub fn angka(s: &Option<String>) -> Option<i64> {
    isi(s).and_then(|s| s.parse().ok())
}

/// "kunci=nilai&" untuk filter yang terisi, dipakai tautan halaman berikutnya/sebelumnya.
pub fn query(pasangan: &[(&str, &Option<String>)]) -> String {
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect()
    };
    pasangan.iter().filter_map(|(k, v)| isi(v).map(|v| format!("{k}={}&", enc(v)))).collect()
}

/// Jam server (ms), supaya "2 menit lalu" di app.js benar walau jam perangkat pembukanya salah.
pub fn kini() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// Angka dari URL seperti `/pengguna/12`; selain angka dianggap tidak ditemukan.
pub fn id_url(s: &str) -> Result<i64, Response> {
    s.parse().map_err(|_| tak_ada())
}

pub fn tak_ada() -> Response {
    galat(StatusCode::NOT_FOUND, "Halaman tidak ditemukan", "Link-nya salah, atau datanya sudah tidak ada.")
}

/// Render template; kalau gagal, catat di log dan tampilkan halaman error umum (NFR-11).
pub fn halaman(status: StatusCode, t: impl Template) -> Response {
    match t.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(e) => gagal_server(e),
    }
}

#[derive(Template)]
#[template(path = "galat.html")]
struct Galat {
    judul: &'static str,
    pesan: &'static str,
}

/// Halaman error: satu kalimat penyebab + satu jalan keluar (design.md).
pub fn galat(status: StatusCode, judul: &'static str, pesan: &'static str) -> Response {
    match (Galat { judul, pesan }).render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(_) => (status, pesan).into_response(),
    }
}

/// Error tak terduga: detail ke log, pesan umum ke pengguna.
pub fn gagal_server(e: impl Display) -> Response {
    tracing::error!("{e}");
    galat(StatusCode::INTERNAL_SERVER_ERROR, "Terjadi kesalahan", "Coba lagi sebentar lagi. Jika terus terjadi, hubungi admin.")
}

#[derive(Template)]
#[template(path = "lainnya.html")]
struct Lainnya {
    menu: &'static str,
    sesi: Sesi,
}

async fn lainnya(sesi: Sesi) -> Response {
    halaman(StatusCode::OK, Lainnya { menu: "lainnya", sesi })
}

async fn tidak_ditemukan() -> Response {
    tak_ada()
}

#[cfg(test)]
mod tes {
    use crate::aset::tes::{Uji, data, siapkan};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Server sungguhan di port acak, supaya yang dites sama dengan yang dilayani: route, sesi, dan pagar Viewer.
    async fn nyalakan(u: &Uji) -> std::net::SocketAddr {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let alamat = l.local_addr().unwrap();
        let app = super::router(u.db.clone());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        alamat
    }

    async fn minta(alamat: std::net::SocketAddr, token: &str, metode: &str, jalur: &str) -> (u16, String) {
        kirim(alamat, token, metode, jalur, "").await
    }

    async fn kirim(alamat: std::net::SocketAddr, token: &str, metode: &str, jalur: &str, isi: &str) -> (u16, String) {
        let kirim = format!(
            "{metode} {jalur} HTTP/1.1\r\nHost: x\r\nCookie: sesi={token}\r\nConnection: close\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{isi}",
            isi.len()
        );
        loop {
            let mut s = tokio::net::TcpStream::connect(alamat).await.unwrap();
            s.write_all(kirim.as_bytes()).await.unwrap();
            let mut balasan = Vec::new();
            s.read_to_end(&mut balasan).await.unwrap();
            let teks = String::from_utf8_lossy(&balasan).into_owned();
            let status = teks[9..12].parse().unwrap();
            if status != 503 {
                return (status, teks);
            }
            // tes restore yang jalan bersamaan sedang menyalakan mode pemeliharaan (berlaku satu proses)
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    #[tokio::test]
    async fn viewer_hanya_melihat() {
        let u = siapkan().await;
        let d = |nama: &str, cabang| crate::aset::Data { harga: "7654321".into(), catatan: "sandi-wifi-rahasia".into(), ..data(nama, cabang) };
        let medan = crate::aset::simpan(&u.db, &u.admin, None, &d("PC-MEDAN", u.medan)).await.unwrap();
        let denpasar = crate::aset::simpan(&u.db, &u.admin, None, &d("PC-DENPASAR", u.denpasar)).await.unwrap();
        sqlx::query(
            "INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, ip_lokal, ip_publik, spek)
             VALUES (?, 'x', 1, 'HOST-RAHASIA', 'Windows 11', '1.1.0', '10.9.8.7', '203.0.113.9', '{\"nic\":[{\"nama\":\"Realtek\",\"mac\":\"AA-BB-CC-DD-EE-FF\"}]}')",
        )
        .bind(medan)
        .execute(&u.db)
        .await
        .unwrap();
        sqlx::query("UPDATE aset SET rustdesk_id = '987654321', alamat_ip = '10.5.5.5'").execute(&u.db).await.unwrap();
        for (cabang, ket) in [(u.medan, "Kerja di Medan"), (u.denpasar, "Kerja di Denpasar")] {
            sqlx::query("INSERT INTO aktivitas (id, cabang_id, jenis, tgl_kerja, keterangan, dibuat_oleh) VALUES (?1, ?1, 'perbaikan', '2026-12-01', ?2, 1)")
                .bind(cabang)
                .bind(ket)
                .execute(&u.db)
                .await
                .unwrap();
        }
        // password sembarang: sesinya dibuat langsung
        sqlx::raw_sql(
            "INSERT INTO pengguna (id, username, nama, password_hash, peran, viewer, lihat_jaringan, lihat_harga) VALUES
               (2, 'cabang', 'Orang Medan', 'x', 'it', 'terbatas', 0, 0), (3, 'owner', 'Owner', 'x', 'it', 'semua', 1, 1), (4, 'sari', 'Sari', 'x', 'it', NULL, 0, 1)",
        )
        .execute(&u.db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO pengguna_cabang VALUES (2, ?)").bind(u.medan).execute(&u.db).await.unwrap();
        for (id, token) in [(2, "t-cabang"), (3, "t-owner"), (4, "t-sari")] {
            let hash = crate::auth::hash_token(token);
            sqlx::query("INSERT INTO sesi (id_hash, pengguna_id, csrf_token) VALUES (?, ?, 'c')").bind(hash).bind(id).execute(&u.db).await.unwrap();
        }
        let alamat = nyalakan(&u).await;
        let rahasia = ["HOST-RAHASIA", "10.9.8.7", "203.0.113.9", "AA-BB-CC-DD-EE-FF", "10.5.5.5"];

        // AC-16.3: setiap route di router(), kecuali yang memang untuk melihat, ditolak. Route baru ikut dites sendiri.
        let sumber = include_str!("web.rs").split("#[cfg(test)]").next().unwrap();
        let rute: Vec<&str> = sumber.split(".route(").skip(1).filter_map(|s| s.split('"').nth(1)).collect();
        assert!(rute.len() > 35, "{rute:?}");
        let boleh = ["/", "/beranda/fragmen", "/lainnya", "/akun", "/aset", "/aset/ekspor.xlsx", "/aset/{id}", "/aktivitas", "/aktivitas/ekspor.xlsx", "/aktivitas/{id}"];
        let id = medan.to_string();
        for r in rute.iter().filter(|r| !r.starts_with("/api/") && !r.starts_with("/lapor/") && **r != "/login" && !r.ends_with("template.csv")) {
            let jalur = r.replace("{id}", &id).replace("{nama}", "x.db");
            for token in ["t-cabang", "t-owner"] {
                let (get, _) = minta(alamat, token, "GET", &jalur).await;
                assert!(if boleh.contains(r) { get == 200 } else { get == 403 || get == 405 }, "GET {r}: {get}");
                if *r != "/akun" && *r != "/keluar" {
                    let (post, _) = minta(alamat, token, "POST", &jalur).await;
                    assert!(post == 403 || post == 405, "POST {r}: {post}");
                }
            }
        }

        // AC-16.2: orang cabang hanya melihat cabangnya, dan data sensitif tidak ada di HTML
        let (status, html) = minta(alamat, "t-cabang", "GET", &format!("/aset/{medan}")).await;
        assert!(status == 200 && html.contains("PC-MEDAN"));
        // app.js mencari elemen ber-id sama saat memperbarui isi, dan jam server di <html>
        assert!(html.contains("id=\"detail\" data-refresh") && html.contains("<html lang=\"id\" data-kini=\"1"));
        for r in rahasia.iter().chain(&["7.654.321", "sandi-wifi-rahasia", "987654321", "/ubah", "/aktivitas/baru", "/tiket", "/cabang/"]) {
            assert!(!html.contains(r), "{r} bocor");
        }
        assert_eq!(minta(alamat, "t-cabang", "GET", &format!("/aset/{denpasar}")).await.0, 404);
        assert_eq!(minta(alamat, "t-cabang", "GET", &format!("/aktivitas/{}", u.denpasar)).await.0, 404);
        for jalur in ["/", "/beranda/fragmen", "/aset", "/aset?q=PC", "/aktivitas", &format!("/aset?cabang={}", u.denpasar), &format!("/aktivitas?cabang={}", u.denpasar)] {
            let (status, html) = minta(alamat, "t-cabang", "GET", jalur).await;
            assert!(status == 200 && !html.contains("Denpasar") && !html.contains("DENPASAR"), "{jalur}");
            assert!(!html.contains("/cabang/") && !html.contains("href=\"/klien\"") && !html.contains("/aset/baru") && !html.contains("/tiket"), "{jalur}");
        }

        // AC-16.1: owner melihat semua cabang, dan data sensitif sesuai izinnya; catatan tetap tidak
        let (_, html) = minta(alamat, "t-owner", "GET", &format!("/aset/{medan}")).await;
        assert!(rahasia.iter().all(|r| html.contains(r)) && html.contains("7.654.321") && !html.contains("sandi-wifi-rahasia") && !html.contains("987654321"));
        assert_eq!(minta(alamat, "t-owner", "GET", &format!("/aset/{denpasar}")).await.0, 200);
        // AC-16.4: IT juga bisa ditutup data jaringannya, selain itu tetap penuh
        let (_, html) = minta(alamat, "t-sari", "GET", &format!("/aset/{medan}")).await;
        assert!(rahasia.iter().all(|r| !html.contains(r)) && html.contains("7.654.321") && html.contains("sandi-wifi-rahasia"));
        // FR-18: remote untuk IT, bukan Viewer
        assert!(html.contains("rustdesk://connection/new/987654321"));
        assert_eq!(minta(alamat, "t-sari", "GET", "/klien").await.0, 200);
        // FR-19: alamat IP juga tidak bocor lewat form; halaman yang menyebut penjaga cabang tetap terbuka
        for jalur in ["", "/ubah"] {
            let (status, html) = minta(alamat, "t-sari", "GET", &format!("/aset/{denpasar}{jalur}")).await;
            assert!(status == 200 && !html.contains("10.5.5.5"), "{jalur}");
        }
        let (status, html) = minta(alamat, "t-sari", "GET", &format!("/cabang/{}", u.medan)).await;
        // AC-17.10: perangkat tidak dikenali → tetap satu bagian terbuka, tanpa label
        assert!(status == 200 && html.contains("accept-ch: ") && !html.contains("Cocok untuk perangkat ini"));
        assert_eq!(html.matches("<details class=\"rekap\" open>").count(), 1);
    }

    /// FR-27: dari daftar perangkat sampai jadi aset
    #[tokio::test]
    async fn perangkat_jadi_aset() {
        let u = siapkan().await;
        let printer = crate::aset::simpan(&u.db, &u.admin, None, &crate::aset::Data { alamat_ip: "192.168.1.50".into(), jenis: "printer".into(), ..data("PRN-LAMA", u.medan) }).await.unwrap();
        let penjaga = crate::aset::simpan(&u.db, &u.admin, None, &data("PC-PENJAGA", u.medan)).await.unwrap();
        sqlx::query("UPDATE aset SET penjaga = 1 WHERE id = ?").bind(penjaga).execute(&u.db).await.unwrap();
        sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, status_koneksi) VALUES (?, 'x', 1, 'x', 'x', '1.4.3', 'online')").bind(penjaga).execute(&u.db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO pengguna (id, username, nama, password_hash, peran, lihat_jaringan) VALUES (2, 'sari', 'Sari', 'x', 'it', 0);
            INSERT INTO jaringan_cabang (cabang_id, ukuran, diukur_at, dipindai_at, temuan) VALUES (1, '{"router":null,"luar":{"kirim":10,"terima":10,"ms":31}}',
              strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
              '{"jaringan":"192.168.1.0","router":"192.168.1.1","alat":[{"ip":"192.168.1.50","mac":"AA-BB-CC-00-00-50","port":[9100]},
                {"ip":"192.168.1.60","mac":"AA-BB-CC-00-00-60","port":[80,9100],"nama":"HP <b>M404</b> &amp; co"}]}')"#,
        )
        .execute(&u.db)
        .await
        .unwrap();
        for (id, token) in [(1, "t-admin"), (2, "t-sari")] {
            sqlx::query("INSERT INTO sesi (id_hash, pengguna_id, csrf_token) VALUES (?, ?, 'c')").bind(crate::auth::hash_token(token)).bind(id).execute(&u.db).await.unwrap();
        }
        let alamat = nyalakan(&u).await;
        let halaman = format!("/cabang/{}/jaringan", u.medan);

        // AC-27.5: tanpa izin melihat alamat IP: ditolak, dan tidak ditawarkan di halaman cabang maupun form
        for metode in ["GET", "POST"] {
            assert_eq!(kirim(alamat, "t-sari", metode, &halaman, "csrf=c").await.0, 403);
        }
        for jalur in [format!("/cabang/{}", u.medan), format!("/aset/{printer}/ubah"), format!("/aset/baru?cabang={}", u.medan)] {
            let (status, html) = minta(alamat, "t-sari", "GET", &jalur).await;
            assert!(status == 200 && !html.contains("/jaringan\"") && !html.contains("192.168.1."), "{jalur}");
        }
        let (_, html) = minta(alamat, "t-admin", "GET", &format!("/cabang/{}", u.medan)).await;
        assert!(html.contains(&halaman) && html.contains("2 ditemukan") && html.contains("Lancar") && html.contains("31 ms"));

        // AC-27.4: yang belum tercatat bisa dijadikan aset, isian formnya sudah terisi
        let (status, html) = minta(alamat, "t-admin", "GET", &halaman).await;
        assert!(status == 200 && html.contains("HP &#60;b&#62;M404&#60;/b&#62; &#38; co") && html.contains(&format!("href=\"/aset/{printer}\">PRN-LAMA")));
        let form = format!("/aset/baru?cabang={}&ip=192.168.1.60&jenis=printer&nama=HP%20%3Cb%3EM404%3C%2Fb%3E%20%26%20co&", u.medan);
        assert_eq!(html.matches("/aset/baru?").count(), 1);
        assert!(html.contains(&form.replace('&', "&#38;")), "{html}");
        let (status, html) = minta(alamat, "t-admin", "GET", &form).await;
        assert!(status == 200 && html.contains("value=\"192.168.1.60\"") && html.contains("<option value=\"printer\" selected>") && html.contains("list=\"ip-temuan\""));
        let isi = format!("csrf=c&versi=0&nama=PRN-BARU&jenis=printer&status=aktif&jumlah=1&cabang_id={}&alamat_ip=192.168.1.60&jadwal=cabang", u.medan);
        let (status, html) = kirim(alamat, "t-admin", "POST", &form, &isi).await;
        assert!(status == 303 && html.contains(&format!("location: {halaman}?tersimpan=1")), "{html}");
        let mac: Option<String> = sqlx::query_scalar("SELECT mac FROM aset WHERE nama = 'PRN-BARU'").fetch_one(&u.db).await.unwrap();
        assert_eq!(mac.as_deref(), Some("AA-BB-CC-00-00-60"));
        let (_, html) = minta(alamat, "t-admin", "GET", &halaman).await;
        assert!(html.contains("Semua yang ditemukan sudah tercatat") && html.contains("Cari sekarang"));

        // AC-27.1: tombol cari
        assert_eq!(kirim(alamat, "t-admin", "POST", &halaman, "csrf=x").await.0, 403);
        assert_eq!(kirim(alamat, "t-admin", "POST", "/cabang/99/jaringan", "csrf=c").await.0, 404);
        assert_eq!(kirim(alamat, "t-admin", "POST", &halaman, "csrf=c").await.0, 303);
        let (_, html) = minta(alamat, "t-admin", "GET", &halaman).await;
        assert!(html.contains("PC-PENJAGA sedang mencari") && !html.contains("lebih dari 10 menit") && !html.contains("Cari sekarang"));
        assert_eq!(minta(alamat, "t-admin", "GET", "/cabang/99/jaringan").await.0, 404);
    }

    /// BR-29: halaman untuk orang cabang, tanpa login.
    #[tokio::test]
    async fn lapor_lewat_link() {
        let u = siapkan().await;
        crate::aset::simpan(&u.db, &u.admin, None, &data("PC-RAHASIA", u.medan)).await.unwrap();
        let alamat = nyalakan(&u).await;
        let link = async |aksi: &str| {
            crate::klien::ganti_kode(&u.db, &u.admin, u.medan, aksi).await.unwrap();
            let kode: Option<String> = sqlx::query_scalar("SELECT kode_laporan FROM cabang WHERE id = ?").bind(u.medan).fetch_one(&u.db).await.unwrap();
            format!("/lapor/{}", kode.unwrap_or_default())
        };
        let buka = async |jalur: &str| minta(alamat, "", "GET", jalur).await;
        const ISI: &str = "pelapor=Rina&perangkat=printer+kasir&masalah=Kertas+nyangkut+%3Cb%3E%0D%0Asejak+pagi";

        // AC-25.2: kode asal, kode pendaftaran agent, dan cabang tanpa link → tidak berlaku
        let pendaftaran: String = sqlx::query_scalar("SELECT kode_pendaftaran FROM cabang WHERE id = ?").bind(u.medan).fetch_one(&u.db).await.unwrap();
        for jalur in ["/lapor/AAAAAAAAAAAA".to_owned(), format!("/lapor/{pendaftaran}"), "/lapor/tiket/AAAAAAAAAAAA".to_owned()] {
            let (status, html) = buka(&jalur).await;
            assert!(status == 404 && html.contains("Link tidak berlaku") && !html.contains("Medan"), "{jalur}");
        }
        let lama = link("cabang.link_laporan").await;
        let (status, html) = buka(&lama.to_lowercase()).await;
        assert!(status == 200 && html.contains("Medan, Klien A") && html.contains("noindex"));
        assert!(!html.contains("PC-RAHASIA") && !html.contains(&pendaftaran));

        // AC-25.3: terkirim → halaman status; isian kosong dan yang terlalu besar ditolak
        let (status, html) = kirim(alamat, "", "POST", &lama, "pelapor=&perangkat=printer+kasir&masalah=Kertas+nyangkut").await;
        assert!(status == 422 && html.contains("Nama wajib diisi") && html.contains("printer kasir") && html.contains("Kertas nyangkut"));
        assert_eq!(kirim(alamat, "", "POST", &lama, &format!("pelapor=Rina&masalah={}", "x".repeat(40_000))).await.0, 413);
        let (status, html) = kirim(alamat, "", "POST", &lama, ISI).await;
        let tiket = html.lines().find_map(|b| b.strip_prefix("location: ")).unwrap().trim().to_owned();
        assert!(status == 303 && tiket.starts_with("/lapor/tiket/") && tiket.len() == 25, "{tiket}");
        let (status, html) = buka(&tiket).await;
        assert!(status == 200 && html.contains("Laporan sudah masuk") && html.contains("Kertas nyangkut &#60;b&#62;"), "{html}");
        assert!(html.contains("id=\"status\" data-refresh=\"60\"") && html.contains("data-kini=\"1"));

        // kabar dari IT terbaca, tapi siapa dan aset apa tidak
        let hash = crate::auth::hash_token("t-admin");
        sqlx::query("INSERT INTO sesi (id_hash, pengguna_id, csrf_token) VALUES (?, 1, 'c')").bind(hash).execute(&u.db).await.unwrap();
        let aset: i64 = sqlx::query_scalar("SELECT id FROM aset").fetch_one(&u.db).await.unwrap();
        let tangani = format!("csrf=c&versi=1&status=dikerjakan&aset_id={aset}&teknisi_id=1&keterangan=Menunggu+roller");
        assert_eq!(kirim(alamat, "t-admin", "POST", "/tiket/1", &tangani.replace("csrf=c", "csrf=x")).await.0, 403);
        assert_eq!(kirim(alamat, "t-admin", "POST", "/tiket/1", &tangani).await.0, 303);
        let (_, html) = buka(&tiket).await;
        assert!(html.contains("Sedang dikerjakan") && html.contains("Menunggu roller") && !html.contains("PC-RAHASIA") && !html.contains("admin"));
        // halaman IT-nya
        for (jalur, isi) in [("/tiket", "Kertas nyangkut"), ("/tiket/1", &*tiket), (&format!("/aset/{aset}"), "Kertas nyangkut"), (&format!("/cabang/{}", u.medan), &*lama), ("/", "Tiket belum selesai")] {
            let (status, html) = minta(alamat, "t-admin", "GET", jalur).await;
            assert!(status == 200 && html.contains(isi), "{jalur}");
        }

        // BR-29: 10 laporan sejam per cabang; yang dicatat IT tidak dihitung
        for _ in 0..9 {
            assert_eq!(kirim(alamat, "", "POST", &lama, ISI).await.0, 303);
        }
        let (status, html) = kirim(alamat, "", "POST", &lama, ISI).await;
        assert!(status == 429 && html.contains("sudah terlalu banyak") && html.contains("printer kasir"));
        let dicatat = format!("csrf=c&cabang_id={}&pelapor=Rina&masalah=Tidak+bisa+nyala", u.medan);
        assert_eq!(kirim(alamat, "t-admin", "POST", "/tiket/baru", &dicatat).await.0, 303);

        // link diganti, dimatikan, atau cabangnya nonaktif → tidak berlaku; halaman status tetap terbuka
        let baru = link("cabang.link_laporan").await;
        assert_eq!((buka(&lama).await.0, kirim(alamat, "", "POST", &lama, ISI).await.0, buka(&baru).await.0), (404, 404, 200));
        sqlx::query("UPDATE cabang SET aktif = 0 WHERE id = ?").bind(u.medan).execute(&u.db).await.unwrap();
        assert_eq!((buka(&baru).await.0, buka(&tiket).await.0), (404, 200));
        assert_eq!((link("cabang.matikan_link").await.as_str(), buka(&tiket).await.0), ("/lapor/", 200));
        let bocor: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE detail LIKE '%' || ? || '%'").bind(&tiket[13..]).fetch_one(&u.db).await.unwrap();
        assert_eq!(bocor, 0);
    }

    #[tokio::test]
    async fn aset_statis_berversi() {
        // CSS lama di cache browser (Cloudflare memaksa max-age) membuat centang di daftar aset tertutup link baris
        let r = super::galat(axum::http::StatusCode::NOT_FOUND, "x", "y");
        let html = String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
        assert!(html.contains(&format!("/static/css/app.css?v={}", crate::VERSI)), "{html}");
    }
}
