//! FR-23: hari libur. Selama itu jadwal pantau tidak berlaku, jadi aset yang mati tidak dianggap bermasalah (BR-27).

use std::collections::HashMap;

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;

use crate::aset::{Grup, panjang, pilihan_cabang, tanggal, waktu_lokal};
use crate::audit::{self, Audit};
use crate::auth::{FormCsrf, Sesi};
use crate::web::{Gagal, QueryTersimpan, gagal_server, halaman, id_url, tak_ada};

/// Libur yang sedang berlaku di satu cabang.
#[derive(Default)]
pub struct Berlaku {
    /// hari (bitmask) yang jadwalnya dicoret: hari ini, dan kemarin untuk jadwal yang lewat tengah malam
    pub dicoret: i64,
    /// nama liburnya, jika hari ini
    pub hari_ini: Option<String>,
}

/// Per id cabang. Cabang yang tidak sedang libur tidak ada di sini.
pub async fn berlaku(db: &SqlitePool, kini: i64) -> sqlx::Result<HashMap<i64, Berlaku>> {
    let rows: Vec<(i64, i64, String, bool, bool)> = sqlx::query_as(
        "SELECT c.id, c.utc_offset_menit, l.nama,
                date(?1, 'unixepoch', c.utc_offset_menit || ' minutes') BETWEEN l.mulai AND l.selesai AS hari_ini,
                date(?1 - 86400, 'unixepoch', c.utc_offset_menit || ' minutes') BETWEEN l.mulai AND l.selesai AS kemarin
         FROM libur l
         JOIN cabang c ON (l.klien_id IS NULL OR c.klien_id = l.klien_id) AND (l.cabang_id IS NULL OR c.id = l.cabang_id)
         WHERE hari_ini OR kemarin",
    )
    .bind(kini)
    .fetch_all(db)
    .await?;
    let mut hasil: HashMap<i64, Berlaku> = HashMap::new();
    for (cabang, offset, nama, hari_ini, kemarin) in rows {
        let (hari, _) = waktu_lokal(kini, offset);
        let b = hasil.entry(cabang).or_default();
        if hari_ini {
            b.dicoret |= 1 << hari;
            b.hari_ini.get_or_insert(nama);
        }
        if kemarin {
            b.dicoret |= 1 << ((hari + 6) % 7);
        }
    }
    Ok(hasil)
}

// ---------- Halaman ----------

#[derive(sqlx::FromRow)]
struct Baris {
    id: i64,
    nama: String,
    mulai: String,
    selesai: String,
    klien: Option<String>,
    cabang: Option<String>,
}

/// "25 Des 2026" atau "25 Des 2026 – 1 Jan 2027"
fn rentang(mulai: &str, selesai: &str) -> String {
    if mulai == selesai { tanggal(mulai) } else { format!("{} – {}", tanggal(mulai), tanggal(selesai)) }
}

fn untuk(klien: Option<&str>, cabang: Option<&str>) -> String {
    match (klien, cabang) {
        (Some(k), Some(c)) => format!("{k}, {c}"),
        (Some(k), None) => format!("{k}, semua cabang"),
        _ => "Semua klien".into(),
    }
}

impl Baris {
    fn tanggal(&self) -> String {
        rentang(&self.mulai, &self.selesai)
    }

    fn untuk(&self) -> String {
        untuk(self.klien.as_deref(), self.cabang.as_deref())
    }
}

#[derive(Deserialize, Default)]
pub struct Data {
    #[serde(default)]
    csrf: String,
    nama: String,
    mulai: String,
    selesai: String,
    /// kosong = semua klien, "k1" = klien 1, "c3" = cabang 3
    untuk: String,
}

#[derive(Template)]
#[template(path = "libur.html")]
struct Halaman {
    menu: &'static str,
    sesi: Sesi,
    baris: Vec<Baris>,
    grup: Vec<Grup>,
    d: Data,
    err_kolom: &'static str,
    err_pesan: &'static str,
    pesan: Option<&'static str>,
}

/// Yang sudah lewat tidak ditampilkan; catatannya tetap ada di log audit.
async fn tampil(db: &SqlitePool, sesi: Sesi, d: Data, err: (&'static str, &'static str), pesan: Option<&'static str>) -> Response {
    let baris = sqlx::query_as(
        "SELECT l.id, l.nama, l.mulai, l.selesai, k.nama AS klien, c.nama AS cabang
         FROM libur l LEFT JOIN klien k ON k.id = l.klien_id LEFT JOIN cabang c ON c.id = l.cabang_id
         WHERE l.selesai >= date('now', '+7 hours') ORDER BY l.mulai, l.id",
    )
    .fetch_all(db);
    match tokio::try_join!(baris, pilihan_cabang(db, &sesi, true, None, 0)) {
        Ok((baris, grup)) => {
            let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
            halaman(status, Halaman { menu: "libur", sesi, baris, grup, d, err_kolom: err.0, err_pesan: err.1, pesan })
        }
        Err(e) => gagal_server(e),
    }
}

async fn simpan(db: &SqlitePool, pelaku: &Sesi, d: &Data) -> Result<(), Gagal> {
    let nama = d.nama.trim();
    if !(1..=100).contains(&panjang(nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    let selesai = if d.selesai.is_empty() { &d.mulai } else { &d.selesai };
    let sah: (bool, bool) = sqlx::query_as("SELECT coalesce(date(?1) = ?1, 0), coalesce(date(?2) = ?2, 0)").bind(&d.mulai).bind(selesai).fetch_one(db).await?;
    if !sah.0 {
        return Err(Gagal::Isian("mulai", "Isi tanggalnya"));
    }
    if !sah.1 || *selesai < d.mulai {
        return Err(Gagal::Isian("selesai", "Tidak boleh sebelum tanggal mulai"));
    }
    // hanya yang ada di pilihannya, jadi klien atau cabang nonaktif dan yang tidak terlihat ikut ditolak
    let grup = pilihan_cabang(db, pelaku, true, None, 0).await?;
    let semua = || grup.iter().flat_map(|g| g.cabang.iter().map(move |c| (g, c)));
    let (klien, cabang) = if let Some(id) = d.untuk.strip_prefix('k') {
        (grup.iter().find(|g| g.klien_id.to_string() == id), None)
    } else {
        semua().find(|(_, c)| d.untuk == format!("c{}", c.0)).unzip()
    };
    if klien.is_none() && !d.untuk.is_empty() {
        return Err(Gagal::Isian("untuk", "Pilih klien atau cabang"));
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let id = sqlx::query("INSERT INTO libur (nama, mulai, selesai, klien_id, cabang_id) VALUES (?, ?, ?, ?, ?)")
        .bind(nama)
        .bind(&d.mulai)
        .bind(selesai)
        .bind(klien.map(|k| k.klien_id))
        .bind(cabang.map(|c| c.0))
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    let tempat = untuk(klien.map(|k| k.klien.as_str()), cabang.map(|c| c.1.as_str()));
    let a = Audit {
        pengguna_id: Some(pelaku.pengguna_id),
        aksi: "libur.buat",
        objek_tipe: Some("libur"),
        objek_id: Some(id),
        klien_id: klien.map(|k| k.klien_id),
        detail: Some(json!({ "nama": nama, "tanggal": rentang(&d.mulai, selesai), "untuk": tempat })),
        ip: pelaku.ip.as_deref(),
    };
    audit::catat(&mut *tx, a).await?;
    tx.commit().await?;
    Ok(())
}

/// GET /libur
pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    let pesan = q.tersimpan.map(|t| if t == "hapus" { "Hari libur dihapus." } else { "Hari libur ditambahkan." });
    tampil(&db, sesi, Data::default(), ("", ""), pesan).await
}

/// POST /libur
pub async fn tambah(State(db): State<SqlitePool>, sesi: Sesi, Form(d): Form<Data>) -> Response {
    if let Err(r) = sesi.cek_csrf(&d.csrf) {
        return r;
    }
    match simpan(&db, &sesi, &d).await {
        Ok(()) => Redirect::to("/libur?tersimpan=1").into_response(),
        Err(Gagal::Isian(kolom, pesan)) => tampil(&db, sesi, d, (kolom, pesan), None).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// POST /libur/{id}/hapus. Tidak ada halaman ubah: yang salah dihapus, lalu ditambah lagi.
pub async fn hapus(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.cek_csrf(&f.csrf) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let hasil: sqlx::Result<bool> = async {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let lama: Option<(String, String, String, Option<i64>)> =
            sqlx::query_as("DELETE FROM libur WHERE id = ? RETURNING nama, mulai, selesai, klien_id").bind(id).fetch_optional(&mut *tx).await?;
        let Some((nama, mulai, selesai, klien_id)) = lama else { return Ok(false) };
        let a = Audit {
            pengguna_id: Some(sesi.pengguna_id),
            aksi: "libur.hapus",
            objek_tipe: Some("libur"),
            objek_id: Some(id),
            klien_id,
            detail: Some(json!({ "nama": nama, "tanggal": rentang(&mulai, &selesai) })),
            ip: sesi.ip.as_deref(),
        };
        audit::catat(&mut *tx, a).await?;
        tx.commit().await?;
        Ok(true)
    }
    .await;
    match hasil {
        Ok(true) => Redirect::to("/libur?tersimpan=hapus").into_response(),
        Ok(false) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::siapkan;

    #[tokio::test]
    async fn libur_per_klien_dan_cabang() {
        let u = siapkan().await;
        let tambah = async |nama: &str, mulai: &str, selesai: &str, untuk: &str| {
            let d = Data { nama: nama.into(), mulai: mulai.into(), selesai: selesai.into(), untuk: untuk.into(), ..Default::default() };
            match simpan(&u.db, &u.admin, &d).await {
                Ok(()) => "",
                Err(Gagal::Isian(kolom, _)) => kolom,
                Err(e) => panic!("{e:?}"),
            }
        };
        assert_eq!(tambah(" ", "2026-12-25", "", "").await, "nama");
        assert_eq!(tambah("Natal", "2026-02-30", "", "").await, "mulai");
        assert_eq!(tambah("Natal", "", "", "").await, "mulai");
        assert_eq!(tambah("Natal", "2026-12-25", "2026-12-24", "").await, "selesai");
        assert_eq!((tambah("Natal", "2026-12-25", "", "c999").await, tambah("Natal", "2026-12-25", "", "x").await), ("untuk", "untuk"));
        assert_eq!(tambah("Natal", "2026-12-25", "", "").await, "");
        assert_eq!(tambah("Pindahan", "2026-12-26", "2026-12-28", &format!("c{}", u.medan)).await, "");
        assert_eq!(tambah("Cuti bersama", "2027-01-04", "2027-01-05", "k2").await, "");

        // 25 Des 2026 = Jumat (bit 4). 24 Des 23:30 WIB sudah 25 Des di WITA dan WIT; cabang tes semuanya WIB.
        const JUMAT_10_WIB: i64 = 1_798_167_600;
        let di = async |kini: i64, cabang: i64| berlaku(&u.db, kini).await.unwrap().remove(&cabang).map(|b| (b.dicoret, b.hari_ini));
        assert_eq!(di(JUMAT_10_WIB, u.denpasar).await, Some((16, Some("Natal".into()))));
        assert_eq!(di(JUMAT_10_WIB - 86_400, u.medan).await, None);
        // Sabtu: jadwal malam yang mulai Jumat tetap dicoret, dan Medan sedang pindahan
        assert_eq!(di(JUMAT_10_WIB + 86_400, u.binjai).await, Some((16, None)));
        assert_eq!(di(JUMAT_10_WIB + 86_400, u.medan).await, Some((16 | 32, Some("Pindahan".into()))));
        assert_eq!(di(JUMAT_10_WIB + 10 * 86_400, u.medan).await, None);
        assert_eq!(di(JUMAT_10_WIB + 10 * 86_400, u.denpasar).await, Some((1, Some("Cuti bersama".into()))));
    }
}
