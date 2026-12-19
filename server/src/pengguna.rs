//! FR-02: kelola pengguna dan pembatasan klien. Hanya Superadmin.

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use serde_json::{Map, Value, json};
use sqlx::SqlitePool;

use crate::audit::{self, Audit};
use crate::auth::{Sesi, hash_password};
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
    klien: Option<String>,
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
        "SELECT p.id, p.nama, p.username, p.peran, p.aktif = 1, group_concat(k.nama, ', ' ORDER BY k.nama)
         FROM pengguna p
         LEFT JOIN pengguna_klien pk ON pk.pengguna_id = p.id
         LEFT JOIN klien k ON k.id = pk.klien_id
         GROUP BY p.id
         ORDER BY p.aktif DESC, p.nama",
    )
    .fetch_all(&db)
    .await;
    match hasil {
        Ok(rows) => {
            let baris = rows
                .into_iter()
                .map(|(id, nama, username, peran, aktif, klien)| Baris { id, nama, username, peran, aktif, klien })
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
    pub peran: String,
    pub aktif: bool,
    /// Kosong saat mengubah = password tidak diganti.
    pub password: String,
    /// Klien yang boleh diakses; kosong = semua klien (BR-04). Diabaikan untuk Superadmin.
    pub klien: Vec<i64>,
}

fn dari_isian(f: &Isian) -> Data {
    Data {
        username: isian(f, "username").trim().to_lowercase(),
        nama: isian(f, "nama").trim().to_owned(),
        peran: isian(f, "peran").to_owned(),
        aktif: isian(f, "status") != "nonaktif",
        password: isian(f, "password").to_owned(),
        klien: f.iter().filter(|(k, _)| k == "klien").filter_map(|(_, v)| v.parse().ok()).collect(),
    }
}

struct PilihanKlien {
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
    klien: Vec<PilihanKlien>,
    /// Kolom yang salah ("nama", "username", "password", "umum") dan pesannya.
    err_kolom: &'static str,
    err_pesan: &'static str,
}

async fn tampil_form(db: &SqlitePool, sesi: Sesi, id: Option<i64>, d: Data, err: (&'static str, &'static str)) -> Response {
    let hasil: sqlx::Result<Vec<(i64, String, bool)>> =
        sqlx::query_as("SELECT id, nama, aktif = 1 FROM klien ORDER BY nama").fetch_all(db).await;
    match hasil {
        Ok(rows) => {
            let klien = rows
                .into_iter()
                .map(|(id, nama, aktif)| PilihanKlien { id, nama, aktif, dipilih: d.klien.contains(&id) })
                .collect();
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
    tampil_form(&db, sesi, None, Data { peran: "it".into(), aktif: true, ..Default::default() }, ("", "")).await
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
    let p: Option<(String, String, String, bool)> =
        sqlx::query_as("SELECT username, nama, peran, aktif = 1 FROM pengguna WHERE id = ?").bind(id).fetch_optional(db).await?;
    let klien: Vec<i64> = sqlx::query_scalar("SELECT klien_id FROM pengguna_klien WHERE pengguna_id = ?").bind(id).fetch_all(db).await?;
    Ok(p.map(|(username, nama, peran, aktif)| Data { username, nama, peran, aktif, password: String::new(), klien }))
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

/// Tambah (`id` None) atau ubah pengguna, termasuk pembatasan klien, dalam satu transaction (NFR-04).
/// Username tidak bisa diubah setelah dibuat.
pub async fn simpan(db: &SqlitePool, pelaku: &Sesi, id: Option<i64>, d: &Data) -> Result<i64, Gagal> {
    let jumlah = |s: &str| s.chars().count();
    if !(1..=100).contains(&jumlah(&d.nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if id.is_none() && !username_valid(&d.username) {
        return Err(Gagal::Isian("username", "Username 3–30 karakter: huruf kecil, angka, titik, atau garis bawah"));
    }
    if d.peran != "superadmin" && d.peran != "it" {
        return Err(Gagal::Isian("umum", "Pilih peran Superadmin atau IT."));
    }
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
                "INSERT INTO pengguna (username, nama, password_hash, peran) VALUES (?, ?, ?, ?) RETURNING id",
            )
            .bind(&d.username)
            .bind(&d.nama)
            .bind(&hash)
            .bind(&d.peran)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| Gagal::unik(e, "username", "Username sudah dipakai"))?;
            (id, None)
        }
        Some(id) => {
            let lama: Option<(String, String, bool)> = sqlx::query_as("SELECT nama, peran, aktif = 1 FROM pengguna WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
            let lama = lama.ok_or(Gagal::TidakAda)?;
            sqlx::query(
                "UPDATE pengguna SET nama = ?, peran = ?, aktif = ?, password_hash = coalesce(?, password_hash),
                        updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 WHERE id = ?",
            )
            .bind(&d.nama)
            .bind(&d.peran)
            .bind(d.aktif)
            .bind(&hash)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            (id, Some(lama))
        }
    };

    let klien_sql = "SELECT klien_id FROM pengguna_klien WHERE pengguna_id = ? ORDER BY klien_id";
    let klien_lama: Vec<i64> = sqlx::query_scalar(klien_sql).bind(id).fetch_all(&mut *tx).await?;
    sqlx::query("DELETE FROM pengguna_klien WHERE pengguna_id = ?").bind(id).execute(&mut *tx).await?;
    if d.peran == "it" {
        for k in &d.klien {
            // Klien yang tidak ada diabaikan, bukan error.
            sqlx::query("INSERT OR IGNORE INTO pengguna_klien (pengguna_id, klien_id) SELECT ?, id FROM klien WHERE id = ?")
                .bind(id)
                .bind(k)
                .execute(&mut *tx)
                .await?;
        }
    }
    let klien_baru: Vec<i64> = sqlx::query_scalar(klien_sql).bind(id).fetch_all(&mut *tx).await?;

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
            if !klien_baru.is_empty() {
                ubah("klien", json!(klien_baru));
            }
        }
        Some((nama, peran, aktif)) => {
            if *nama != d.nama {
                ubah("nama", json!([nama, d.nama]));
            }
            if *peran != d.peran {
                ubah("peran", json!([peran, d.peran]));
            }
            if *aktif != d.aktif {
                ubah("aktif", json!([aktif, d.aktif]));
            }
            if klien_lama != klien_baru {
                ubah("klien", json!([klien_lama, klien_baru]));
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
            klien_boleh: None,
        };
        (db, admin)
    }

    fn data(username: &str, peran: &str) -> Data {
        Data { username: username.into(), nama: "Sari".into(), peran: peran.into(), aktif: true, password: "password-panjang".into(), klien: vec![] }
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
    async fn pembatasan_klien() {
        let (db, admin) = siapkan().await;
        let klien = |db: &SqlitePool, id| {
            let db = db.clone();
            async move { sqlx::query_scalar::<_, i64>("SELECT klien_id FROM pengguna_klien WHERE pengguna_id = ?").bind(id).fetch_all(&db).await.unwrap() }
        };
        let id = simpan(&db, &admin, None, &Data { klien: vec![1, 99], ..data("sari", "it") }).await.unwrap();
        assert_eq!(klien(&db, id).await, vec![1], "klien 99 tidak ada, diabaikan");
        // Jadi Superadmin → pembatasan dihapus
        simpan(&db, &admin, Some(id), &Data { klien: vec![1], password: String::new(), ..data("sari", "superadmin") }).await.unwrap();
        assert!(klien(&db, id).await.is_empty());
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'pengguna.ubah'").fetch_one(&db).await.unwrap();
        assert_eq!(detail, r#"{"klien":[[1],[]],"peran":["it","superadmin"]}"#);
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
