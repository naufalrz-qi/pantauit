//! FR-07: dashboard. Isinya dimuat ulang tiap 60 detik lewat /beranda/fragmen (design.md bagian 8).

use std::collections::HashMap;

use askama::Template;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::agent::{Batas, alasan_tersimpan};
use crate::aset::{self, Grup, Hitung, hitung_per_cabang, pilihan_cabang, waktu_lokal};
use crate::auth::Sesi;
use crate::web::{angka, gagal_server, halaman};
use crate::{aktivitas, backup};

/// Baris aset per cabang di panel Bermasalah, dan baris di panel Perlu dicek. Sisanya lewat tautan.
const BATAS_BARIS: usize = 10;

struct Masalah {
    cabang_id: i64,
    klien: String,
    cabang: String,
    jumlah: usize,
    /// EC-02: (jumlah agent, jam) jika semuanya berhenti hampir bersamaan; barisnya tidak ditampilkan satu per satu
    putus: Option<(usize, String)>,
    baris: Vec<aset::Baris>,
}

struct Cabang {
    id: i64,
    nama: String,
    klien: String,
    h: Hitung,
}

struct Dicek {
    id: i64,
    nama: String,
    cabang: String,
    alasan: String,
    /// waktu laporan terakhir, hanya jika agentnya sudah tidak melapor (EC-26)
    lama: Option<String>,
}

struct Isi {
    /// "klien=1&" atau kosong, untuk tautan ke daftar aset
    query: String,
    nama: String,
    h: Hitung,
    kini: String,
    masalah: Vec<Masalah>,
    dicek: Vec<Dicek>,
    cabang: Vec<Cabang>,
    aktivitas: Vec<aktivitas::Baris>,
    /// tautan ke halaman cabang dan tombol tambah tidak ditampilkan
    viewer: bool,
}

#[derive(Deserialize)]
pub struct Filter {
    klien: Option<String>,
}

/// Semua agent cabang mati hampir bersamaan (dalam 10 menit) dan tidak ada yang online → mungkin internet/listrik putus.
fn cabang_putus(baris: &[aset::Baris], h: &Hitung) -> Option<(usize, String)> {
    if h.online > 0 || baris.len() < 3 {
        return None;
    }
    let terbaru = baris.iter().filter_map(|b| b.terakhir_unix).max()?;
    let bersamaan: Vec<i64> = baris.iter().filter_map(|b| b.terakhir_unix).filter(|t| terbaru - t <= 600).collect();
    // beberapa PC boleh sudah mati lebih dulu
    if bersamaan.len() * 10 < baris.len() * 8 {
        return None;
    }
    let (_, menit) = waktu_lokal(*bersamaan.iter().min()?, baris[0].offset);
    Some((bersamaan.len(), format!("{:02}:{:02}", menit / 60, menit % 60)))
}

/// Pengelompokan murni dari daftar aset, supaya bisa dites tanpa jam server.
fn kelompokkan(baris: Vec<aset::Baris>) -> (Hitung, Vec<Masalah>, Vec<Cabang>) {
    let mut total = Hitung::default();
    baris.iter().for_each(|b| total.tambah(b));
    let mut per_cabang = hitung_per_cabang(&baris);
    let mut nama: HashMap<i64, (String, String)> = HashMap::new();
    let mut masalah: HashMap<i64, Vec<aset::Baris>> = HashMap::new();
    for b in baris {
        nama.entry(b.cabang_id).or_insert_with(|| (b.klien.clone(), b.cabang.clone()));
        if b.pantau == "bermasalah" {
            masalah.entry(b.cabang_id).or_default().push(b);
        }
    }
    let mut masalah: Vec<Masalah> = masalah
        .into_iter()
        .map(|(id, mut baris)| {
            let (klien, cabang) = nama[&id].clone();
            let (jumlah, putus) = (baris.len(), cabang_putus(&baris, &per_cabang[&id]));
            baris.truncate(if putus.is_some() { 0 } else { BATAS_BARIS });
            Masalah { cabang_id: id, klien, cabang, jumlah, putus, baris }
        })
        .collect();
    masalah.sort_by(|a, b| (&a.klien, &a.cabang).cmp(&(&b.klien, &b.cabang)));
    let mut cabang: Vec<Cabang> = nama
        .into_iter()
        .map(|(id, (klien, nama))| Cabang { id, nama, klien, h: per_cabang.remove(&id).unwrap_or_default() })
        .collect();
    cabang.sort_by(|a, b| b.h.bermasalah.cmp(&a.h.bermasalah).then_with(|| a.nama.cmp(&b.nama)));
    (total, masalah, cabang)
}

async fn muat(db: &SqlitePool, sesi: &Sesi, klien: Option<i64>, nama: String) -> sqlx::Result<Isi> {
    let klien_teks = klien.map(|k| k.to_string());
    let baris = aset::cari(db, sesi, &aset::Filter { klien: klien_teks.clone(), ..Default::default() }).await?;
    let (h, masalah, cabang) = kelompokkan(baris);

    type Row = (i64, String, String, Option<String>, Option<String>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.id, a.nama, c.nama, g.drive, g.disk, CASE WHEN g.status_koneksi = 'offline' THEN g.terakhir_melapor END
         FROM agent g JOIN aset a ON a.id = g.aset_id JOIN cabang c ON c.id = a.cabang_id
         WHERE g.aktif = 1 AND g.perlu_dicek = 1
           AND (?1 IS NULL OR a.cabang_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR a.klien_id = ?2)
         ORDER BY a.nama COLLATE NOCASE LIMIT ?3",
    )
    .bind(sesi.filter_cabang())
    .bind(klien)
    .bind(BATAS_BARIS as i64)
    .fetch_all(db)
    .await?;
    let batas = Batas::baca();
    let dicek = rows
        .into_iter()
        .map(|(id, nama, cabang, drive, disk, lama)| {
            let alasan = alasan_tersimpan(drive.as_deref(), disk.as_deref(), &batas).join(", ");
            Dicek { id, nama, cabang, alasan, lama }
        })
        .collect();

    let f = aktivitas::Filter { klien: klien_teks, ..Default::default() };
    Ok(Isi {
        query: klien.map(|k| format!("klien={k}&")).unwrap_or_default(),
        nama,
        h,
        kini: sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')").fetch_one(db).await?,
        masalah,
        dicek,
        cabang,
        aktivitas: aktivitas::cari(db, sesi, &f, 10, 0, true).await?,
        viewer: sesi.viewer(),
    })
}

#[derive(Template)]
#[template(path = "beranda.html")]
struct Halaman {
    menu: &'static str,
    sesi: Sesi,
    klien: Vec<Grup>,
    klien_dipilih: i64,
    /// alasan backup otomatis terakhir gagal (hanya Superadmin)
    backup_gagal: Option<String>,
    i: Isi,
}

#[derive(Template)]
#[template(path = "beranda-fragmen.html")]
struct Fragmen {
    i: Isi,
}

async fn muat_halaman(db: &SqlitePool, sesi: &Sesi, klien: Option<i64>) -> sqlx::Result<(Vec<Grup>, Option<String>, Isi)> {
    let grup = pilihan_cabang(db, sesi, false, None, 0).await?;
    let nama = grup.iter().find(|g| Some(g.klien_id) == klien).map_or("Semua klien".into(), |g| g.klien.clone());
    let gagal = if sesi.peran == "superadmin" { backup::info(db).await?.gagal } else { None };
    Ok((grup, gagal, muat(db, sesi, klien, nama).await?))
}

pub async fn beranda(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let klien_dipilih = angka(&f.klien);
    match muat_halaman(&db, &sesi, klien_dipilih).await {
        Ok((klien, backup_gagal, i)) => {
            halaman(StatusCode::OK, Halaman { menu: "beranda", sesi, klien, klien_dipilih: klien_dipilih.unwrap_or(0), backup_gagal, i })
        }
        Err(e) => gagal_server(e),
    }
}

pub async fn fragmen(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    match muat_halaman(&db, &sesi, angka(&f.klien)).await {
        Ok((.., i)) => halaman(StatusCode::OK, Fragmen { i }),
        Err(e) => gagal_server(e),
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{Uji, data, pengguna_it, siapkan};

    async fn agent(u: &Uji, nama: &str, cabang: i64, status: &str, menit_lalu: i64, disk: &str) -> i64 {
        let id = aset::simpan(&u.db, &u.admin, None, &data(nama, cabang)).await.unwrap();
        sqlx::query(
            "INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, status_koneksi, terakhir_melapor, drive, disk, perlu_dicek)
             VALUES (?1, ?1, 1, 'x', 'Windows', '1', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?3 || ' minutes'), '[]', ?4, ?4 <> '[]')",
        )
        .bind(id)
        .bind(status)
        .bind(-menit_lalu)
        .bind(disk)
        .execute(&u.db)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn per_klien_dan_perlu_dicek() {
        let u = siapkan().await;
        const RUSAK: &str = r#"[{"model":"WDC WD20EFRX","jenis":"hdd","kesehatan":"peringatan","suhu_c":null,"aus_persen":null}]"#;
        let srv = agent(&u, "SRV-MDN-01", u.medan, "offline", 30, RUSAK).await;
        agent(&u, "PC-DPS-01", u.denpasar, "online", 0, "[]").await;
        let lama = aset::simpan(&u.db, &u.admin, None, &aset::Data { status: "dipensiunkan".into(), ..data("PC-LAMA", u.medan) }).await.unwrap();

        // AC-07.6: IT yang dibatasi hanya menghitung klien sendiri; aset dipensiunkan tidak dihitung
        let sari = pengguna_it(&u, 2, "sari", Some(1)).await;
        let i = muat(&u.db, &sari, None, String::new()).await.unwrap();
        assert_eq!((i.h.teks(), i.cabang.len()), ("1 tidak melapor".into(), 1));
        let i = muat(&u.db, &u.admin, None, String::new()).await.unwrap();
        assert_eq!(i.h.teks(), "1 tidak melapor, 1 online");
        // AC-07.7, EC-26: alasan + waktu laporan terakhir
        assert_eq!((i.dicek.len(), i.dicek[0].id, i.dicek[0].alasan.as_str(), i.dicek[0].lama.is_some()), (1, srv, "Disk WDC WD20EFRX: Windows memprediksi kerusakan", true));
        // AC-14.8: dipensiunkan → token dicabut → keluar dari daftar
        let d = aset::Data { status: "dipensiunkan".into(), versi: 1, ..data("SRV-MDN-01", u.medan) };
        aset::simpan(&u.db, &u.admin, Some(srv), &d).await.unwrap();
        assert!(muat(&u.db, &u.admin, None, String::new()).await.unwrap().dicek.is_empty());

        // filter "tidak dipantau" cocok dengan angka beranda
        let f = |status: Option<&str>| aset::Filter { status: status.map(Into::into), pantau: Some("tidak-dipantau".into()), ..Default::default() };
        assert!(aset::cari(&u.db, &u.admin, &f(None)).await.unwrap().is_empty());
        assert!(aset::cari(&u.db, &u.admin, &f(Some("dipensiunkan"))).await.unwrap().iter().any(|b| b.id == lama));
    }

    #[tokio::test]
    async fn cabang_putus_dikelompokkan() {
        // EC-02
        let u = siapkan().await;
        for i in 0..12 {
            agent(&u, &format!("PC-{i:02}"), u.medan, "offline", 20 + i % 5, "[]").await;
        }
        agent(&u, "PC-MATI-LAMA", u.medan, "offline", 9000, "[]").await;
        for i in 0..2 {
            agent(&u, &format!("KASIR-{i}"), u.binjai, "offline", 20, "[]").await;
        }
        agent(&u, "KASIR-9", u.binjai, "online", 0, "[]").await;
        let semua = |baris: Vec<aset::Baris>| -> Vec<aset::Baris> {
            baris.into_iter().map(|b| aset::Baris { pantau: if b.koneksi.as_deref() == Some("online") { "online" } else { "bermasalah" }, ..b }).collect()
        };
        let baris = semua(aset::cari(&u.db, &u.admin, &aset::Filter::default()).await.unwrap());
        let (h, masalah, cabang) = kelompokkan(baris);
        assert_eq!(h.bermasalah, 15);
        let m: Vec<_> = masalah.iter().map(|m| (m.cabang.as_str(), m.jumlah, m.putus.as_ref().map(|p| p.0), m.baris.len())).collect();
        assert_eq!(m, [("Binjai", 2, None, 2), ("Medan", 13, Some(12), 0)]);
        assert_eq!(cabang.iter().map(|c| c.nama.as_str()).collect::<Vec<_>>(), ["Medan", "Binjai"]);

        // masih ada yang online → baris biasa, maksimal 10
        agent(&u, "PC-HIDUP", u.medan, "online", 0, "[]").await;
        let (_, masalah, _) = kelompokkan(semua(aset::cari(&u.db, &u.admin, &aset::Filter::default()).await.unwrap()));
        assert_eq!((masalah[1].putus.is_none(), masalah[1].baris.len()), (true, BATAS_BARIS));
    }
}
