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

use crate::aset::{self, Grup, Hitung, JENIS, hitung_per_cabang, jam_lokal, pilihan_cabang};
use crate::auth::Sesi;
use crate::web::{angka, gagal_server, halaman};
use crate::{aktivitas, backup, jaringan, komponen, tiket};

/// Beranda hanya ringkasan. Cabang selebihnya dijumlahkan jadi satu baris.
const BATAS_CABANG: usize = 6;

struct Cabang {
    id: i64,
    nama: String,
    klien: String,
    h: Hitung,
    /// EC-02: (jumlah agent, jam) jika semuanya berhenti hampir bersamaan
    putus: Option<(usize, String)>,
    /// FR-26: jam sejak internetnya lambat
    lambat: Option<String>,
}

struct Jenis {
    kode: &'static str,
    label: &'static str,
    /// termasuk yang rusak, tanpa yang dipensiunkan
    jumlah: i64,
    rusak: i64,
    /// selisih dengan jenis terbanyak, supaya panjang bar sebanding
    sisa: i64,
}

/// Semua angka dari daftar aset. Aset dipensiunkan tidak dihitung.
struct Ringkas {
    h: Hitung,
    cabang_bermasalah: usize,
    perlu_dicek: usize,
    rusak: usize,
    belum_lengkap: usize,
    /// FR-22
    os_habis: usize,
    /// terbanyak di atas
    jenis: Vec<Jenis>,
    cabang: Vec<Cabang>,
    /// cabang yang tidak muat: (jumlah cabang, hitungannya)
    lainnya: Option<(usize, Hitung)>,
}

struct Isi {
    /// "klien=1&" atau kosong, untuk tautan ke daftar aset
    query: String,
    nama: String,
    kini: String,
    r: Ringkas,
    kerja: aktivitas::Ringkas,
    /// FR-21: komponen yang dilepas dan belum dicatat ke mana; Viewer selalu 0
    sparepart: i64,
    /// FR-25: yang belum ditutup; Viewer selalu 0
    tiket: i64,
    /// tautan ke halaman klien dan tombol tambah tidak ditampilkan
    viewer: bool,
}

#[derive(Deserialize)]
pub struct Filter {
    klien: Option<String>,
}

/// Semua agent cabang mati hampir bersamaan (dalam 10 menit) dan tidak ada yang online → mungkin internet/listrik putus.
pub fn cabang_putus(baris: &[&aset::Baris], h: &Hitung) -> Option<(usize, String)> {
    if h.online > 0 || baris.len() < 3 {
        return None;
    }
    let terbaru = baris.iter().filter_map(|b| b.terakhir_unix).max()?;
    let bersamaan: Vec<i64> = baris.iter().filter_map(|b| b.terakhir_unix).filter(|t| terbaru - t <= 600).collect();
    // beberapa PC boleh sudah mati lebih dulu
    if bersamaan.len() * 10 < baris.len() * 8 {
        return None;
    }
    Some((bersamaan.len(), jam_lokal(*bersamaan.iter().min()?, baris[0].offset)))
}

/// Hitungan murni dari daftar aset, supaya bisa dites tanpa jam server.
fn hitung(mut baris: Vec<aset::Baris>) -> Ringkas {
    baris.retain(|b| b.status != "dipensiunkan");
    let mut h = Hitung::default();
    baris.iter().for_each(|b| h.tambah(b));
    let jumlah = |cocok: fn(&aset::Baris) -> bool| baris.iter().filter(|b| cocok(b)).count();

    let mut jenis: Vec<Jenis> = JENIS
        .iter()
        .map(|&(kode, label)| {
            let sejenis = baris.iter().filter(|b| b.jenis == kode);
            Jenis { kode, label, jumlah: sejenis.clone().count() as i64, rusak: sejenis.filter(|b| b.status == "rusak").count() as i64, sisa: 0 }
        })
        .filter(|j| j.jumlah > 0)
        .collect();
    jenis.sort_by_key(|j| -j.jumlah);
    let maks = jenis.first().map_or(0, |j| j.jumlah);
    jenis.iter_mut().for_each(|j| j.sisa = maks - j.jumlah);

    let mut per_cabang = hitung_per_cabang(&baris);
    let mut masalah: HashMap<i64, Vec<&aset::Baris>> = HashMap::new();
    let mut nama: HashMap<i64, (&str, &str)> = HashMap::new();
    for b in &baris {
        nama.entry(b.cabang_id).or_insert((&b.cabang, &b.klien));
        if b.pantau == "bermasalah" {
            masalah.entry(b.cabang_id).or_default().push(b);
        }
    }
    let mut cabang: Vec<Cabang> = nama
        .into_iter()
        .map(|(id, (nama, klien))| {
            let h = per_cabang.remove(&id).unwrap_or_default();
            let putus = masalah.get(&id).and_then(|m| cabang_putus(m, &h));
            Cabang { id, nama: nama.into(), klien: klien.into(), h, putus, lambat: None }
        })
        .collect();
    cabang.sort_by(|a, b| b.h.bermasalah.cmp(&a.h.bermasalah).then_with(|| (&a.nama, &a.klien).cmp(&(&b.nama, &b.klien))));
    let lainnya = (cabang.len() > BATAS_CABANG).then(|| {
        let sisa = cabang.split_off(BATAS_CABANG - 1);
        let mut h = Hitung::default();
        for c in &sisa {
            h.bermasalah += c.h.bermasalah;
            h.tidak_melapor += c.h.tidak_melapor;
            h.online += c.h.online;
            h.tidak_dipantau += c.h.tidak_dipantau;
        }
        (sisa.len(), h)
    });

    Ringkas {
        cabang_bermasalah: masalah.len(),
        perlu_dicek: jumlah(|b| b.perlu_dicek),
        rusak: jumlah(|b| b.status == "rusak"),
        belum_lengkap: jumlah(|b| b.perlu_dilengkapi),
        os_habis: jumlah(|b| b.os_habis.is_some()),
        h,
        jenis,
        cabang,
        lainnya,
    }
}

async fn muat(db: &SqlitePool, sesi: &Sesi, klien: Option<i64>, nama: String) -> sqlx::Result<Isi> {
    let klien_teks = klien.map(|k| k.to_string());
    let baris = aset::cari(db, sesi, &aset::Filter { klien: klien_teks.clone(), ..Default::default() }).await?;
    let (kini, hari_ini): (String, String) =
        sqlx::query_as("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), date('now', '+7 hours')").fetch_one(db).await?;
    let (mut r, mut lambat) = (hitung(baris), jaringan::sedang_lambat(db).await?);
    r.cabang.iter_mut().for_each(|c| c.lambat = lambat.remove(&c.id));
    Ok(Isi {
        query: klien.map(|k| format!("klien={k}&")).unwrap_or_default(),
        nama,
        kini,
        r,
        kerja: aktivitas::ringkas(db, sesi, klien_teks, &hari_ini).await?,
        sparepart: if sesi.viewer() { 0 } else { komponen::belum_dicatat(db, klien).await? },
        tiket: if sesi.viewer() { 0 } else { tiket::terbuka(db, klien).await? },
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

        // AC-07.6: Viewer yang dibatasi hanya menghitung cabangnya; aset dipensiunkan tidak dihitung
        let sari = pengguna_it(&u, 2, "sari", Some(1)).await;
        let r = muat(&u.db, &sari, None, String::new()).await.unwrap().r;
        assert_eq!((r.h.teks(), r.h.total(), r.cabang.len()), ("1 tidak melapor".into(), 1, 1));
        let r = muat(&u.db, &u.admin, None, String::new()).await.unwrap().r;
        assert_eq!((r.h.teks(), r.h.terpantau()), ("1 tidak melapor, 1 online".into(), 2));
        // AC-07.7: tidak melapor sekaligus perlu dicek
        assert_eq!((r.perlu_dicek, r.rusak, r.belum_lengkap), (1, 0, 0));
        // AC-07.8: jumlah per jenis, dan angkanya sama dengan daftar yang dibuka tautannya
        let printer = aset::Data { status: "rusak".into(), jenis: "printer".into(), ..data("PRN-01", u.medan) };
        aset::simpan(&u.db, &u.admin, None, &printer).await.unwrap();
        let r = muat(&u.db, &u.admin, None, String::new()).await.unwrap().r;
        assert_eq!(r.jenis.iter().map(|j| (j.kode, j.jumlah, j.rusak)).collect::<Vec<_>>(), [("laptop", 2, 0), ("printer", 1, 1)]);
        let dipakai = aset::Filter { status: Some("dipakai".into()), ..Default::default() };
        assert_eq!(aset::cari(&u.db, &u.admin, &dipakai).await.unwrap().len() as i64, r.h.total());
        // AC-22.1: hanya yang dukungannya sudah lewat, dan angkanya sama dengan daftarnya
        for (aset, os) in [(srv, "Windows Server 2025 Standard 24H2"), (srv + 1, "Windows 10 Pro 22H2")] {
            sqlx::query("UPDATE agent SET os = ? WHERE aset_id = ?").bind(os).bind(aset).execute(&u.db).await.unwrap();
        }
        assert_eq!(muat(&u.db, &u.admin, None, String::new()).await.unwrap().r.os_habis, 1);
        let habis = aset::cari(&u.db, &u.admin, &aset::Filter { os_habis: Some("1".into()), ..dipakai }).await.unwrap();
        assert_eq!(habis.iter().map(|b| (b.nama.as_str(), b.os_habis)).collect::<Vec<_>>(), [("PC-DPS-01", Some("2025-10-14"))]);
        // AC-14.8: dipensiunkan → token dicabut → tidak dihitung lagi
        let d = aset::Data { status: "dipensiunkan".into(), versi: 1, ..data("SRV-MDN-01", u.medan) };
        aset::simpan(&u.db, &u.admin, Some(srv), &d).await.unwrap();
        assert_eq!(muat(&u.db, &u.admin, None, String::new()).await.unwrap().r.perlu_dicek, 0);

        // filter "tidak dipantau" cocok dengan angka beranda
        let f = |status: Option<&str>| aset::Filter { status: status.map(Into::into), pantau: Some("tidak-dipantau".into()), ..Default::default() };
        let nama: Vec<String> = aset::cari(&u.db, &u.admin, &f(None)).await.unwrap().into_iter().map(|b| b.nama).collect();
        assert_eq!(nama, ["PRN-01"]);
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
        let r = hitung(baris);
        assert_eq!((r.h.bermasalah, r.cabang_bermasalah), (15, 2));
        let c: Vec<_> = r.cabang.iter().map(|c| (c.nama.as_str(), c.h.bermasalah, c.putus.as_ref().map(|p| p.0))).collect();
        assert_eq!(c, [("Medan", 13, Some(12)), ("Binjai", 2, None)]);

        // masih ada yang online → bukan putus
        agent(&u, "PC-HIDUP", u.medan, "online", 0, "[]").await;
        let r = hitung(semua(aset::cari(&u.db, &u.admin, &aset::Filter::default()).await.unwrap()));
        assert!(r.cabang[0].putus.is_none());
    }

    #[tokio::test]
    async fn cabang_banyak_dijumlahkan() {
        // AC-07.9: 9 cabang → 5 baris + "4 cabang lainnya"; jumlahnya tetap sama
        let u = siapkan().await;
        agent(&u, "PC-A", u.medan, "online", 0, "[]").await;
        let asal = aset::cari(&u.db, &u.admin, &aset::Filter::default()).await.unwrap();
        let baris = |n: i64| -> Vec<aset::Baris> {
            let satu = |i| aset::Baris { cabang_id: i, cabang: format!("C{i}"), pantau: if i == n { "bermasalah" } else { "online" }, ..asal[0].clone() };
            (1..=n).map(satu).collect()
        };
        let r = hitung(baris(9));
        assert_eq!((r.cabang.len(), r.cabang[0].nama.as_str()), (5, "C9"));
        let (n, h) = r.lainnya.unwrap();
        assert_eq!((n, h.online, h.bermasalah), (4, 4, 0));
        let r = hitung(baris(6));
        assert_eq!((r.cabang.len(), r.lainnya.is_none()), (6, true));
    }
}
