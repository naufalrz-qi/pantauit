//! FR-02 dan FR-16: kelola pengguna, dan apa saja yang boleh dilihat Viewer. Hanya Superadmin.

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use serde_json::{Map, Value, json};
use sqlx::{SqliteConnection, SqlitePool};

use crate::audit::{self, Audit};
use crate::auth::{Sesi, hash_password, label_peran};
use crate::web::{Gagal, Isian, QueryTersimpan, gagal_server, halaman, id_url, isian, tak_ada};

pub fn username_valid(u: &str) -> bool {
    (3..=30).contains(&u.len()) && u.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_')
}

// ---------- Daftar ----------

struct Baris {
    id: i64,
    nama: String,
    username: String,
    peran: String,
    aktif: bool,
    /// klien dan cabang yang boleh dilihat; None = semua
    akses: Option<String>,
}

impl Baris {
    fn peran(&self) -> &'static str {
        label_peran(&self.peran)
    }
}

#[derive(Template)]
#[template(path = "pengguna.html")]
struct HalamanDaftar {
    menu: &'static str,
    sesi: Sesi,
    baris: Vec<Baris>,
    tersimpan: bool,
}

pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    let hasil: sqlx::Result<Vec<(i64, String, String, String, bool, Option<String>)>> = sqlx::query_as(
        "SELECT p.id, p.nama, p.username, iif(p.viewer IS NULL, p.peran, 'viewer'), p.aktif = 1,
                CASE WHEN p.viewer = 'terbatas' THEN concat_ws(', ',
                  (SELECT group_concat(k.nama, ', ' ORDER BY k.nama) FROM pengguna_klien pk JOIN klien k ON k.id = pk.klien_id WHERE pk.pengguna_id = p.id),
                  (SELECT group_concat(c.nama, ', ' ORDER BY c.nama) FROM pengguna_cabang pc JOIN cabang c ON c.id = pc.cabang_id WHERE pc.pengguna_id = p.id)) END
         FROM pengguna p
         ORDER BY p.aktif DESC, p.nama",
    )
    .fetch_all(&db)
    .await;
    match hasil {
        Ok(rows) => {
            let baris = rows
                .into_iter()
                .map(|(id, nama, username, peran, aktif, akses)| Baris { id, nama, username, peran, aktif, akses })
                .collect();
            halaman(StatusCode::OK, HalamanDaftar { menu: "pengguna", sesi, baris, tersimpan: q.tersimpan.is_some() })
        }
        Err(e) => gagal_server(e),
    }
}

// ---------- Form tambah/ubah ----------

#[derive(Default)]
pub struct Data {
    pub username: String,
    pub nama: String,
    /// "superadmin", "it", atau "viewer"
    pub peran: String,
    pub aktif: bool,
    /// Kosong saat mengubah = password tidak diganti.
    pub password: String,
    /// BR-04, hanya untuk Viewer: true = hanya `klien` (semua cabangnya) dan `cabang` di bawah; false = semua klien.
    pub terbatas: bool,
    pub klien: Vec<i64>,
    pub cabang: Vec<i64>,
    /// IP address, MAC, dan hostname. Superadmin selalu boleh.
    pub lihat_jaringan: bool,
    /// Superadmin dan IT selalu boleh, karena IT mengisi harganya.
    pub lihat_harga: bool,
}

fn dari_isian(f: &Isian) -> Data {
    let daftar = |kunci: &str| f.iter().filter(|(k, _)| k == kunci).filter_map(|(_, v)| v.parse().ok()).collect();
    let dicentang = |kunci: &str| isian(f, kunci) == "1";
    // Isian peran lain tetap terkirim walau tersembunyi, jadi dipilih menurut peran. Viewer: tidak dicentang = tertutup.
    let viewer = isian(f, "peran") == "viewer";
    Data {
        username: isian(f, "username").trim().to_lowercase(),
        nama: isian(f, "nama").trim().to_owned(),
        peran: isian(f, "peran").to_owned(),
        aktif: isian(f, "status") != "nonaktif",
        password: isian(f, "password").to_owned(),
        terbatas: isian(f, "cakupan") != "semua",
        klien: daftar("klien"),
        cabang: daftar("cabang"),
        lihat_jaringan: if viewer { dicentang("lihat_jaringan") } else { !dicentang("tutup_jaringan") },
        lihat_harga: !viewer || dicentang("lihat_harga"),
    }
}

struct Pilihan {
    id: i64,
    nama: String,
    aktif: bool,
    dipilih: bool,
}

#[derive(Template)]
#[template(path = "pengguna-form.html")]
struct HalamanForm {
    menu: &'static str,
    sesi: Sesi,
    /// None = tambah pengguna baru.
    id: Option<i64>,
    d: Data,
    /// klien dan cabang-cabangnya, untuk akses Viewer
    klien: Vec<(Pilihan, Vec<Pilihan>)>,
    /// Kolom yang salah ("nama", "username", "password", "umum") dan pesannya.
    err_kolom: &'static str,
    err_pesan: &'static str,
}

async fn tampil_form(db: &SqlitePool, sesi: Sesi, id: Option<i64>, d: Data, err: (&'static str, &'static str)) -> Response {
    let hasil: sqlx::Result<Vec<(i64, String, bool, Option<i64>, Option<String>, Option<bool>)>> = sqlx::query_as(
        "SELECT k.id, k.nama, k.aktif = 1, c.id, c.nama, c.aktif = 1
         FROM klien k LEFT JOIN cabang c ON c.klien_id = k.id ORDER BY k.nama, k.id, c.nama",
    )
    .fetch_all(db)
    .await;
    match hasil {
        Ok(rows) => {
            let mut klien: Vec<(Pilihan, Vec<Pilihan>)> = Vec::new();
            for (id, nama, aktif, cabang_id, cabang, cabang_aktif) in rows {
                if klien.last().is_none_or(|k| k.0.id != id) {
                    klien.push((Pilihan { id, nama, aktif, dipilih: d.klien.contains(&id) }, Vec::new()));
                }
                if let (Some(k), Some(id), Some(nama), Some(aktif)) = (klien.last_mut(), cabang_id, cabang, cabang_aktif) {
                    k.1.push(Pilihan { id, nama, aktif, dipilih: d.cabang.contains(&id) });
                }
            }
            let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
            halaman(status, HalamanForm { menu: "pengguna", sesi, id, d, klien, err_kolom: err.0, err_pesan: err.1 })
        }
        Err(e) => gagal_server(e),
    }
}

pub async fn form_baru(State(db): State<SqlitePool>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    tampil_form(&db, sesi, None, Data { peran: "it".into(), aktif: true, lihat_jaringan: true, lihat_harga: true, ..Default::default() }, ("", "")).await
}

pub async fn form_ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    let id = match id_url(&id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    match muat(&db, id).await {
        Ok(Some(d)) => tampil_form(&db, sesi, Some(id), d, ("", "")).await,
        Ok(None) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

async fn muat(db: &SqlitePool, id: i64) -> sqlx::Result<Option<Data>> {
    let p: Option<(String, String, bool)> =
        sqlx::query_as("SELECT username, nama, aktif = 1 FROM pengguna WHERE id = ?").bind(id).fetch_optional(db).await?;
    let Some((username, nama, aktif)) = p else { return Ok(None) };
    let a = akses(&mut *db.acquire().await?, id).await?;
    Ok(Some(Data {
        username,
        nama,
        peran: a.peran,
        aktif,
        password: String::new(),
        terbatas: a.terbatas,
        klien: a.klien,
        cabang: a.cabang,
        lihat_jaringan: a.lihat_jaringan,
        lihat_harga: a.lihat_harga,
    }))
}

/// Peran dan akses yang tersimpan, untuk form dan untuk audit (sebelum dan sesudah).
struct Akses {
    peran: String,
    terbatas: bool,
    klien: Vec<i64>,
    cabang: Vec<i64>,
    lihat_jaringan: bool,
    lihat_harga: bool,
}

async fn akses(c: &mut SqliteConnection, id: i64) -> sqlx::Result<Akses> {
    let (peran, terbatas, lihat_jaringan, lihat_harga) = sqlx::query_as(
        "SELECT iif(viewer IS NULL, peran, 'viewer'), viewer IS 'terbatas', lihat_jaringan = 1, lihat_harga = 1 FROM pengguna WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let klien = sqlx::query_scalar("SELECT klien_id FROM pengguna_klien WHERE pengguna_id = ? ORDER BY 1").bind(id).fetch_all(&mut *c).await?;
    let cabang = sqlx::query_scalar("SELECT cabang_id FROM pengguna_cabang WHERE pengguna_id = ? ORDER BY 1").bind(id).fetch_all(&mut *c).await?;
    Ok(Akses { peran, terbatas, klien, cabang, lihat_jaringan, lihat_harga })
}

pub async fn tambah(State(db): State<SqlitePool>, sesi: Sesi, Form(f): Form<Isian>) -> Response {
    proses(&db, sesi, None, f).await
}

pub async fn ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<Isian>) -> Response {
    match id_url(&id) {
        Ok(id) => proses(&db, sesi, Some(id), f).await,
        Err(r) => r,
    }
}

async fn proses(db: &SqlitePool, sesi: Sesi, id: Option<i64>, f: Isian) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(isian(&f, "csrf"))) {
        return r;
    }
    let d = dari_isian(&f);
    match simpan(db, &sesi, id, &d).await {
        Ok(_) => Redirect::to("/pengguna?tersimpan=1").into_response(),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(db, sesi, id, Data { password: String::new(), ..d }, (kolom, pesan)).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

// ---------- Simpan ----------

/// Tambah (`id` None) atau ubah pengguna, termasuk akses Viewer, dalam satu transaction (NFR-04).
/// Username tidak bisa diubah setelah dibuat.
pub async fn simpan(db: &SqlitePool, pelaku: &Sesi, id: Option<i64>, d: &Data) -> Result<i64, Gagal> {
    let jumlah = |s: &str| s.chars().count();
    if !(1..=100).contains(&jumlah(&d.nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if id.is_none() && !username_valid(&d.username) {
        return Err(Gagal::Isian("username", "Username 3–30 karakter: huruf kecil, angka, titik, atau garis bawah"));
    }
    // di tabel: Viewer = peran 'it' dengan kolom viewer terisi (migration 0004)
    let (peran, viewer) = match d.peran.as_str() {
        "superadmin" => ("superadmin", None),
        "it" => ("it", None),
        "viewer" => ("it", Some(if d.terbatas { "terbatas" } else { "semua" })),
        _ => return Err(Gagal::Isian("umum", "Pilih peran Superadmin, IT, atau Viewer.")),
    };
    let lihat_jaringan = d.lihat_jaringan || peran == "superadmin";
    let lihat_harga = d.lihat_harga || viewer.is_none();
    let reset = !d.password.is_empty();
    if (id.is_none() || reset) && jumlah(&d.password) < 10 {
        return Err(Gagal::Isian("password", "Password minimal 10 karakter"));
    }
    // Hash di thread ini: ~50 ms, hanya dari form Superadmin. Login memakai spawn_blocking karena terbuka untuk umum.
    let hash = reset.then(|| hash_password(&d.password));

    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (id, lama) = match id {
        None => {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO pengguna (username, nama, password_hash, peran, viewer, lihat_jaringan, lihat_harga) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(&d.username)
            .bind(&d.nama)
            .bind(&hash)
            .bind(peran)
            .bind(viewer)
            .bind(lihat_jaringan)
            .bind(lihat_harga)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Gagal::unik(e, "username", "Username sudah dipakai"))?;
            (id, None)
        }
        Some(id) => {
            let lama: Option<(String, bool)> =
                sqlx::query_as("SELECT nama, aktif = 1 FROM pengguna WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
            let (nama, aktif) = lama.ok_or(Gagal::TidakAda)?;
            let lama = (nama, aktif, akses(&mut tx, id).await?);
            sqlx::query(
                "UPDATE pengguna SET nama = ?, peran = ?, viewer = ?, lihat_jaringan = ?, lihat_harga = ?, aktif = ?,
                        password_hash = coalesce(?, password_hash),
                        updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 WHERE id = ?",
            )
            .bind(&d.nama)
            .bind(peran)
            .bind(viewer)
            .bind(lihat_jaringan)
            .bind(lihat_harga)
            .bind(d.aktif)
            .bind(&hash)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            (id, Some(lama))
        }
    };

    sqlx::query("DELETE FROM pengguna_klien WHERE pengguna_id = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM pengguna_cabang WHERE pengguna_id = ?").bind(id).execute(&mut *tx).await?;
    if viewer == Some("terbatas") {
        // Klien dan cabang yang tidak ada diabaikan, bukan error.
        for k in &d.klien {
            sqlx::query("INSERT OR IGNORE INTO pengguna_klien (pengguna_id, klien_id) SELECT ?, id FROM klien WHERE id = ?")
                .bind(id)
                .bind(k)
                .execute(&mut *tx)
                .await?;
        }
        // cabang yang kliennya sudah dipilih tidak perlu dicatat lagi
        for c in &d.cabang {
            sqlx::query(
                "INSERT OR IGNORE INTO pengguna_cabang (pengguna_id, cabang_id)
                 SELECT ?1, id FROM cabang WHERE id = ?2 AND klien_id NOT IN (SELECT klien_id FROM pengguna_klien WHERE pengguna_id = ?1)",
            )
            .bind(id)
            .bind(c)
            .execute(&mut *tx)
            .await?;
        }
    }
    let baru = akses(&mut tx, id).await?;
    if baru.terbatas && baru.klien.is_empty() && baru.cabang.is_empty() {
        return Err(Gagal::Isian("akses", "Centang minimal satu klien atau cabang, atau pilih Semua klien."));
    }

    // BR-07, AC-02.4. Return tanpa commit = semua perubahan di atas dibatalkan.
    let superadmin: i64 = sqlx::query_scalar("SELECT count(*) FROM pengguna WHERE peran = 'superadmin' AND aktif = 1")
        .fetch_one(&mut *tx)
        .await?;
    if superadmin == 0 {
        return Err(Gagal::Isian("umum", "Minimal harus ada 1 Superadmin aktif."));
    }

    // Password direset atau akun dinonaktifkan → pengguna harus login ulang (kecuali sesi Superadmin yang sedang menyimpan).
    if reset && lama.is_some() || !d.aktif {
        sqlx::query("DELETE FROM sesi WHERE pengguna_id = ? AND id_hash <> ?")
            .bind(id)
            .bind(&pelaku.id_hash)
            .execute(&mut *tx)
            .await?;
    }

    let mut detail = Map::new();
    let mut ubah = |kolom: &str, nilai: Value| {
        detail.insert(kolom.to_owned(), nilai);
    };
    match &lama {
        None => {
            ubah("username", json!(d.username));
            ubah("peran", json!(d.peran));
            if baru.terbatas {
                for (kolom, isi) in [("klien", &baru.klien), ("cabang", &baru.cabang)] {
                    if !isi.is_empty() {
                        ubah(kolom, json!([[], isi]));
                    }
                }
            }
            if d.peran != "superadmin" {
                ubah("lihat_jaringan", json!(baru.lihat_jaringan));
                ubah("lihat_harga", json!(baru.lihat_harga));
            }
        }
        Some((nama, aktif, lama)) => {
            for (kolom, a, b) in [
                ("nama", json!(nama), json!(d.nama)),
                ("peran", json!(lama.peran), json!(baru.peran)),
                ("aktif", json!(aktif), json!(d.aktif)),
                ("terbatas", json!(lama.terbatas), json!(baru.terbatas)),
                ("klien", json!(lama.klien), json!(baru.klien)),
                ("cabang", json!(lama.cabang), json!(baru.cabang)),
                ("lihat_jaringan", json!(lama.lihat_jaringan), json!(baru.lihat_jaringan)),
                ("lihat_harga", json!(lama.lihat_harga), json!(baru.lihat_harga)),
            ] {
                if a != b {
                    ubah(kolom, json!([a, b]));
                }
            }
            if reset {
                ubah("password", json!("direset"));
            }
        }
    }
    if lama.is_none() || !detail.is_empty() {
        audit::catat(
            &mut *tx,
            Audit {
                pengguna_id: Some(pelaku.pengguna_id),
                aksi: if lama.is_none() { "pengguna.buat" } else { "pengguna.ubah" },
                objek_tipe: Some("pengguna"),
                objek_id: Some(id),
                detail: Some(Value::Object(detail)),
                ip: pelaku.ip.as_deref(),
                ..Default::default()
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(id)
}

#[cfg(test)]
mod tes {
    use super::*;

    async fn siapkan() -> (SqlitePool, Sesi) {
        let db = crate::buka_db("sqlite::memory:").await.unwrap();
        sqlx::query("INSERT INTO pengguna (id, username, nama, password_hash, peran) VALUES (1, 'admin', 'Admin', 'x', 'superadmin')")
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO klien (id, nama) VALUES (1, 'Klien A'), (2, 'Klien B')").execute(&db).await.unwrap();
        let admin = Sesi {
            id_hash: "sesi-admin".into(),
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
        (db, admin)
    }

    fn data(username: &str, peran: &str) -> Data {
        Data {
            username: username.into(),
            nama: "Sari".into(),
            peran: peran.into(),
            aktif: true,
            password: "password-panjang".into(),
            lihat_jaringan: true,
            lihat_harga: true,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn username_kembar_ditolak() {
        let (db, admin) = siapkan().await;
        simpan(&db, &admin, None, &data("sari", "it")).await.unwrap();
        // AC-02.5: "Sari" dibaca sebagai "sari"
        let isian: Isian = vec![("username".into(), " Sari ".into())];
        let d = Data { username: dari_isian(&isian).username, ..data("", "it") };
        assert!(matches!(simpan(&db, &admin, None, &d).await, Err(Gagal::Isian("username", "Username sudah dipakai"))));
    }

    #[tokio::test]
    async fn minimal_satu_superadmin() {
        let (db, admin) = siapkan().await;
        let admin_data = |peran: &str, aktif| Data { nama: "Admin".into(), password: String::new(), aktif, ..data("admin", peran) };
        // AC-02.4: menonaktifkan diri / turun jadi IT saat jadi satu-satunya Superadmin
        let pesan = Err::<i64, _>(("umum", "Minimal harus ada 1 Superadmin aktif."));
        for d in [admin_data("superadmin", false), admin_data("it", true)] {
            let hasil = simpan(&db, &admin, Some(1), &d).await.map_err(|e| match e {
                Gagal::Isian(k, p) => (k, p),
                e => panic!("{e:?}"),
            });
            assert_eq!(hasil, pesan);
        }
        let masih: (String, bool) = sqlx::query_as("SELECT peran, aktif = 1 FROM pengguna WHERE id = 1").fetch_one(&db).await.unwrap();
        assert_eq!(masih, ("superadmin".into(), true), "perubahan harus dibatalkan");
        // Ada Superadmin lain → boleh
        simpan(&db, &admin, None, &data("kepala", "superadmin")).await.unwrap();
        simpan(&db, &admin, Some(1), &admin_data("it", true)).await.unwrap();
    }

    #[tokio::test]
    async fn akses_viewer() {
        let (db, admin) = siapkan().await;
        sqlx::query(
            "INSERT INTO cabang (id, klien_id, nama, utc_offset_menit, kode_pendaftaran)
             VALUES (1, 1, 'Medan', 420, 'AAAABBBBCCCC'), (2, 1, 'Binjai', 420, 'AAAABBBBCCCD'), (3, 2, 'Denpasar', 480, 'AAAABBBBCCCE'), (4, 2, 'Ubud', 480, 'AAAABBBBCCCF')",
        )
        .execute(&db)
        .await
        .unwrap();
        let isi = |id| {
            let db = db.clone();
            async move { muat(&db, id).await.unwrap().unwrap() }
        };
        let viewer = |klien: &[i64], cabang: &[i64]| Data {
            terbatas: true,
            klien: klien.to_vec(),
            cabang: cabang.to_vec(),
            lihat_jaringan: false,
            lihat_harga: false,
            password: String::new(),
            ..data("bos", "viewer")
        };
        // Terbatas tanpa pilihan (atau pilihannya tidak ada) ditolak, tidak diam-diam jadi "semua klien"
        for d in [viewer(&[], &[]), viewer(&[99], &[99])] {
            let d = Data { password: "password-panjang".into(), ..d };
            assert!(matches!(simpan(&db, &admin, None, &d).await, Err(Gagal::Isian("akses", _))));
        }
        // Klien A penuh + Denpasar saja; Medan sudah tercakup Klien A
        let id = simpan(&db, &admin, None, &Data { password: "password-panjang".into(), ..viewer(&[1, 99], &[1, 3]) }).await.unwrap();
        let d = isi(id).await;
        assert_eq!((d.peran.as_str(), d.terbatas, d.klien, d.cabang), ("viewer", true, vec![1], vec![3]));
        assert!(!d.lihat_jaringan && !d.lihat_harga);
        // Jadi IT → pembatasan dihapus, harga selalu terlihat, data jaringan tetap sesuai pilihan
        simpan(&db, &admin, Some(id), &Data { peran: "it".into(), ..viewer(&[1], &[3]) }).await.unwrap();
        let d = isi(id).await;
        assert_eq!((d.peran.as_str(), d.terbatas, d.klien.len(), d.cabang.len()), ("it", false, 0, 0));
        assert!(!d.lihat_jaringan && d.lihat_harga);
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'pengguna.ubah'").fetch_one(&db).await.unwrap();
        assert_eq!(detail, r#"{"cabang":[[3],[]],"klien":[[1],[]],"lihat_harga":[false,true],"peran":["viewer","it"],"terbatas":[true,false]}"#);
        // Superadmin terakhir tidak bisa turun jadi Viewer
        let d = Data { terbatas: false, ..viewer(&[], &[]) };
        assert!(matches!(simpan(&db, &admin, Some(1), &d).await, Err(Gagal::Isian("umum", _))));
    }

    #[test]
    fn isian_viewer_tertutup_sejak_awal() {
        let isian = |x: &[(&str, &str)]| -> Data { dari_isian(&x.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()) };
        // form tanpa centang apa pun
        let d = isian(&[("peran", "viewer")]);
        assert!(d.terbatas && !d.lihat_jaringan && !d.lihat_harga);
        let d = isian(&[("peran", "viewer"), ("cakupan", "semua"), ("lihat_harga", "1"), ("tutup_jaringan", "1")]);
        assert!(!d.terbatas && !d.lihat_jaringan && d.lihat_harga);
        // centang milik Viewer yang ikut terkirim tidak berpengaruh ke IT
        assert!(isian(&[("peran", "it")]).lihat_jaringan);
        assert!(!isian(&[("peran", "it"), ("tutup_jaringan", "1"), ("lihat_jaringan", "1")]).lihat_jaringan);
    }

    #[tokio::test]
    async fn reset_password_mengakhiri_sesi() {
        let (db, admin) = siapkan().await;
        let id = simpan(&db, &admin, None, &data("budi", "it")).await.unwrap();
        sqlx::query("INSERT INTO sesi (id_hash, pengguna_id, csrf_token) VALUES ('sesi-budi', ?, 'c')").bind(id).execute(&db).await.unwrap();
        simpan(&db, &admin, Some(id), &Data { password: "rahasia-baru-123".into(), ..data("budi", "it") }).await.unwrap();
        let sesi: i64 = sqlx::query_scalar("SELECT count(*) FROM sesi").fetch_one(&db).await.unwrap();
        assert_eq!(sesi, 0);
        let bocor: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE detail LIKE '%rahasia%' OR detail LIKE '%argon%'")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(bocor, 0, "AC-09.4");
    }

    #[test]
    fn cek_username() {
        assert!(username_valid("sari.l_2"));
        assert!(!username_valid("Sari"));
        assert!(!username_valid("ab"));
        assert!(!username_valid("sari lestari"));
    }
}
