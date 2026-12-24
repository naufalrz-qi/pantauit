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
use crate::{agent, aktivitas, aset, audit, backup, beranda, impor, klien, pengguna, remote};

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
        .route("/aset/{id}/remote", get(remote::halaman_remote))
        .route("/aset/{id}/remote/ws", get(remote::ws))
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
        .route("/cabang/{id}/kode", post(klien::buat_ulang_kode))
        .route("/pengguna", get(pengguna::daftar))
        .route("/pengguna/baru", get(pengguna::form_baru).post(pengguna::tambah))
        .route("/pengguna/{id}", get(pengguna::form_ubah).post(pengguna::ubah))
        .route("/audit", get(audit::daftar))
        .route("/backup", get(backup::daftar).post(backup::unduh_sekarang))
        .route("/backup/pulihkan", post(backup::restore).layer(DefaultBodyLimit::max(backup::BATAS_BODY)))
        .route("/backup/{nama}", get(backup::unduh))
        .route("/api/agent/daftar", post(agent::daftar).layer(DefaultBodyLimit::max(pantauit_shared::BATAS_BODY)))
        .route("/api/agent/lapor", post(agent::lapor).layer(DefaultBodyLimit::max(pantauit_shared::BATAS_BODY)))
        .route("/api/agent/remote", get(remote::tunggu))
        .route("/api/agent/remote/{sesi}/layar", post(remote::layar).layer(DefaultBodyLimit::max(remote::BATAS_LAYAR)))
        .route("/api/agent/remote/{sesi}/masukan", get(remote::masukan))
        .route("/api/agent/remote/{sesi}/akhir", post(remote::akhir).layer(DefaultBodyLimit::max(pantauit_shared::BATAS_BODY)))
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
        return galat(StatusCode::FORBIDDEN, "Permintaan ditolak", "Formulir ini harus dikirim dari halaman PantauIT sendiri.");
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
        let kirim = format!(
            "{metode} {jalur} HTTP/1.1\r\nHost: x\r\nCookie: sesi={token}\r\nConnection: close\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 0\r\n\r\n"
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
        for r in rute.iter().filter(|r| !r.starts_with("/api/") && **r != "/login" && !r.ends_with("template.csv")) {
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
        for r in rahasia.iter().chain(&["7.654.321", "sandi-wifi-rahasia", "987654321", "/ubah", "/aktivitas/baru", "/cabang/"]) {
            assert!(!html.contains(r), "{r} bocor");
        }
        assert_eq!(minta(alamat, "t-cabang", "GET", &format!("/aset/{denpasar}")).await.0, 404);
        assert_eq!(minta(alamat, "t-cabang", "GET", &format!("/aktivitas/{}", u.denpasar)).await.0, 404);
        for jalur in ["/", "/beranda/fragmen", "/aset", "/aset?q=PC", "/aktivitas", &format!("/aset?cabang={}", u.denpasar), &format!("/aktivitas?cabang={}", u.denpasar)] {
            let (status, html) = minta(alamat, "t-cabang", "GET", jalur).await;
            assert!(status == 200 && !html.contains("Denpasar") && !html.contains("DENPASAR"), "{jalur}");
            assert!(!html.contains("/cabang/") && !html.contains("href=\"/klien\"") && !html.contains("/aset/baru"), "{jalur}");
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

    #[tokio::test]
    async fn aset_statis_berversi() {
        // CSS lama di cache browser (Cloudflare memaksa max-age) membuat centang di daftar aset tertutup link baris
        let r = super::galat(axum::http::StatusCode::NOT_FOUND, "x", "y");
        let html = String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
        assert!(html.contains(&format!("/static/css/app.css?v={}", crate::VERSI)), "{html}");
    }

    /// FR-20: browser lewat WebSocket sungguhan, agent lewat HTTP seperti `agent/src/remote.rs`.
    #[tokio::test]
    async fn remote() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::{connect_async, tungstenite::{Message, client::IntoClientRequest}};

        let u = siapkan().await;
        let pc = crate::aset::simpan(&u.db, &u.admin, None, &data("PC-KASIR", u.medan)).await.unwrap();
        for (jenis, token) in [("agent", "tok"), ("sesi", "t-admin")] {
            let hash = crate::auth::hash_token(token);
            let sql = if jenis == "agent" {
                "INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, status_koneksi) VALUES (?2, ?1, 1, 'PC', 'Windows 11 Pro', '1.4.0', 'online')"
            } else {
                "INSERT INTO sesi (id_hash, pengguna_id, csrf_token) VALUES (?1, 1, ?2)"
            };
            sqlx::query(sql).bind(hash).bind(pc).execute(&u.db).await.unwrap();
        }
        let alamat = nyalakan(&u).await;
        let sambung = async |asal: &str| {
            let mut r = format!("ws://{alamat}/aset/{pc}/remote/ws").into_client_request().unwrap();
            r.headers_mut().insert("cookie", "sesi=t-admin".parse().unwrap());
            r.headers_mut().insert("origin", asal.parse().unwrap());
            connect_async(r).await.map(|x| x.0)
        };
        let agent = async |metode: &str, jalur: &str, isi: &str| {
            let kirim = format!(
                "{metode} /api/agent/remote{jalur} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer tok\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{isi}",
                isi.len()
            );
            let mut s = tokio::net::TcpStream::connect(alamat).await.unwrap();
            s.write_all(kirim.as_bytes()).await.unwrap();
            let mut balasan = String::new();
            s.read_to_string(&mut balasan).await.unwrap();
            let (kepala, isi) = balasan.split_once("\r\n\r\n").unwrap();
            (kepala[9..12].parse::<u16>().unwrap(), isi.to_owned())
        };
        let teks = |m: Option<Result<Message, _>>| match m {
            Some(Ok(Message::Text(t))) => t.to_string(),
            m => panic!("{m:?}"),
        };
        let asal = format!("http://{alamat}");

        assert!(minta(alamat, "t-admin", "GET", &format!("/aset/{pc}")).await.1.contains(&format!("/aset/{pc}/remote")));
        assert_eq!(minta(alamat, "t-admin", "GET", &format!("/aset/{pc}/remote")).await.0, 200);
        assert_eq!(minta(alamat, "", "GET", "/api/agent/remote").await.0, 401); // tanpa token agent
        assert!(sambung("https://jahat.test").await.is_err());

        // agent sudah menunggu sebelum ada yang meminta
        let (minta_remote, ws) = tokio::join!(agent("GET", "", ""), async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            sambung(&asal).await.unwrap()
        });
        let mut ws = ws;
        assert_eq!(minta_remote.0, 200);
        let m: pantauit_shared::MintaRemote = serde_json::from_str(&minta_remote.1).unwrap();
        assert_eq!(m.nama, "Admin");
        let abaikan_ping = async |ws: &mut tokio_tungstenite::WebSocketStream<_>| loop {
            match ws.next().await {
                Some(Ok(Message::Ping(_))) => {}
                m => return m,
            }
        };
        assert_eq!(teks(abaikan_ping(&mut ws).await), r#"{"izin":true}"#);

        // satu perangkat, satu remote
        let mut kedua = sambung(&asal).await.unwrap();
        assert!(teks(abaikan_ping(&mut kedua).await).contains("sedang di-remote oleh Admin"));

        // sebelum ada gambar (belum diizinkan) ketikan dibuang; sesudahnya diteruskan, isi yang bukan masukan tidak
        let kunci = |vk: u8| Message::text(format!(r#"{{"t":"kunci","vk":{vk},"turun":true}}"#));
        ws.send(kunci(65)).await.unwrap();
        assert_eq!(agent("POST", &format!("/{}/layar", m.sesi), "gambar-1").await.0, 204);
        assert!(matches!(abaikan_ping(&mut ws).await, Some(Ok(Message::Binary(b))) if b.as_ref() == b"gambar-1"));
        ws.send(Message::text("ok")).await.unwrap();
        ws.send(Message::text("{\"t\":\"jalankan\"}")).await.unwrap();
        ws.send(kunci(66)).await.unwrap();
        let (status, isi) = agent("GET", &format!("/{}/masukan", m.sesi), "").await;
        assert_eq!((status, isi.as_str()), (200, r#"[{"t":"kunci","vk":66,"turun":true}]"#));

        // kunci sesi yang salah tidak bisa apa-apa
        assert_eq!(agent("POST", "/salah/layar", "x").await.0, 410);
        assert_eq!(agent("GET", "/salah/masukan", "").await.0, 410);

        assert_eq!(agent("POST", &format!("/{}/akhir", m.sesi), "\"diakhiri\"").await.0, 204);
        assert_eq!(teks(abaikan_ping(&mut ws).await), r#"{"akhir":"Diakhiri orang di perangkat itu."}"#);
        assert_eq!(agent("POST", &format!("/{}/layar", m.sesi), "gambar-2").await.0, 410);
        let audit: Vec<String> = sqlx::query_scalar("SELECT aksi || coalesce(' ' || json_extract(detail, '$.hasil'), '') FROM audit_log WHERE aksi LIKE 'remote.%' ORDER BY id")
            .fetch_all(&u.db)
            .await
            .unwrap();
        assert_eq!(audit, ["remote.mulai", "remote.selesai Diakhiri orang di perangkat itu."]);
    }
}
