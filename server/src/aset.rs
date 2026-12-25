//! FR-04: aset. Superadmin dan IT (klien sendiri, BR-04); hapus permanen hanya Superadmin (BR-05).

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{SqliteConnection, SqliteExecutor, SqlitePool};

use crate::audit::{self, Audit};
use crate::{agent, aktivitas, jaringan, komponen, libur, tiket};
use crate::auth::{FormCsrf, Sesi};
use crate::klien::zona;
use crate::web::{Gagal, Isian, QueryTersimpan, angka, galat, gagal_server, halaman, id_url, isi, isian, query, tak_ada};

pub const JENIS: [(&str, &str); 8] = [
    ("pc", "PC"),
    ("laptop", "Laptop"),
    ("server", "Server"),
    ("printer", "Printer"),
    ("router", "Router"),
    ("cctv", "CCTV"),
    ("hp", "HP"),
    ("lainnya", "Lainnya"),
];
/// FR-19: jenis yang bisa jadi penjaga cabang, dan jenis yang dicek penjaga lewat alamat IP-nya.
/// Isian yang tidak cocok dengan jenisnya dibuang diam-diam, karena form juga menyembunyikannya.
const KOMPUTER: [&str; 3] = ["pc", "laptop", "server"];
const DICEK_PENJAGA: [&str; 4] = ["printer", "router", "cctv", "lainnya"];
pub const STATUS: [(&str, &str); 3] = [("aktif", "Aktif"), ("rusak", "Rusak"), ("dipensiunkan", "Dipensiunkan")];
/// Untuk filter daftar aset. "dipakai" = angka di beranda, yang tidak menghitung aset dipensiunkan.
const STATUS_FILTER: [(&str, &str); 4] = [("dipakai", "Selain dipensiunkan"), STATUS[0], STATUS[1], STATUS[2]];
pub const PANTAU: [(&str, &str); 4] =
    [("bermasalah", "Bermasalah"), ("tidak-melapor", "Tidak melapor"), ("online", "Online"), ("tidak-dipantau", "Tidak dipantau")];
/// FR-23
const JADWAL: [(&str, &str); 3] = [("cabang", "Ikuti jadwal cabang"), ("sendiri", "Jadwal sendiri"), ("tanpa", "Tanpa jadwal")];
const HARI: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
pub const PER_HALAMAN: usize = 50;
const SERI_KEMBAR: &str = "Nomor seri sudah dipakai aset lain";
pub const DIUBAH_ORANG_LAIN: &str = "Data sudah diubah orang lain. Muat ulang halaman.";

/// Pilihan <option>/checkbox; `on` = terpilih.
pub struct Opsi {
    pub kode: &'static str,
    pub label: &'static str,
    pub on: bool,
}

pub fn opsi(daftar: &[(&'static str, &'static str)], dipilih: &str) -> Vec<Opsi> {
    daftar.iter().map(|&(kode, label)| Opsi { kode, label, on: kode == dipilih }).collect()
}

pub fn opsi_hari(hari: i64) -> Vec<Opsi> {
    const NILAI: [&str; 7] = ["1", "2", "4", "8", "16", "32", "64"];
    (0..7).map(|i| Opsi { kode: NILAI[i], label: HARI[i], on: hari & (1 << i) != 0 }).collect()
}

pub fn label(daftar: &[(&'static str, &'static str)], kode: &str) -> &'static str {
    daftar.iter().find(|(k, _)| *k == kode).map_or("", |(_, l)| l)
}

pub fn panjang(s: &str) -> usize {
    s.chars().count()
}

fn opsional(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_owned())
}

// ---------- Status pantau (BR-02, BR-03) ----------

pub fn sekarang() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// (hari, 0 = Senin; menit sejak 00:00) di zona cabang. 1 Jan 1970 hari Kamis.
pub fn waktu_lokal(unix: i64, offset_menit: i64) -> (u32, i32) {
    let t = unix + offset_menit * 60;
    ((t.div_euclid(86_400) + 3).rem_euclid(7) as u32, (t.rem_euclid(86_400) / 60) as i32)
}

/// "19:05" di zona cabang
pub fn jam_lokal(unix: i64, offset_menit: i64) -> String {
    let (_, menit) = waktu_lokal(unix, offset_menit);
    format!("{:02}:{:02}", menit / 60, menit % 60)
}

fn menit(hhmm: &str) -> Option<i32> {
    let (j, m) = hhmm.split_once(':')?;
    let (j, m): (i32, i32) = (j.parse().ok()?, m.parse().ok()?);
    (hhmm.len() == 5 && (0..24).contains(&j) && (0..60).contains(&m)).then_some(j * 60 + m)
}

/// BR-03: jadwal efektif = [mulai + 15 menit, selesai), dimulai pada hari yang dicentang.
/// Selesai < mulai berarti lewat tengah malam.
pub fn dalam_jadwal(hari: i64, mulai: &str, selesai: &str, (hari_ini, kini): (u32, i32)) -> bool {
    let (Some(m), Some(s)) = (menit(mulai), menit(selesai)) else { return false };
    let (awal, akhir) = (m + 15, if s > m { s } else { s + 1440 });
    let dicentang = |h: u32| hari & (1 << h) != 0;
    // menit sekarang dihitung dari awal hari jadwal dimulai: hari ini, atau kemarin (+1440)
    (dicentang(hari_ini) && (awal..akhir).contains(&kini)) || (dicentang((hari_ini + 6) % 7) && (awal..akhir).contains(&(kini + 1440)))
}

/// BR-02. `koneksi` = status_koneksi agent aktif, atau hasil cek penjaga cabang yang masih baru (BR-23); None jika
/// tidak ada keduanya. Hasil = nilai data-status di CSS.
pub fn status_pantau(koneksi: Option<&str>, hari: i64, mulai: Option<&str>, selesai: Option<&str>, lokal: (u32, i32)) -> &'static str {
    match (koneksi, mulai, selesai) {
        (None, ..) => "tidak-dipantau",
        (Some("online"), ..) => "online",
        (_, Some(m), Some(s)) if dalam_jadwal(hari, m, s, lokal) => "bermasalah",
        _ => "tidak-melapor",
    }
}

/// Centang hari di formulir → bitmask
pub fn hari_isian(f: &Isian) -> i64 {
    f.iter()
        .filter(|(k, _)| k == "hari")
        .filter_map(|(_, v)| v.parse::<i64>().ok())
        .filter(|v| (0..7).any(|i| 1 << i == *v))
        .fold(0, |a, b| a | b)
}

/// Jam mulai dan selesai yang sah untuk disimpan; kosong jika tidak ada hari yang dicentang.
pub fn jam_jadwal(hari: i64, mulai: &str, selesai: &str) -> Result<(Option<String>, Option<String>), Gagal> {
    if hari == 0 {
        return Ok((None, None));
    }
    match (menit(mulai), menit(selesai)) {
        (Some(m), Some(s)) if m == s => Err(Gagal::Isian("jadwal", "Jam mulai dan jam selesai tidak boleh sama")),
        (Some(_), Some(_)) => Ok((opsional(mulai), opsional(selesai))),
        _ => Err(Gagal::Isian("jadwal", "Isi jam mulai dan jam selesai")),
    }
}

pub fn ringkas_hari(hari: i64) -> String {
    if hari & 127 == 127 {
        return "Setiap hari".into();
    }
    let aktif = |i: usize| hari & (1 << i) != 0;
    let mut bagian = Vec::new();
    let mut i = 0;
    while i < 7 {
        if aktif(i) {
            let mut j = i;
            while j < 6 && aktif(j + 1) {
                j += 1;
            }
            bagian.push(if j - i >= 2 { format!("{}–{}", HARI[i], HARI[j]) } else { HARI[i..=j].join(", ") });
            i = j;
        }
        i += 1;
    }
    bagian.join(", ")
}

// ---------- Rupiah dan tanggal (BR-18, NFR-13) ----------

/// "Rp 7.250.000,00" → 7250000. Kosong → None.
pub fn baca_rupiah(s: &str) -> Result<Option<i64>, &'static str> {
    const SALAH: &str = "Harga beli harus bilangan bulat Rupiah";
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let s = if s.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("rp")) { &s[2..] } else { &s[..] };
    if s.is_empty() {
        return Ok(None);
    }
    if s.starts_with('-') {
        return Err("Harga beli tidak boleh negatif");
    }
    let s = s.strip_suffix(",00").or_else(|| s.strip_suffix(",0")).unwrap_or(s);
    let angka = |g: &str| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit());
    let mut grup = s.split('.');
    let awal = grup.next().unwrap_or_default();
    // titik hanya sebagai pemisah ribuan: 1–3 digit, lalu kelompok 3 digit
    if !angka(awal) || (s.contains('.') && awal.len() > 3) {
        return Err(SALAH);
    }
    let mut utuh = awal.to_owned();
    for g in grup {
        if g.len() != 3 || !angka(g) {
            return Err(SALAH);
        }
        utuh.push_str(g);
    }
    match utuh.parse::<i64>() {
        Ok(n) if n <= 10_000_000_000 => Ok(Some(n)),
        _ => Err("Harga beli maksimal Rp10.000.000.000"),
    }
}

/// 12500000 → "12.500.000"
pub fn ribuan(n: i64) -> String {
    let s = n.to_string();
    let mut hasil = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            hasil.push('.');
        }
        hasil.push(c);
    }
    hasil
}

/// "2024-03-12" → "12 Mar 2024"
pub fn tanggal(iso: &str) -> String {
    const BULAN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
    let bulan = iso.get(5..7).and_then(|m| m.parse::<usize>().ok()).and_then(|m| BULAN.get(m.wrapping_sub(1)));
    match (iso.get(..4), bulan, iso.get(8..10)) {
        (Some(t), Some(b), Some(h)) => format!("{} {b} {t}", h.trim_start_matches('0')),
        _ => iso.to_owned(),
    }
}

/// "2026-12-18T09:41" → "18 Des 2026, 09:41"
pub fn tanggal_jam(iso: &str) -> String {
    format!("{}, {}", tanggal(iso), iso.get(11..16).unwrap_or_default())
}

// ---------- Strip status (design.md 5.1) ----------

/// Jumlah aset per status pantau, untuk strip di beranda, klien, dan cabang.
#[derive(Default)]
pub struct Hitung {
    pub bermasalah: i64,
    pub tidak_melapor: i64,
    pub online: i64,
    pub tidak_dipantau: i64,
}

#[derive(Template)]
#[template(path = "_strip.html")]
struct Strip<'a> {
    h: &'a Hitung,
    nama: &'a str,
    kecil: bool,
}

impl Hitung {
    /// Aset yang dipensiunkan tidak dihitung.
    pub fn tambah(&mut self, b: &Baris) {
        match b.pantau {
            _ if b.status == "dipensiunkan" => {}
            "bermasalah" => self.bermasalah += 1,
            "tidak-melapor" => self.tidak_melapor += 1,
            "online" => self.online += 1,
            _ => self.tidak_dipantau += 1,
        }
    }

    pub fn total(&self) -> i64 {
        self.terpantau() + self.tidak_dipantau
    }
    /// Aset yang punya agent atau sedang dicek penjaga cabang.
    pub fn terpantau(&self) -> i64 {
        self.bermasalah + self.tidak_melapor + self.online
    }

    /// (data-status, label, jumlah), urut dari kiri.
    fn bagian(&self) -> [(&'static str, &'static str, i64); 4] {
        [
            ("bermasalah", "bermasalah", self.bermasalah),
            ("tidak-melapor", "tidak melapor", self.tidak_melapor),
            ("online", "online", self.online),
            ("tidak-dipantau", "tidak dipantau", self.tidak_dipantau),
        ]
    }

    /// "3 bermasalah, 62 online"
    pub fn teks(&self) -> String {
        let ada: Vec<String> = self.bagian().iter().filter(|b| b.2 > 0).map(|b| format!("{} {}", ribuan(b.2), b.1)).collect();
        if ada.is_empty() { "belum ada aset".into() } else { ada.join(", ") }
    }

    /// HTML strip; pakai `|safe` di template (nama sudah di-escape di _strip.html).
    pub fn strip(&self, nama: &str, kecil: bool) -> String {
        Strip { h: self, nama, kecil }.render().unwrap_or_default()
    }
}

/// Hitungan per cabang.
pub fn hitung_per_cabang(baris: &[Baris]) -> HashMap<i64, Hitung> {
    let mut h: HashMap<i64, Hitung> = HashMap::new();
    for b in baris {
        h.entry(b.cabang_id).or_default().tambah(b);
    }
    h
}

// ---------- Pilihan cabang (filter dan form) ----------

pub struct Grup {
    pub klien_id: i64,
    pub klien: String,
    pub cabang: Vec<(i64, String)>,
}

/// Cabang yang boleh dilihat pelaku, dikelompokkan per klien.
/// `form`: hanya cabang dan klien aktif, ditambah cabang `sertakan` (cabang aset sekarang).
pub async fn pilihan_cabang(db: &SqlitePool, sesi: &Sesi, form: bool, klien: Option<i64>, sertakan: i64) -> sqlx::Result<Vec<Grup>> {
    let rows: Vec<(i64, String, i64, String)> = sqlx::query_as(
        "SELECT k.id, k.nama, c.id, c.nama FROM cabang c JOIN klien k ON k.id = c.klien_id
         WHERE (?1 IS NULL OR c.id IN (SELECT value FROM json_each(?1)))
           AND (?2 = 0 OR (c.aktif = 1 AND k.aktif = 1) OR c.id = ?4)
           AND (?3 IS NULL OR k.id = ?3)
         ORDER BY k.nama, c.nama",
    )
    .bind(sesi.filter_cabang())
    .bind(form)
    .bind(klien)
    .bind(sertakan)
    .fetch_all(db)
    .await?;
    let mut grup: Vec<Grup> = Vec::new();
    for (kid, knama, cid, cnama) in rows {
        if grup.last().is_none_or(|g| g.klien_id != kid) {
            grup.push(Grup { klien_id: kid, klien: knama, cabang: Vec::new() });
        }
        grup.last_mut().expect("baru saja ditambah").cabang.push((cid, cnama));
    }
    Ok(grup)
}

// ---------- Daftar ----------

#[derive(Deserialize, Default)]
pub struct Filter {
    pub q: Option<String>,
    pub klien: Option<String>,
    pub cabang: Option<String>,
    pub jenis: Option<String>,
    pub status: Option<String>,
    pub pantau: Option<String>,
    pub perlu_dilengkapi: Option<String>,
    pub perlu_dicek: Option<String>,
    pub os_habis: Option<String>,
    pub hal: Option<String>,
    pub tersimpan: Option<String>,
}

impl Filter {
    /// Query string tanpa `hal`, untuk tautan halaman berikutnya/sebelumnya.
    fn query(&self) -> String {
        query(&[
            ("q", &self.q),
            ("klien", &self.klien),
            ("cabang", &self.cabang),
            ("jenis", &self.jenis),
            ("status", &self.status),
            ("pantau", &self.pantau),
            ("perlu_dilengkapi", &self.perlu_dilengkapi),
            ("perlu_dicek", &self.perlu_dicek),
            ("os_habis", &self.os_habis),
        ])
    }

    fn jumlah(&self) -> usize {
        [&self.klien, &self.cabang, &self.jenis, &self.status, &self.pantau, &self.perlu_dilengkapi, &self.perlu_dicek, &self.os_habis]
            .iter()
            .filter(|v| isi(v).is_some())
            .count()
    }
}

#[derive(sqlx::FromRow, Clone)]
pub struct Baris {
    pub id: i64,
    pub nama: String,
    pub jenis: String,
    pub status: String,
    pub perlu_dilengkapi: bool,
    pub pemakai: Option<String>,
    pub alias: Option<String>,
    pub kode_aset: String,
    pub merek: Option<String>,
    pub model: Option<String>,
    pub nomor_seri: Option<String>,
    pub tgl_beli: Option<String>,
    pub garansi_sampai: Option<String>,
    pub harga_beli: Option<i64>,
    pub catatan: Option<String>,
    pub jadwal_hari: i64,
    pub jadwal_mulai: Option<String>,
    pub jadwal_selesai: Option<String>,
    pub cabang_id: i64,
    pub cabang: String,
    pub offset: i64,
    pub klien: String,
    pub koneksi: Option<String>,
    pub terakhir: Option<String>,
    pub terakhir_unix: Option<i64>,
    pub perlu_dicek: bool,
    pub os: Option<String>,
    pub hari_ini: String,
    /// FR-22: tanggal terakhir Windows-nya didukung, jika sudah lewat
    #[sqlx(skip)]
    pub os_habis: Option<&'static str>,
    #[sqlx(skip)]
    pub pantau: &'static str,
    #[sqlx(skip)]
    pub pantau_label: &'static str,
    #[sqlx(skip)]
    pub jenis_label: &'static str,
    #[sqlx(skip)]
    pub status_label: &'static str,
}

impl Baris {
    /// "Windows 10 Pro 22H2, habis 14 Okt 2025"
    fn teks_os(&self) -> Option<String> {
        Some(format!("{}, habis {}", self.os.as_ref()?, tanggal(self.os_habis?)))
    }
}

#[derive(Template)]
#[template(path = "aset.html")]
struct HalamanDaftar {
    menu: &'static str,
    sesi: Sesi,
    q: String,
    klien_dipilih: i64,
    cabang_dipilih: i64,
    jenis: Vec<Opsi>,
    status: Vec<Opsi>,
    pantau: Vec<Opsi>,
    dilengkapi: bool,
    dicek: bool,
    os_habis: bool,
    jumlah_filter: usize,
    grup: Vec<Grup>,
    kelompok: Vec<Kelompok>,
    /// jumlah kelompok (yang dipaging) dan jumlah aset
    total: usize,
    jumlah_aset: usize,
    dari: usize,
    hal: usize,
    query: String,
    pesan: Option<&'static str>,
}

/// Unit sejenis di daftar aset: nama dasar, cabang, dan jenis sama ("UPS APC-01" … "UPS APC-04" → "UPS APC").
/// Kelompok berisi satu unit tampil sebagai baris biasa.
pub struct Kelompok {
    pub nama: String,
    pub unit: Vec<Baris>,
    /// status pantau terburuk di antara unitnya
    pub pantau: &'static str,
    pub pantau_label: &'static str,
    pub rusak: usize,
    pub pensiun: usize,
    pub perlu_dicek: bool,
    pub perlu_dilengkapi: bool,
}

/// "UPS APC-01" → "UPS APC", "PC-FIN-003" → "PC-FIN". Nama tanpa angka di akhir tidak diubah.
fn nama_dasar(nama: &str) -> &str {
    let tanpa_angka = nama.trim_end_matches(|c: char| c.is_ascii_digit());
    let dasar = tanpa_angka.trim_end_matches(['-', '_', ' ', '.', '#']);
    if tanpa_angka.len() == nama.len() || dasar.is_empty() { nama } else { dasar }
}

/// Urutan dari `cari` dipertahankan: kelompok muncul di posisi unit pertamanya (yang bermasalah tetap di atas).
fn kelompokkan(baris: Vec<Baris>) -> Vec<Kelompok> {
    let mut posisi: HashMap<(String, i64, String), usize> = HashMap::new();
    let mut hasil: Vec<Kelompok> = Vec::new();
    for b in baris {
        let kunci = (nama_dasar(&b.nama).to_lowercase(), b.cabang_id, b.jenis.clone());
        if let Some(&i) = posisi.get(&kunci) {
            hasil[i].unit.push(b);
            continue;
        }
        posisi.insert(kunci, hasil.len());
        let nama = nama_dasar(&b.nama).to_owned();
        hasil.push(Kelompok { nama, unit: vec![b], pantau: "", pantau_label: "", rusak: 0, pensiun: 0, perlu_dicek: false, perlu_dilengkapi: false });
    }
    for k in &mut hasil {
        // PANTAU urut dari yang terburuk
        k.pantau = PANTAU.iter().map(|p| p.0).find(|p| k.unit.iter().any(|b| b.pantau == *p)).unwrap_or("tidak-dipantau");
        k.pantau_label = label(&PANTAU, k.pantau);
        k.rusak = k.unit.iter().filter(|b| b.status == "rusak").count();
        k.pensiun = k.unit.iter().filter(|b| b.status == "dipensiunkan").count();
        k.perlu_dicek = k.unit.iter().any(|b| b.perlu_dicek);
        k.perlu_dilengkapi = k.unit.iter().any(|b| b.perlu_dilengkapi);
    }
    hasil
}

pub async fn cari(db: &SqlitePool, sesi: &Sesi, f: &Filter) -> sqlx::Result<Vec<Baris>> {
    cari_di(db, sesi.filter_cabang(), f).await
}

/// `cabang_boleh`: hasil `Sesi::filter_cabang`
pub async fn cari_di(db: &SqlitePool, cabang_boleh: Option<String>, f: &Filter) -> sqlx::Result<Vec<Baris>> {
    let kini = sekarang();
    let q = isi(&f.q).map(|q| format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    let mut baris: Vec<Baris> = sqlx::query_as(
        "SELECT a.id, a.nama, a.jenis, a.status, a.perlu_dilengkapi = 1 AS perlu_dilengkapi, a.pemakai, a.alias,
                a.kode_aset, a.merek, a.model, a.nomor_seri, a.tgl_beli, a.garansi_sampai, a.harga_beli, a.catatan,
                coalesce(j.jadwal_hari, a.jadwal_hari) AS jadwal_hari, coalesce(j.jadwal_mulai, a.jadwal_mulai) AS jadwal_mulai,
                coalesce(j.jadwal_selesai, a.jadwal_selesai) AS jadwal_selesai,
                c.id AS cabang_id, c.nama AS cabang, c.utc_offset_menit AS offset, k.nama AS klien,
                coalesce(g.status_koneksi, iif(unixepoch(a.dicek_at) >= ?9, a.cek_status, NULL)) AS koneksi,
                coalesce(g.terakhir_melapor, a.menjawab_at) AS terakhir, unixepoch(coalesce(g.terakhir_melapor, a.menjawab_at)) AS terakhir_unix,
                coalesce(g.perlu_dicek, 0) = 1 AS perlu_dicek, g.os, date('now', c.utc_offset_menit || ' minutes') AS hari_ini
         FROM aset a
         JOIN cabang c ON c.id = a.cabang_id
         JOIN klien k ON k.id = a.klien_id
         LEFT JOIN agent g ON g.aset_id = a.id AND g.aktif = 1
         LEFT JOIN cabang j ON j.id = a.cabang_id AND a.jadwal_hari = 0 AND a.ikut_cabang = 1 -- FR-23
         WHERE (?1 IS NULL OR a.cabang_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR a.klien_id = ?2)
           AND (?3 IS NULL OR a.cabang_id = ?3)
           AND (?4 IS NULL OR a.jenis = ?4)
           AND (?5 IS NULL OR a.status = ?5 OR (?5 = 'dipakai' AND a.status <> 'dipensiunkan'))
           AND (?6 = 0 OR a.perlu_dilengkapi = 1)
           AND (?7 = 0 OR g.perlu_dicek = 1)
           AND (?8 IS NULL OR a.nama LIKE ?8 ESCAPE '\\' OR a.kode_aset LIKE ?8 ESCAPE '\\'
                OR a.nomor_seri LIKE ?8 ESCAPE '\\' OR a.pemakai LIKE ?8 ESCAPE '\\' OR a.alias LIKE ?8 ESCAPE '\\')
         ORDER BY a.nama COLLATE NOCASE, a.id",
    )
    .bind(cabang_boleh)
    .bind(angka(&f.klien))
    .bind(angka(&f.cabang))
    .bind(isi(&f.jenis))
    .bind(isi(&f.status))
    .bind(isi(&f.perlu_dilengkapi).is_some())
    .bind(isi(&f.perlu_dicek).is_some())
    .bind(q)
    .bind(kini - agent::batas_lapor())
    .fetch_all(db)
    .await?;
    // ponytail: status pantau dihitung di Rust untuk semua baris yang cocok, lalu dipotong per halaman.
    // Cukup untuk ribuan aset (NFR-07); pindah ke SQL jika aset puluhan ribu.
    let libur = libur::berlaku(db, kini).await?;
    for b in &mut baris {
        let lokal = waktu_lokal(kini, b.offset);
        let hari = b.jadwal_hari & !libur.get(&b.cabang_id).map_or(0, |l| l.dicoret);
        b.pantau = status_pantau(b.koneksi.as_deref(), hari, b.jadwal_mulai.as_deref(), b.jadwal_selesai.as_deref(), lokal);
        (b.pantau_label, b.jenis_label, b.status_label) = (label(&PANTAU, b.pantau), label(&JENIS, &b.jenis), label(&STATUS, &b.status));
        b.os_habis = b.os.as_deref().and_then(agent::dukungan_windows).filter(|t| **t < *b.hari_ini);
    }
    if isi(&f.os_habis).is_some() {
        baris.retain(|b| b.os_habis.is_some());
    }
    if let Some(p) = isi(&f.pantau) {
        // aset yang dipensiunkan hanya ikut jika status asetnya memang difilter, supaya sama dengan angka di beranda
        baris.retain(|b| b.pantau == p && (b.status != "dipensiunkan" || isi(&f.status).is_some()));
    }
    // yang bermasalah di atas, sisanya urut nama
    baris.sort_by_key(|b| b.pantau != "bermasalah");
    Ok(baris)
}

pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let (grup, semua) = match tokio::try_join!(pilihan_cabang(&db, &sesi, false, None, 0), cari(&db, &sesi, &f)) {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let jumlah_aset = semua.len();
    let kelompok = kelompokkan(semua);
    let total = kelompok.len();
    let hal = (angka(&f.hal).unwrap_or(1).max(1) as usize).min(total.div_ceil(PER_HALAMAN).max(1));
    let dari = (hal - 1) * PER_HALAMAN;
    let kelompok = kelompok.into_iter().skip(dari).take(PER_HALAMAN).collect();
    let pesan = match f.tersimpan.as_deref() {
        Some("hapus") => Some("Aset dihapus."),
        Some("tambah") => Some("Aset ditambahkan."),
        Some("status") => Some("Status aset diubah."),
        _ => None,
    };
    let h = HalamanDaftar {
        menu: "aset",
        sesi,
        q: isi(&f.q).unwrap_or_default().to_owned(),
        klien_dipilih: angka(&f.klien).unwrap_or(0),
        cabang_dipilih: angka(&f.cabang).unwrap_or(0),
        jenis: opsi(&JENIS, isi(&f.jenis).unwrap_or_default()),
        status: opsi(&STATUS_FILTER, isi(&f.status).unwrap_or_default()),
        pantau: opsi(&PANTAU, isi(&f.pantau).unwrap_or_default()),
        dilengkapi: isi(&f.perlu_dilengkapi).is_some(),
        dicek: isi(&f.perlu_dicek).is_some(),
        os_habis: isi(&f.os_habis).is_some(),
        jumlah_filter: f.jumlah(),
        grup,
        kelompok,
        total,
        jumlah_aset,
        dari,
        hal,
        query: f.query(),
        pesan,
    };
    halaman(StatusCode::OK, h)
}

// ---------- Simpan ----------

/// Isian form apa adanya (untuk ditampilkan lagi saat ada error).
#[derive(Default)]
pub struct Data {
    pub nama: String,
    pub jenis: String,
    pub status: String,
    pub merek: String,
    pub model: String,
    pub nomor_seri: String,
    pub cabang_id: i64,
    pub pemakai: String,
    pub alias: String,
    pub rustdesk_id: String,
    pub alamat_ip: String,
    pub penjaga: bool,
    pub tgl_beli: String,
    pub garansi_sampai: String,
    pub harga: String,
    /// kode di JADWAL; `hari` dan jamnya hanya dipakai untuk "sendiri"
    pub jadwal: String,
    pub hari: i64,
    pub mulai: String,
    pub selesai: String,
    pub catatan: String,
    pub versi: i64,
    /// tambah saja: banyaknya aset sejenis yang dibuat sekaligus (0 dianggap 1)
    pub jumlah: i64,
}

impl Data {
    fn dari_nilai(n: Nilai, versi: i64) -> Data {
        Data {
            nama: n.nama,
            jenis: n.jenis,
            status: n.status,
            merek: n.merek.unwrap_or_default(),
            model: n.model.unwrap_or_default(),
            nomor_seri: n.nomor_seri.unwrap_or_default(),
            cabang_id: n.cabang_id,
            pemakai: n.pemakai.unwrap_or_default(),
            alias: n.alias.unwrap_or_default(),
            rustdesk_id: n.rustdesk_id.unwrap_or_default(),
            alamat_ip: n.alamat_ip.unwrap_or_default(),
            penjaga: n.penjaga,
            tgl_beli: n.tgl_beli.unwrap_or_default(),
            garansi_sampai: n.garansi_sampai.unwrap_or_default(),
            harga: n.harga_beli.map(ribuan).unwrap_or_default(),
            jadwal: JADWAL[if n.jadwal_hari != 0 { 1 } else if n.ikut_cabang { 0 } else { 2 }].0.into(),
            hari: n.jadwal_hari,
            mulai: n.jadwal_mulai.unwrap_or_default(),
            selesai: n.jadwal_selesai.unwrap_or_default(),
            catatan: n.catatan.unwrap_or_default(),
            versi,
            jumlah: 1,
        }
    }

    fn dari_isian(f: &Isian) -> Data {
        let t = |k| isian(f, k).trim().to_owned();
        Data {
            nama: t("nama"),
            jenis: t("jenis"),
            status: t("status"),
            merek: t("merek"),
            model: t("model"),
            nomor_seri: t("nomor_seri").to_uppercase(), // BR-10
            cabang_id: t("cabang_id").parse().unwrap_or(0),
            pemakai: t("pemakai"),
            alias: t("alias"),
            rustdesk_id: t("rustdesk_id").replace(' ', ""), // RustDesk menampilkannya "123 456 789"
            alamat_ip: t("alamat_ip"),
            penjaga: !t("penjaga").is_empty(),
            tgl_beli: t("tgl_beli"),
            garansi_sampai: t("garansi_sampai"),
            harga: t("harga_beli"),
            jadwal: t("jadwal"),
            hari: hari_isian(f),
            mulai: t("jadwal_mulai"),
            selesai: t("jadwal_selesai"),
            catatan: t("catatan"),
            versi: t("versi").parse().unwrap_or(0),
            jumlah: t("jumlah").parse().unwrap_or(1),
        }
    }
}

/// Nilai yang disimpan di tabel aset. Juga dipakai untuk diff audit.
#[derive(sqlx::FromRow, Serialize, Default)]
pub struct Nilai {
    pub cabang_id: i64,
    pub nama: String,
    pub jenis: String,
    pub status: String,
    pub merek: Option<String>,
    pub model: Option<String>,
    pub nomor_seri: Option<String>,
    pub pemakai: Option<String>,
    pub tgl_beli: Option<String>,
    pub garansi_sampai: Option<String>,
    pub harga_beli: Option<i64>,
    pub jadwal_hari: i64,
    pub jadwal_mulai: Option<String>,
    pub jadwal_selesai: Option<String>,
    pub catatan: Option<String>,
    pub alias: Option<String>,
    pub rustdesk_id: Option<String>,
    pub alamat_ip: Option<String>,
    pub penjaga: bool,
    /// hanya berarti tanpa jadwal sendiri
    pub ikut_cabang: bool,
}

type Q<'q> = sqlx::query::Query<'q, sqlx::Sqlite, <sqlx::Sqlite as sqlx::Database>::Arguments>;

/// Bind 20 kolom Nilai sesuai urutan kolom di INSERT/UPDATE.
fn ikat<'q>(q: Q<'q>, n: &Nilai) -> Q<'q> {
    q.bind(n.cabang_id)
        .bind(&n.nama)
        .bind(&n.jenis)
        .bind(&n.status)
        .bind(&n.merek)
        .bind(&n.model)
        .bind(&n.nomor_seri)
        .bind(&n.pemakai)
        .bind(&n.tgl_beli)
        .bind(&n.garansi_sampai)
        .bind(n.harga_beli)
        .bind(n.jadwal_hari)
        .bind(&n.jadwal_mulai)
        .bind(&n.jadwal_selesai)
        .bind(&n.catatan)
        .bind(&n.alias)
        .bind(&n.rustdesk_id)
        .bind(&n.alamat_ip)
        .bind(n.penjaga)
        .bind(n.ikut_cabang)
}

async fn nilai<'e>(db: impl SqliteExecutor<'e>, id: i64) -> sqlx::Result<Nilai> {
    sqlx::query_as(
        "SELECT cabang_id, nama, jenis, status, merek, model, nomor_seri, pemakai, tgl_beli, garansi_sampai,
                harga_beli, jadwal_hari, jadwal_mulai, jadwal_selesai, catatan, alias, rustdesk_id, alamat_ip, penjaga = 1 AS penjaga,
                ikut_cabang = 1 AS ikut_cabang
         FROM aset WHERE id = ?",
    )
    .bind(id)
    .fetch_one(db)
    .await
}

/// Aset lain di klien cabang itu yang memakai nomor seri ini (BR-10).
async fn seri_kembar<'e>(db: impl SqliteExecutor<'e>, cabang_id: i64, seri: &str, kecuali: Option<i64>) -> sqlx::Result<Option<(i64, String)>> {
    sqlx::query_as("SELECT id, nama FROM aset WHERE klien_id = (SELECT klien_id FROM cabang WHERE id = ?) AND nomor_seri = ? AND id IS NOT ?")
        .bind(cabang_id)
        .bind(seri)
        .bind(kecuali)
        .fetch_optional(db)
        .await
}

/// Cek isian yang tidak butuh database, lalu ubah ke Nilai.
pub fn periksa(d: &Data) -> Result<Nilai, Gagal> {
    let batas = [
        ("merek", &d.merek, 50, "Merek maksimal 50 karakter"),
        ("model", &d.model, 100, "Model maksimal 100 karakter"),
        ("nomor_seri", &d.nomor_seri, 100, "Nomor seri maksimal 100 karakter"),
        ("pemakai", &d.pemakai, 100, "Pemakai maksimal 100 karakter"),
        ("alias", &d.alias, 100, "Alias maksimal 100 karakter"),
        ("catatan", &d.catatan, 1000, "Catatan maksimal 1.000 karakter"),
    ];
    if !(1..=100).contains(&panjang(&d.nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if label(&JENIS, &d.jenis).is_empty() {
        return Err(Gagal::Isian("jenis", "Pilih jenis aset"));
    }
    if label(&STATUS, &d.status).is_empty() {
        return Err(Gagal::Isian("status", "Pilih status aset"));
    }
    if let Some(&(kolom, _, _, pesan)) = batas.iter().find(|(_, teks, maks, _)| panjang(teks) > *maks) {
        return Err(Gagal::Isian(kolom, pesan));
    }
    if !d.rustdesk_id.is_empty() && !pantauit_shared::id_rustdesk_sah(&d.rustdesk_id) {
        return Err(Gagal::Isian("rustdesk_id", "ID RustDesk 6-32 karakter: angka, huruf, strip, atau garis bawah"));
    }
    let alamat_ip = if d.alamat_ip.is_empty() || !DICEK_PENJAGA.contains(&d.jenis.as_str()) {
        None
    } else {
        let ip: Ipv4Addr = d.alamat_ip.parse().map_err(|_| Gagal::Isian("alamat_ip", "Alamat IP tidak valid. Contoh: 192.168.1.50"))?;
        if !pantauit_shared::boleh_dicek(ip) {
            return Err(Gagal::Isian("alamat_ip", "Harus alamat jaringan lokal: 192.168.x.x, 10.x.x.x, atau 172.16.x.x sampai 172.31.x.x"));
        }
        Some(ip.to_string())
    };
    let harga_beli = baca_rupiah(&d.harga).map_err(|p| Gagal::Isian("harga_beli", p))?;
    if d.jadwal == "sendiri" && d.hari == 0 {
        return Err(Gagal::Isian("jadwal", "Pilih minimal satu hari"));
    }
    let jadwal_hari = if matches!(d.jadwal.as_str(), "cabang" | "tanpa") { 0 } else { d.hari };
    let (jadwal_mulai, jadwal_selesai) = jam_jadwal(jadwal_hari, &d.mulai, &d.selesai)?;
    Ok(Nilai {
        cabang_id: d.cabang_id,
        nama: d.nama.clone(),
        jenis: d.jenis.clone(),
        status: d.status.clone(),
        merek: opsional(&d.merek),
        model: opsional(&d.model),
        nomor_seri: opsional(&d.nomor_seri),
        pemakai: opsional(&d.pemakai),
        tgl_beli: opsional(&d.tgl_beli),
        garansi_sampai: opsional(&d.garansi_sampai),
        harga_beli,
        jadwal_hari,
        jadwal_mulai,
        jadwal_selesai,
        catatan: opsional(&d.catatan),
        alias: opsional(&d.alias),
        rustdesk_id: opsional(&d.rustdesk_id),
        alamat_ip,
        penjaga: d.penjaga && KOMPUTER.contains(&d.jenis.as_str()) && d.status != "dipensiunkan",
        // impor tidak punya isian jadwal: HP biasa dimatikan kapan saja, sisanya ikut cabang
        ikut_cabang: d.jadwal != "tanpa" && !(d.jadwal.is_empty() && d.jenis == "hp"),
    })
}

/// INSERT satu aset (tanpa audit). Dipakai form dan impor.
pub async fn sisipkan<'e>(db: impl SqliteExecutor<'e>, klien_id: i64, n: &Nilai) -> sqlx::Result<i64> {
    let q = sqlx::query(
        "INSERT INTO aset (klien_id, cabang_id, nama, jenis, status, merek, model, nomor_seri, pemakai, tgl_beli,
                           garansi_sampai, harga_beli, jadwal_hari, jadwal_mulai, jadwal_selesai, catatan, alias, rustdesk_id, alamat_ip,
                           penjaga, ikut_cabang)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    );
    Ok(ikat(q.bind(klien_id), n).execute(db).await?.last_insert_rowid())
}

/// Batas satu penjaga (FR-19): perangkat ke-101 di cabang itu tidak akan pernah dicek, jadi ditolak saat disimpan.
async fn penjaga_penuh(tx: &mut SqliteConnection, n: &Nilai, id: Option<i64>) -> sqlx::Result<bool> {
    if n.alamat_ip.is_none() || n.status == "dipensiunkan" {
        return Ok(false);
    }
    let lain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM aset WHERE cabang_id = ? AND alamat_ip IS NOT NULL AND status <> 'dipensiunkan' AND id IS NOT ?",
    )
    .bind(n.cabang_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(lain >= pantauit_shared::MAKS_CEK as i64)
}

/// Tambah (`id` None) atau ubah aset + audit dalam satu transaction.
pub async fn simpan(db: &SqlitePool, pelaku: &Sesi, id: Option<i64>, d: &Data) -> Result<i64, Gagal> {
    let n = periksa(d)?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;

    // ubah: aset harus ada dan terlihat oleh pelaku, dicek paling awal (EC-13)
    let lama: Option<(i64, i64, String, i64)> = match id {
        Some(id) => sqlx::query_as("SELECT klien_id, versi, status, cabang_id FROM aset WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?,
        None => None,
    };
    if id.is_some() && !lama.as_ref().is_some_and(|l| pelaku.boleh_cabang(l.3)) {
        return Err(Gagal::TidakAda);
    }

    // tanggal: format sah, tgl beli ≤ hari ini (pakai WIT supaya tidak ada zona yang "kecepatan"), garansi ≥ tgl beli
    let (beli_sah, garansi_sah, beli_lewat): (bool, bool, bool) =
        sqlx::query_as("SELECT ?1 IS NULL OR ?1 IS date(?1), ?2 IS NULL OR ?2 IS date(?2), ?1 > date('now', '+9 hours')")
            .bind(&n.tgl_beli)
            .bind(&n.garansi_sampai)
            .fetch_one(&mut *tx)
            .await?;
    if !beli_sah {
        return Err(Gagal::Isian("tgl_beli", "Tanggal beli tidak valid"));
    }
    if beli_lewat {
        return Err(Gagal::Isian("tgl_beli", "Tanggal beli tidak boleh lewat dari hari ini"));
    }
    if !garansi_sah {
        return Err(Gagal::Isian("garansi_sampai", "Tanggal garansi tidak valid"));
    }
    if let (Some(b), Some(g)) = (&n.tgl_beli, &n.garansi_sampai)
        && g < b
    {
        return Err(Gagal::Isian("garansi_sampai", "Garansi sampai tidak boleh sebelum tanggal beli"));
    }

    // cabang: harus terlihat oleh pelaku (BR-04)
    let cabang: Option<(i64, bool)> =
        sqlx::query_as("SELECT c.klien_id, c.aktif = 1 AND k.aktif = 1 FROM cabang c JOIN klien k ON k.id = c.klien_id WHERE c.id = ?")
            .bind(n.cabang_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((klien_id, cabang_aktif)) = cabang.filter(|_| pelaku.boleh_cabang(n.cabang_id)) else {
        return Err(Gagal::Isian("cabang_id", "Pilih cabang"));
    };

    if penjaga_penuh(&mut tx, &n, id).await? {
        return Err(Gagal::Isian("alamat_ip", "Satu cabang maksimal 100 alamat IP"));
    }

    // (id, detail audit) per aset yang disimpan
    let mut tersimpan: Vec<(i64, Map<String, Value>)> = Vec::new();
    let aksi = match id {
        None => {
            if !cabang_aktif {
                return Err(Gagal::Isian("cabang_id", "Cabang ini nonaktif. Pilih cabang lain."));
            }
            let jumlah = d.jumlah.max(1);
            if jumlah > 100 {
                return Err(Gagal::Isian("jumlah", "Jumlah unit maksimal 100"));
            }
            if jumlah > 1 && n.nomor_seri.is_some() {
                return Err(Gagal::Isian("nomor_seri", "Kosongkan nomor seri jika jumlah unit lebih dari 1. Isi nanti di tiap aset."));
            }
            if let Some(seri) = &n.nomor_seri
                && seri_kembar(&mut *tx, n.cabang_id, seri, None).await?.is_some()
            {
                return Err(Gagal::Isian("nomor_seri", SERI_KEMBAR));
            }
            if jumlah > 1 && n.alamat_ip.is_some() {
                return Err(Gagal::Isian("alamat_ip", "Kosongkan alamat IP jika jumlah unit lebih dari 1. Isi nanti di tiap aset."));
            }
            // banyak unit: nama bernomor urut, "UPS" → UPS-01, UPS-02, ...; "UPS-05" → UPS-05, UPS-06, ...
            let mut n = Nilai { penjaga: false, ..n }; // dipilih setelah agent-nya terpasang
            if jumlah > 1 && !n.nama.ends_with(|c: char| c.is_ascii_digit()) {
                n.nama.push_str("-01");
            }
            for _ in 0..jumlah {
                if panjang(&n.nama) > 100 {
                    return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
                }
                let id = sisipkan(&mut *tx, klien_id, &n).await.map_err(|e| Gagal::unik(e, "nomor_seri", SERI_KEMBAR))?;
                let mut detail = json!(n).as_object().cloned().unwrap_or_default();
                detail.retain(|_, v| !v.is_null() && *v != false);
                tersimpan.push((id, detail));
                n.nama = nama_berikutnya(&n.nama);
            }
            "aset.buat"
        }
        Some(id) => {
            let (klien_lama, versi, status_lama, _) = lama.expect("sudah dicek di atas");
            let nilai_lama = nilai(&mut *tx, id).await?;
            let mut n = n;
            if !pelaku.lihat_jaringan && DICEK_PENJAGA.contains(&n.jenis.as_str()) {
                n.alamat_ip = nilai_lama.alamat_ip.clone(); // BR-22: tidak tampil di formnya, jadi jangan sampai terhapus
            }
            if versi != d.versi {
                return Err(Gagal::Isian("umum", DIUBAH_ORANG_LAIN));
            }
            if klien_id != klien_lama {
                return Err(Gagal::Isian("cabang_id", "Aset hanya bisa dipindah ke cabang lain di klien yang sama."));
            }
            if !cabang_aktif && n.cabang_id != nilai_lama.cabang_id {
                return Err(Gagal::Isian("cabang_id", "Cabang ini nonaktif. Pilih cabang lain."));
            }
            if let Some(seri) = &n.nomor_seri
                && seri_kembar(&mut *tx, n.cabang_id, seri, Some(id)).await?.is_some()
            {
                return Err(Gagal::Isian("nomor_seri", SERI_KEMBAR));
            }
            // satu penjaga per cabang: yang baru menggantikan yang lama
            let digantikan: Vec<i64> = if n.penjaga {
                sqlx::query_scalar(
                    "UPDATE aset SET penjaga = 0, versi = versi + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                     WHERE cabang_id = ? AND penjaga = 1 AND id <> ? RETURNING id",
                )
                .bind(n.cabang_id)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?
            } else {
                Vec::new()
            };
            // EC-12: versi di WHERE menjaga dari simpan bersamaan
            let hasil = ikat(
                sqlx::query(
                    "UPDATE aset SET cabang_id = ?, nama = ?, jenis = ?, status = ?, merek = ?, model = ?, nomor_seri = ?,
                            pemakai = ?, tgl_beli = ?, garansi_sampai = ?, harga_beli = ?, jadwal_hari = ?, jadwal_mulai = ?,
                            jadwal_selesai = ?, catatan = ?, alias = ?, rustdesk_id = ?, alamat_ip = ?, penjaga = ?, ikut_cabang = ?,
                            perlu_dilengkapi = 0, versi = versi + 1,
                            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                     WHERE id = ? AND versi = ?",
                ),
                &n,
            )
            .bind(id)
            .bind(versi)
            .execute(&mut *tx)
            .await
            .map_err(|e| Gagal::unik(e, "nomor_seri", SERI_KEMBAR))?;
            if hasil.rows_affected() == 0 {
                return Err(Gagal::Isian("umum", DIUBAH_ORANG_LAIN));
            }
            if n.alamat_ip != nilai_lama.alamat_ip || n.cabang_id != nilai_lama.cabang_id {
                // hasil cek dan MAC alamat lama tidak berlaku untuk alamat baru
                sqlx::query("UPDATE aset SET cek_status = NULL, dicek_at = NULL, menjawab_at = NULL, cek_gagal = 0, mac = NULL WHERE id = ?")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            let (lama, baru) = (json!(nilai_lama), json!(n));
            let mut detail = Map::new();
            for (k, v) in baru.as_object().into_iter().flatten() {
                if lama[k] != *v {
                    detail.insert(k.clone(), json!([lama[k], v]));
                }
            }
            if n.status == "dipensiunkan" && status_lama != "dipensiunkan" && cabut_token(&mut tx, id).await? {
                detail.insert("token_agent".into(), json!("dicabut"));
            }
            tersimpan.push((id, detail));
            tersimpan.extend(digantikan.into_iter().map(|id| (id, Map::from_iter([("penjaga".into(), json!([true, false]))]))));
            "aset.ubah"
        }
    };
    for (id, detail) in &tersimpan {
        catat_aset(&mut tx, pelaku, aksi, *id, klien_id, detail.clone()).await?;
    }
    jaringan::kenali(&mut tx, d.cabang_id, sekarang()).await?;
    tx.commit().await?;
    Ok(tersimpan[0].0)
}

/// BR-15: aset dipensiunkan → token agent aktif dicabut. true jika ada yang dicabut.
async fn cabut_token(tx: &mut SqliteConnection, aset_id: i64) -> sqlx::Result<bool> {
    let dicabut = sqlx::query("UPDATE agent SET aktif = 0, dicabut_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE aset_id = ? AND aktif = 1")
        .bind(aset_id)
        .execute(&mut *tx)
        .await?;
    Ok(dicabut.rows_affected() > 0)
}

async fn catat_aset(tx: &mut SqliteConnection, pelaku: &Sesi, aksi: &'static str, id: i64, klien_id: i64, detail: Map<String, Value>) -> sqlx::Result<()> {
    let a = Audit {
        pengguna_id: Some(pelaku.pengguna_id),
        aksi,
        objek_tipe: Some("aset"),
        objek_id: Some(id),
        klien_id: Some(klien_id),
        detail: Some(Value::Object(detail)),
        ip: pelaku.ip.as_deref(),
    };
    audit::catat(&mut *tx, a).await
}

/// Ubah status beberapa aset sekaligus (centang di daftar Aset). Satu transaction: satu aset tak terlihat
/// oleh pelaku → semuanya batal (404). Audit per aset sama seperti ubah lewat form. Mengembalikan jumlah yang berubah.
pub async fn ubah_status_banyak(db: &SqlitePool, pelaku: &Sesi, ids: &[i64], status: &str) -> Result<usize, Gagal> {
    if label(&STATUS, status).is_empty() {
        return Err(Gagal::Isian("status", "Pilih status baru"));
    }
    if ids.is_empty() {
        return Err(Gagal::Isian("id", "Centang dulu aset yang mau diubah statusnya."));
    }
    if ids.len() > 500 {
        return Err(Gagal::Isian("id", "Maksimal 500 aset sekali ubah."));
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut diubah = 0;
    for &id in ids {
        let lama: Option<(i64, String, i64)> =
            sqlx::query_as("SELECT klien_id, status, cabang_id FROM aset WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
        let Some((klien_id, lama, _)) = lama.filter(|l| pelaku.boleh_cabang(l.2)) else {
            return Err(Gagal::TidakAda);
        };
        if lama == status {
            continue;
        }
        sqlx::query("UPDATE aset SET status = ?, versi = versi + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let mut detail = Map::new();
        detail.insert("status".into(), json!([lama, status]));
        if status == "dipensiunkan" && cabut_token(&mut tx, id).await? {
            detail.insert("token_agent".into(), json!("dicabut"));
        }
        catat_aset(&mut tx, pelaku, "aset.ubah", id, klien_id, detail).await?;
        diubah += 1;
    }
    tx.commit().await?;
    Ok(diubah)
}

/// BR-05: hanya aset tanpa aktivitas. Pengecekan Superadmin di handler.
pub async fn hapus_aset(db: &SqlitePool, pelaku: &Sesi, id: i64) -> Result<(), Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let aset: Option<(i64, String, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT klien_id, nama, kode_aset, (SELECT count(*) FROM aktivitas WHERE aset_id = aset.id), (SELECT count(*) FROM tiket WHERE aset_id = aset.id),
                (SELECT count(*) FROM komponen WHERE aset_id = aset.id AND dilepas_at IS NOT NULL AND nasib IS NOT 'dipindah')
         FROM aset WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (klien_id, nama, kode, aktivitas, tiket, sparepart) = aset.ok_or(Gagal::TidakAda)?;
    if aktivitas > 0 {
        return Err(Gagal::Isian("umum", "Aset punya riwayat aktivitas. Pensiunkan saja."));
    }
    if tiket > 0 {
        return Err(Gagal::Isian("umum", "Aset ini pernah dilaporkan di tiket. Pensiunkan saja."));
    }
    if sparepart > 0 {
        return Err(Gagal::Isian("umum", "Ada sparepart yang berasal dari aset ini. Pensiunkan saja, supaya catatannya tidak ikut hilang."));
    }
    sqlx::query("DELETE FROM aset WHERE id = ?").bind(id).execute(&mut *tx).await?;
    audit::catat(
        &mut *tx,
        Audit {
            pengguna_id: Some(pelaku.pengguna_id),
            aksi: "aset.hapus",
            objek_tipe: Some("aset"),
            objek_id: Some(id),
            klien_id: Some(klien_id),
            detail: Some(json!({ "nama": nama, "kode_aset": kode })),
            ip: pelaku.ip.as_deref(),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ---------- Form ----------

#[derive(Template)]
#[template(path = "aset-form.html")]
struct HalamanForm {
    menu: &'static str,
    sesi: Sesi,
    id: Option<i64>,
    d: Data,
    grup: Vec<Grup>,
    jenis: Vec<Opsi>,
    status: Vec<Opsi>,
    jadwal: Vec<Opsi>,
    hari: Vec<Opsi>,
    zona: &'static str,
    /// jumlah aktivitas, untuk panel hapus (form ubah)
    aktivitas: i64,
    kembar: Option<(i64, String)>,
    /// nama aset sumber saat menduplikat
    salinan: Option<String>,
    /// (alamat IP, perangkatnya) di jaringan cabang ini yang belum tercatat
    temuan: Vec<(String, String)>,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

type IsiForm = (Vec<Grup>, Option<i64>, i64, Option<(i64, String)>, Vec<(String, String)>);

/// Pilihan cabang, zona cabang terpilih, jumlah aktivitas, aset kembar (jika error nomor seri), dan perangkat di jaringannya.
async fn muat_form(db: &SqlitePool, sesi: &Sesi, id: Option<i64>, d: &Data, pesan: &str) -> sqlx::Result<IsiForm> {
    let klien: Option<i64> = match id {
        Some(id) => sqlx::query_scalar("SELECT klien_id FROM aset WHERE id = ?").bind(id).fetch_optional(db).await?,
        None => None,
    };
    let grup = pilihan_cabang(db, sesi, true, klien, d.cabang_id).await?;
    let offset: Option<i64> =
        sqlx::query_scalar("SELECT utc_offset_menit FROM cabang WHERE id = ?").bind(d.cabang_id).fetch_optional(db).await?;
    let aktivitas: i64 = sqlx::query_scalar("SELECT count(*) FROM aktivitas WHERE aset_id = ?").bind(id).fetch_one(db).await?;
    let kembar = if pesan == SERI_KEMBAR { seri_kembar(db, d.cabang_id, &d.nomor_seri, id).await? } else { None };
    let temuan = if sesi.lihat_jaringan && sesi.boleh_cabang(d.cabang_id) { jaringan::pilihan(db, d.cabang_id).await? } else { Vec::new() };
    Ok((grup, offset, aktivitas, kembar, temuan))
}

async fn tampil_form(db: &SqlitePool, sesi: Sesi, id: Option<i64>, d: Data, err: (&'static str, &'static str), salinan: Option<String>) -> Response {
    match muat_form(db, &sesi, id, &d, err.1).await {
        Ok((grup, offset, aktivitas, kembar, temuan)) => {
            let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
            let zona = offset.map_or("waktu cabang", zona);
            let (jenis, status_aset) = (opsi(&JENIS, &d.jenis), opsi(&STATUS, &d.status));
            let (jadwal, hari) = (opsi(&JADWAL, &d.jadwal), opsi_hari(d.hari));
            let h = HalamanForm {
                menu: "aset",
                sesi,
                id,
                d,
                grup,
                jenis,
                status: status_aset,
                jadwal,
                hari,
                zona,
                aktivitas,
                kembar,
                salinan,
                temuan,
                err_kolom: err.0,
                err_pesan: err.1,
            };
            halaman(status, h)
        }
        Err(e) => gagal_server(e),
    }
}

#[derive(Deserialize)]
pub struct QueryBaru {
    cabang: Option<i64>,
    /// id aset yang diduplikat
    dari: Option<String>,
    /// dari halaman perangkat di jaringan (FR-27)
    ip: Option<String>,
    jenis: Option<String>,
    nama: Option<String>,
}

pub async fn form_baru(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryBaru>) -> Response {
    let Some(dari) = q.dari else {
        let d = Data {
            nama: q.nama.unwrap_or_default(),
            jenis: q.jenis.unwrap_or_else(|| "pc".into()),
            alamat_ip: q.ip.unwrap_or_default(),
            status: "aktif".into(),
            cabang_id: q.cabang.unwrap_or(0),
            jadwal: JADWAL[0].0.into(),
            jumlah: 1,
            ..Default::default()
        };
        return tampil_form(&db, sesi, None, d, ("", ""), None).await;
    };
    let Ok(id) = id_url(&dari) else { return tak_ada() };
    let n = match muat_aset(&db, &sesi, id).await {
        Ok(Some((n, _))) => n,
        Ok(None) => return tak_ada(),
        Err(e) => return gagal_server(e),
    };
    let sumber = n.nama.clone();
    let d = salin(Data::dari_nilai(n, 0));
    tampil_form(&db, sesi, None, d, ("", ""), Some(sumber)).await
}

/// Isian form untuk aset sejenis: nomor seri (unik), pemakai, alias, ID RustDesk, dan alamat IP dikosongkan; angka di akhir nama dinaikkan.
fn salin(d: Data) -> Data {
    let nama = nama_berikutnya(&d.nama);
    let kosong = String::new;
    Data { nama, nomor_seri: kosong(), pemakai: kosong(), alias: kosong(), rustdesk_id: kosong(), alamat_ip: kosong(), penjaga: false, ..d }
}

/// "UPS-09" → "UPS-10", "PC-FIN-003" → "PC-FIN-004". Nama tanpa angka di akhir tidak diubah.
fn nama_berikutnya(nama: &str) -> String {
    let depan = nama.trim_end_matches(|c: char| c.is_ascii_digit());
    let angka = &nama[depan.len()..];
    match angka.parse::<u64>() {
        Ok(n) if angka.len() <= 18 => format!("{depan}{:0lebar$}", n + 1, lebar = angka.len()),
        _ => nama.to_owned(),
    }
}

/// Aset + versinya, jika ada dan terlihat oleh sesi (EC-13).
async fn muat_aset(db: &SqlitePool, sesi: &Sesi, id: i64) -> sqlx::Result<Option<(Nilai, i64)>> {
    let lihat: Option<(i64, i64)> = sqlx::query_as("SELECT cabang_id, versi FROM aset WHERE id = ?").bind(id).fetch_optional(db).await?;
    match lihat {
        Some((c, versi)) if sesi.boleh_cabang(c) => Ok(Some((nilai(db, id).await?, versi))),
        _ => Ok(None),
    }
}

pub async fn form_ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match muat_aset(&db, &sesi, id).await {
        Ok(Some((n, versi))) => tampil_form(&db, sesi, Some(id), Data::dari_nilai(n, versi), ("", ""), None).await,
        Ok(None) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

pub async fn tambah(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryBaru>, Form(f): Form<Isian>) -> Response {
    let hasil = proses(&db, sesi, None, f).await;
    match q.cabang {
        // kembali ke daftar perangkat di jaringan, karena biasanya masih ada yang mau dijadikan aset
        Some(id) if q.ip.is_some() && hasil.status().is_redirection() => Redirect::to(&format!("/cabang/{id}/jaringan?tersimpan=1")).into_response(),
        _ => hasil,
    }
}

pub async fn ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<Isian>) -> Response {
    match id_url(&id) {
        Ok(id) => proses(&db, sesi, Some(id), f).await,
        Err(r) => r,
    }
}

async fn proses(db: &SqlitePool, sesi: Sesi, id: Option<i64>, f: Isian) -> Response {
    if let Err(r) = sesi.cek_csrf(isian(&f, "csrf")) {
        return r;
    }
    let d = Data::dari_isian(&f);
    match simpan(db, &sesi, id, &d).await {
        // banyak unit → daftar aset dicari dengan nama tanpa nomor urut, supaya semua unit baru terlihat
        Ok(_) if id.is_none() && d.jumlah > 1 => {
            let q = d.nama.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
            Redirect::to(&format!("/aset?{}tersimpan=tambah", query(&[("q", &Some(q))]))).into_response()
        }
        Ok(id) => Redirect::to(&format!("/aset/{id}?tersimpan=1")).into_response(),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(db, sesi, id, d, (kolom, pesan), None).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

pub async fn ubah_status(State(db): State<SqlitePool>, sesi: Sesi, Form(f): Form<Isian>) -> Response {
    if let Err(r) = sesi.cek_csrf(isian(&f, "csrf")) {
        return r;
    }
    let ids: Vec<i64> = f.iter().filter(|(k, _)| k == "id").filter_map(|(_, v)| v.parse().ok()).collect();
    // kembali ke daftar dengan filter yang sama; hanya karakter hasil `query()` supaya tetap di /aset
    let kembali: String = isian(&f, "kembali").chars().filter(|c| c.is_ascii_alphanumeric() || "-_.~%=&".contains(*c)).collect();
    match ubah_status_banyak(&db, &sesi, &ids, isian(&f, "status").trim()).await {
        Ok(_) => Redirect::to(&format!("/aset?{kembali}tersimpan=status")).into_response(),
        Err(Gagal::Isian(_, pesan)) => galat(StatusCode::UNPROCESSABLE_ENTITY, "Status belum diubah", pesan),
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

pub async fn hapus(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(&f.csrf)) {
        return r; // AC-04.4: IT → 403
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match hapus_aset(&db, &sesi, id).await {
        Ok(()) => Redirect::to("/aset?tersimpan=hapus").into_response(),
        Err(Gagal::Isian(_, pesan)) => galat(StatusCode::CONFLICT, "Aset tidak bisa dihapus", pesan),
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

// ---------- Detail ----------

#[derive(sqlx::FromRow)]
struct Detail {
    id: i64,
    kode_aset: String,
    nama: String,
    jenis: String,
    status: String,
    merek: Option<String>,
    model: Option<String>,
    nomor_seri: Option<String>,
    pemakai: Option<String>,
    alias: Option<String>,
    tgl_beli: Option<String>,
    garansi_sampai: Option<String>,
    harga_beli: Option<i64>,
    perlu_dilengkapi: bool,
    jadwal_hari: i64,
    jadwal_mulai: Option<String>,
    jadwal_selesai: Option<String>,
    /// jadwalnya dari cabang (FR-23)
    ikut_cabang: bool,
    catatan: Option<String>,
    rustdesk_id: Option<String>,
    alamat_ip: Option<String>,
    mac: Option<String>,
    penjaga: bool,
    /// punya alamat IP dan tanpa agent, jadi statusnya dari penjaga cabang (FR-19)
    lewat_penjaga: bool,
    dicek_at: Option<String>,
    cabang_id: i64,
    cabang: String,
    offset: i64,
    klien: String,
    koneksi: Option<String>,
    terakhir: Option<String>,
    perlu_dicek: bool,
}

#[derive(Template)]
#[template(path = "aset-detail.html")]
struct HalamanDetail {
    menu: &'static str,
    sesi: Sesi,
    a: Detail,
    pantau: &'static str,
    agent: Option<agent::Panel>,
    /// penjaga cabang aset ini, jika ada
    penjaga: Option<agent::Penjaga>,
    /// (online?, waktu di zona cabang), 30 terakhir
    riwayat: Vec<(bool, String)>,
    aktivitas: Vec<aktivitas::Baris>,
    /// FR-21: yang terpasang dulu, lalu yang pernah terpasang
    komponen: Vec<komponen::Baris>,
    perubahan: Vec<audit::Perubahan>,
    /// yang belum ditutup; Viewer selalu kosong
    tiket: Vec<tiket::Baris>,
    /// nama hari liburnya, jika cabangnya libur hari ini
    libur: Option<String>,
    pesan: Option<&'static str>,
}

impl HalamanDetail {
    /// Printer dan CCTV tidak punya komponen yang dicatat, kecuali sudah ada isinya.
    fn punya_komponen(&self) -> bool {
        !self.komponen.is_empty() || !self.sesi.viewer() && KOMPUTER.contains(&self.a.jenis.as_str())
    }
    fn jenis(&self) -> &'static str {
        label(&JENIS, &self.a.jenis)
    }
    fn status(&self) -> &'static str {
        label(&STATUS, &self.a.status)
    }
    fn label_pantau(&self) -> &'static str {
        label(&PANTAU, self.pantau)
    }
    fn zona(&self) -> &'static str {
        zona(self.a.offset)
    }
    fn bisa_dicek_penjaga(&self) -> bool {
        DICEK_PENJAGA.contains(&self.a.jenis.as_str())
    }
    fn tanggal(&self, iso: &str) -> String {
        tanggal(iso)
    }
    fn tanggal_jam(&self, iso: &str) -> String {
        tanggal_jam(iso)
    }
    fn rupiah(&self, n: &i64) -> String {
        format!("Rp{}", ribuan(*n))
    }
    fn hari(&self) -> String {
        ringkas_hari(self.a.jadwal_hari)
    }
    fn hari_on(&self) -> Vec<Opsi> {
        opsi_hari(self.a.jadwal_hari)
    }
    /// Jam mulai + 15 menit: sejak itu aset dianggap bermasalah jika tidak melapor.
    fn mulai_efektif(&self) -> String {
        let m = self.a.jadwal_mulai.as_deref().and_then(menit).unwrap_or(0) + 15;
        format!("{:02}:{:02}", m / 60 % 24, m % 60)
    }
}

type IsiDetail = (
    Option<agent::Panel>,
    Option<agent::Penjaga>,
    Vec<(bool, String)>,
    Vec<aktivitas::Baris>,
    Vec<komponen::Baris>,
    Vec<audit::Perubahan>,
    Vec<tiket::Baris>,
);

async fn muat_detail(db: &SqlitePool, sesi: &Sesi, id: i64, a: &Detail) -> sqlx::Result<IsiDetail> {
    let agent = agent::panel(db, id, a.offset, sesi.lihat_jaringan).await?;
    let penjaga = agent::penjaga(db, a.cabang_id).await?;
    let riwayat = sqlx::query_as(
        "SELECT status = 'online', strftime('%Y-%m-%dT%H:%M', waktu, ?2 || ' minutes')
         FROM riwayat_status WHERE aset_id = ?1 ORDER BY waktu DESC, id DESC LIMIT 30",
    )
    .bind(id)
    .bind(a.offset)
    .fetch_all(db)
    .await?;
    let f = aktivitas::Filter { aset: Some(id.to_string()), ..Default::default() };
    let aktivitas = aktivitas::cari(db, sesi, &f, 10, 0).await?;
    let f = tiket::Filter { aset: Some(id.to_string()), ..Default::default() };
    let tiket = if sesi.viewer() { Vec::new() } else { tiket::cari(db, sesi, &f, 10, 0).await? };
    Ok((agent, penjaga, riwayat, aktivitas, komponen::di_aset(db, sesi, id).await?, audit::riwayat_aset(db, id, a.offset).await?, tiket))
}

pub async fn detail(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let hasil: sqlx::Result<Option<Detail>> = sqlx::query_as(
        "SELECT a.id, a.kode_aset, a.nama, a.jenis, a.status, a.merek, a.model, a.nomor_seri, a.pemakai, a.alias,
                a.tgl_beli, a.garansi_sampai, a.harga_beli, a.perlu_dilengkapi = 1 AS perlu_dilengkapi,
                coalesce(j.jadwal_hari, a.jadwal_hari) AS jadwal_hari, coalesce(j.jadwal_mulai, a.jadwal_mulai) AS jadwal_mulai,
                coalesce(j.jadwal_selesai, a.jadwal_selesai) AS jadwal_selesai, j.id IS NOT NULL AS ikut_cabang, a.catatan, a.rustdesk_id,
                a.alamat_ip, a.mac, a.penjaga = 1 AS penjaga, a.alamat_ip IS NOT NULL AND g.id IS NULL AS lewat_penjaga, a.dicek_at,
                c.id AS cabang_id, c.nama AS cabang, c.utc_offset_menit AS offset, k.nama AS klien,
                coalesce(g.status_koneksi, iif(unixepoch(a.dicek_at) >= ?2, a.cek_status, NULL)) AS koneksi,
                coalesce(g.terakhir_melapor, a.menjawab_at) AS terakhir, coalesce(g.perlu_dicek, 0) = 1 AS perlu_dicek
         FROM aset a
         JOIN cabang c ON c.id = a.cabang_id
         JOIN klien k ON k.id = a.klien_id
         LEFT JOIN agent g ON g.aset_id = a.id AND g.aktif = 1
         LEFT JOIN cabang j ON j.id = a.cabang_id AND a.jadwal_hari = 0 AND a.ikut_cabang = 1
         WHERE a.id = ?1",
    )
    .bind(id)
    .bind(sekarang() - agent::batas_lapor())
    .fetch_optional(&db)
    .await;
    let a = match hasil {
        Ok(Some(a)) if sesi.boleh_cabang(a.cabang_id) => Detail {
            harga_beli: a.harga_beli.filter(|_| sesi.lihat_harga),
            catatan: a.catatan.filter(|_| !sesi.viewer()), // teks bebas, bisa berisi password
            rustdesk_id: a.rustdesk_id.filter(|_| !sesi.viewer()),
            alamat_ip: a.alamat_ip.filter(|_| sesi.lihat_jaringan),
            mac: a.mac.filter(|_| sesi.lihat_jaringan),
            ..a
        },
        Ok(_) => return tak_ada(), // EC-13
        Err(e) => return gagal_server(e),
    };
    let libur = match libur::berlaku(&db, sekarang()).await {
        Ok(mut l) => l.remove(&a.cabang_id).unwrap_or_default(),
        Err(e) => return gagal_server(e),
    };
    let lokal = waktu_lokal(sekarang(), a.offset);
    let pantau = status_pantau(a.koneksi.as_deref(), a.jadwal_hari & !libur.dicoret, a.jadwal_mulai.as_deref(), a.jadwal_selesai.as_deref(), lokal);
    let (agent, penjaga, riwayat, aktivitas, komponen, perubahan, tiket) = match muat_detail(&db, &sesi, id, &a).await {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let pesan = q.tersimpan.as_deref().map(|t| match t {
        "aktivitas" => "Aktivitas dicatat",
        "cabut" => "Token agent dicabut",
        t if t.starts_with("komponen") => komponen::pesan(t),
        _ => "Aset disimpan",
    });
    let h = HalamanDetail { menu: "aset", sesi, a, pantau, agent, penjaga, riwayat, aktivitas, komponen, perubahan, tiket, libur: libur.hari_ini, pesan };
    halaman(StatusCode::OK, h)
}

#[cfg(test)]
pub mod tes {
    use super::*;
    use crate::klien::{DataCabang, DataKlien, simpan_cabang, simpan_klien};

    pub struct Uji {
        pub db: SqlitePool,
        pub admin: Sesi,
        pub medan: i64,
        pub binjai: i64,
        pub denpasar: i64,
    }

    /// Klien A (id 1): Medan, Binjai. Klien B (id 2): Denpasar.
    pub async fn siapkan() -> Uji {
        isi(crate::buka_db("sqlite::memory:").await.unwrap()).await
    }

    pub async fn isi(db: SqlitePool) -> Uji {
        sqlx::query("INSERT INTO pengguna (id, username, nama, password_hash, peran) VALUES (1, 'admin', 'Admin', 'x', 'superadmin')")
            .execute(&db)
            .await
            .unwrap();
        let admin = Sesi {
            id_hash: String::new(),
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
        let klien = |nama: &str| DataKlien { nama: nama.into(), catatan: String::new(), aktif: true };
        let cabang = |nama: &str| DataCabang { nama: nama.into(), offset: 420, aktif: true, ..Default::default() };
        let a = simpan_klien(&db, &admin, None, &klien("Klien A")).await.unwrap();
        let b = simpan_klien(&db, &admin, None, &klien("Klien B")).await.unwrap();
        let medan = simpan_cabang(&db, &admin, a, None, &cabang("Medan")).await.unwrap();
        let binjai = simpan_cabang(&db, &admin, a, None, &cabang("Binjai")).await.unwrap();
        let denpasar = simpan_cabang(&db, &admin, b, None, &cabang("Denpasar")).await.unwrap();
        Uji { db, admin, medan, binjai, denpasar }
    }

    pub async fn pengguna_it(u: &Uji, id: i64, username: &str, klien: Option<i64>) -> Sesi {
        sqlx::query("INSERT INTO pengguna (id, username, nama, password_hash, peran) VALUES (?1, ?2, ?2, 'x', 'it')")
            .bind(id)
            .bind(username)
            .execute(&u.db)
            .await
            .unwrap();
        let cabang_boleh = match klien {
            Some(k) => Some(sqlx::query_scalar("SELECT id FROM cabang WHERE klien_id = ?").bind(k).fetch_all(&u.db).await.unwrap()),
            None => None,
        };
        Sesi { peran: "it".into(), pengguna_id: id, username: username.into(), cabang_boleh, ..u.admin.clone() }
    }

    pub fn data(nama: &str, cabang_id: i64) -> Data {
        Data { nama: nama.into(), jenis: "laptop".into(), status: "aktif".into(), cabang_id, ..Default::default() }
    }

    fn isian_gagal(r: Result<i64, Gagal>) -> (&'static str, &'static str) {
        match r {
            Err(Gagal::Isian(k, p)) => (k, p),
            Err(e) => panic!("{e:?}"),
            Ok(_) => panic!("harusnya ditolak"),
        }
    }

    #[test]
    fn harga_beli() {
        // AC-04.8, BR-18
        assert_eq!(baca_rupiah("12.500.000"), Ok(Some(12_500_000)));
        assert_eq!(baca_rupiah("Rp 7.250.000,00"), Ok(Some(7_250_000)));
        assert_eq!(baca_rupiah("rp7250000,0"), Ok(Some(7_250_000)));
        assert_eq!(baca_rupiah(" "), Ok(None));
        assert_eq!(baca_rupiah("0"), Ok(Some(0)));
        assert_eq!(baca_rupiah("-5000"), Err("Harga beli tidak boleh negatif"));
        assert_eq!(baca_rupiah("1.250,50"), Err("Harga beli harus bilangan bulat Rupiah"));
        assert_eq!(baca_rupiah("1.5"), Err("Harga beli harus bilangan bulat Rupiah"));
        assert_eq!(baca_rupiah("1250.000"), Err("Harga beli harus bilangan bulat Rupiah"));
        assert_eq!(baca_rupiah("12,5"), Err("Harga beli harus bilangan bulat Rupiah"));
        assert_eq!(baca_rupiah("10.000.000.000"), Ok(Some(10_000_000_000)));
        assert_eq!(baca_rupiah("10.000.000.001"), Err("Harga beli maksimal Rp10.000.000.000"));
        assert_eq!(ribuan(12_500_000), "12.500.000");
        assert_eq!(ribuan(500), "500");
        assert_eq!(tanggal("2024-03-12"), "12 Mar 2024");
    }

    #[test]
    fn jadwal_pantau() {
        const SEN_SAB: i64 = 63;
        let jam = |h: i32, m: i32| h * 60 + m;
        let st = |hari: i64, mulai: &str, selesai: &str, lokal: (u32, i32)| status_pantau(Some("offline"), hari, Some(mulai), Some(selesai), lokal);
        // AC-07.1, 07.2: Senin 09:30 merah, 17:00 abu-abu
        assert_eq!(st(SEN_SAB, "08:00", "16:00", (0, jam(9, 30))), "bermasalah");
        assert_eq!(st(SEN_SAB, "08:00", "16:00", (0, jam(17, 0))), "tidak-melapor");
        // AC-07.3: 08:10 belum, 08:16 sudah
        assert_eq!(st(SEN_SAB, "08:00", "16:00", (0, jam(8, 10))), "tidak-melapor");
        assert_eq!(st(SEN_SAB, "08:00", "16:00", (0, jam(8, 16))), "bermasalah");
        // AC-07.4: Senin 06:00–02:00 → Selasa 01:30 merah, 02:30 abu-abu
        assert_eq!(st(1, "06:00", "02:00", (1, jam(1, 30))), "bermasalah");
        assert_eq!(st(1, "06:00", "02:00", (1, jam(2, 30))), "tidak-melapor");
        // Minggu tidak dicentang
        assert_eq!(st(SEN_SAB, "08:00", "16:00", (6, jam(9, 0))), "tidak-melapor");
        // mulai 23:50 → efektif 00:05 hari berikutnya
        assert_eq!(st(1, "23:50", "02:00", (0, jam(23, 55))), "tidak-melapor");
        assert_eq!(st(1, "23:50", "02:00", (1, jam(0, 10))), "bermasalah");
        assert_eq!(status_pantau(None, SEN_SAB, Some("08:00"), Some("16:00"), (0, jam(9, 0))), "tidak-dipantau");
        assert_eq!(status_pantau(Some("online"), 0, None, None, (0, 0)), "online");
        assert_eq!(status_pantau(Some("offline"), 0, None, None, (0, 0)), "tidak-melapor");
        // AC-07.5: Senin 07:30 WIB = 08:30 WITA. 5 Jan 1970 hari Senin.
        let senin_0030_utc = 4 * 86_400 + 30 * 60;
        assert_eq!(waktu_lokal(senin_0030_utc, 480), (0, jam(8, 30)));
        assert_eq!(waktu_lokal(senin_0030_utc, 420), (0, jam(7, 30)));
        assert_eq!(st(1, "08:00", "16:00", waktu_lokal(senin_0030_utc, 480)), "bermasalah");
        assert_eq!(st(1, "08:00", "16:00", waktu_lokal(senin_0030_utc, 420)), "tidak-melapor");
        assert_eq!(ringkas_hari(SEN_SAB), "Sen–Sab");
        assert_eq!(ringkas_hari(1 | 4 | 16), "Sen, Rab, Jum");
        assert_eq!(ringkas_hari(1 | 2 | 64), "Sen, Sel, Min");
        assert_eq!(ringkas_hari(127), "Setiap hari");
    }

    /// FR-19: isian alamat IP dan penjaga di form
    #[tokio::test]
    async fn alamat_ip_dan_penjaga() {
        let u = siapkan().await;
        let alat = |ip: &str| Data { jenis: "printer".into(), alamat_ip: ip.into(), ..data("PRN-01", u.medan) };
        // AC-19.3
        for salah in ["192.168.1", "192.168.1.256", "printer.local", "8.8.8.8", "127.0.0.1", "172.32.0.1"] {
            assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &alat(salah)).await).0, "alamat_ip", "{salah}");
        }
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &Data { jumlah: 2, ..alat("10.0.0.5") }).await).0, "alamat_ip");
        // komputer dipantau lewat agent: alamat IP-nya dibuang; printer tidak bisa jadi penjaga
        assert_eq!(periksa(&Data { jenis: "pc".into(), ..alat("10.0.0.5") }).unwrap().alamat_ip, None);
        assert!(!periksa(&Data { penjaga: true, ..alat("10.0.0.5") }).unwrap().penjaga);

        // AC-19.5: penjaga baru menggantikan yang lama, dan keduanya tercatat di audit
        let id = simpan(&u.db, &u.admin, None, &alat("192.168.1.50")).await.unwrap();
        let pc1 = simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        let pc2 = simpan(&u.db, &u.admin, None, &data("PC-02", u.medan)).await.unwrap();
        let jaga = |nama: &str| Data { penjaga: true, versi: 1, ..data(nama, u.medan) };
        simpan(&u.db, &u.admin, Some(pc1), &jaga("PC-01")).await.unwrap();
        assert_eq!(simpan(&u.db, &u.admin, Some(pc2), &jaga("PC-02")).await.unwrap(), pc2);
        let p = agent::penjaga(&u.db, u.medan).await.unwrap().unwrap();
        assert_eq!((p.id, p.online, p.jumlah), (pc2, false, 1));
        assert!(agent::penjaga(&u.db, u.binjai).await.unwrap().is_none());
        let audit: Vec<(i64, String)> =
            sqlx::query_as("SELECT objek_id, detail FROM audit_log WHERE aksi = 'aset.ubah' ORDER BY id").fetch_all(&u.db).await.unwrap();
        let (nyala, mati) = (r#"{"penjaga":[false,true]}"#.to_owned(), r#"{"penjaga":[true,false]}"#.to_owned());
        assert_eq!(audit, [(pc1, nyala.clone()), (pc2, nyala), (pc1, mati)]);

        // AC-19.4: hasil cek hanya berlaku selama masih baru
        let lihat = async || {
            let b = cari(&u.db, &u.admin, &Filter { q: Some("PRN-01".into()), ..Default::default() }).await.unwrap().remove(0);
            (b.pantau, b.terakhir.is_some())
        };
        let catat = async |status: &str, detik_lalu: i64| {
            sqlx::query("UPDATE aset SET cek_status = ?, menjawab_at = '2026-12-01T00:00:00Z', dicek_at = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch') WHERE id = ?")
                .bind(status)
                .bind(sekarang() - detik_lalu)
                .bind(id)
                .execute(&u.db)
                .await
                .unwrap();
        };
        assert_eq!(lihat().await, ("tidak-dipantau", false));
        catat("online", 60).await;
        assert_eq!(lihat().await, ("online", true));
        catat("offline", 60).await;
        assert_eq!(lihat().await, ("tidak-melapor", true)); // tanpa jadwal; merahnya dari jadwal, sama dengan agent (BR-02)
        catat("offline", 400).await;
        assert_eq!(lihat().await, ("tidak-dipantau", true));

        // AC-19.7: IT yang tidak boleh melihat IP menyimpan form tanpa isian itu → alamatnya tidak terhapus
        let tertutup = Sesi { lihat_jaringan: false, ..pengguna_it(&u, 2, "doni", None).await };
        simpan(&u.db, &tertutup, Some(id), &Data { versi: 1, ..alat("") }).await.unwrap();
        assert_eq!(nilai(&u.db, id).await.unwrap().alamat_ip.as_deref(), Some("192.168.1.50"));
        assert!(lihat().await.1);
        // alamat diganti → hasil cek alamat lama dibuang
        simpan(&u.db, &u.admin, Some(id), &Data { versi: 2, ..alat("192.168.1.60") }).await.unwrap();
        assert_eq!(lihat().await, ("tidak-dipantau", false));

        // satu penjaga hanya sanggup 100 alamat
        sqlx::query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 99)
                     INSERT INTO aset (klien_id, cabang_id, nama, jenis, alamat_ip) SELECT 1, ?, 'CCTV-' || i, 'cctv', '10.0.0.' || i FROM n")
            .bind(u.medan)
            .execute(&u.db)
            .await
            .unwrap();
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &alat("10.0.1.1")).await).1, "Satu cabang maksimal 100 alamat IP");
        simpan(&u.db, &u.admin, Some(id), &Data { versi: 3, ..alat("192.168.1.61") }).await.unwrap();
    }

    #[tokio::test]
    async fn nomor_seri_unik_per_klien() {
        let u = siapkan().await;
        let fin = Data { nomor_seri: "5CG1234XYZ".into(), ..data("LAPTOP-FIN-03", u.medan) };
        let fin = simpan(&u.db, &u.admin, None, &fin).await.unwrap();
        // AC-04.1: "5cg1234xyz " di klien yang sama (cabang lain) ditolak
        let f = Data::dari_isian(&vec![
            ("nama".into(), "LAPTOP-LAIN".into()),
            ("jenis".into(), "laptop".into()),
            ("status".into(), "aktif".into()),
            ("cabang_id".into(), u.binjai.to_string()),
            ("nomor_seri".into(), "5cg1234xyz ".into()),
        ]);
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &f).await), ("nomor_seri", SERI_KEMBAR));
        assert_eq!(seri_kembar(&u.db, u.binjai, &f.nomor_seri, None).await.unwrap(), Some((fin, "LAPTOP-FIN-03".into())));
        // di klien B boleh
        simpan(&u.db, &u.admin, None, &Data { cabang_id: u.denpasar, ..f }).await.unwrap();
    }

    #[tokio::test]
    async fn isian_aset() {
        let u = siapkan().await;
        let dengan = |f: fn(&mut Data)| {
            let mut d = data("PC-01", u.medan);
            f(&mut d);
            d
        };
        // AC-04.2
        let d = dengan(|d| (d.hari, d.mulai, d.selesai) = (63, "08:00".into(), "16:00".into()));
        simpan(&u.db, &u.admin, None, &d).await.unwrap();
        let d = dengan(|d| (d.hari, d.mulai, d.selesai) = (63, "08:00".into(), "08:00".into()));
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &d).await).1, "Jam mulai dan jam selesai tidak boleh sama");
        let d = dengan(|d| d.hari = 1);
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &d).await).1, "Isi jam mulai dan jam selesai");
        // tanpa hari → jam diabaikan
        let id = simpan(&u.db, &u.admin, None, &dengan(|d| d.mulai = "08:00".into())).await.unwrap();
        let jam: Option<String> = sqlx::query_scalar("SELECT jadwal_mulai FROM aset WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap();
        assert_eq!(jam, None);
        // tanggal
        let d = dengan(|d| d.tgl_beli = "2024-02-30".into());
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &d).await).0, "tgl_beli");
        let d = dengan(|d| d.tgl_beli = "2999-01-01".into());
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &d).await).1, "Tanggal beli tidak boleh lewat dari hari ini");
        let d = dengan(|d| (d.tgl_beli, d.garansi_sampai) = ("2024-03-12".into(), "2024-03-11".into()));
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &d).await).0, "garansi_sampai");
        // harga tersimpan sebagai INTEGER
        let id = simpan(&u.db, &u.admin, None, &dengan(|d| d.harga = "12.500.000".into())).await.unwrap();
        let harga: i64 = sqlx::query_scalar("SELECT harga_beli FROM aset WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap();
        assert_eq!(harga, 12_500_000);
        let d = dengan(|d| d.jenis = "kulkas".into());
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &d).await).0, "jenis");
    }

    #[tokio::test]
    async fn ubah_bersamaan_dan_pindah_cabang() {
        let u = siapkan().await;
        let id = simpan(&u.db, &u.admin, None, &data("LAPTOP-FIN-03", u.medan)).await.unwrap();
        // AC-04.6: IT1 dan IT2 membuka versi 1, IT1 menyimpan duluan
        let it1 = Data { pemakai: "Rina".into(), versi: 1, ..data("LAPTOP-FIN-03", u.medan) };
        let it2 = Data { pemakai: "Dewi".into(), versi: 1, ..data("LAPTOP-FIN-03", u.medan) };
        simpan(&u.db, &u.admin, Some(id), &it1).await.unwrap();
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, Some(id), &it2).await), ("umum", DIUBAH_ORANG_LAIN));
        let pemakai: String = sqlx::query_scalar("SELECT pemakai FROM aset WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap();
        assert_eq!(pemakai, "Rina");
        // BR-16 / EC-15: pindah ke cabang klien yang sama boleh, ke klien lain ditolak
        let pindah = Data { cabang_id: u.binjai, pemakai: "Rina".into(), versi: 2, ..data("LAPTOP-FIN-03", u.medan) };
        simpan(&u.db, &u.admin, Some(id), &pindah).await.unwrap();
        let ke_b = Data { cabang_id: u.denpasar, versi: 3, ..pindah };
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, Some(id), &ke_b).await).0, "cabang_id");
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'aset.ubah' ORDER BY id DESC LIMIT 1")
            .fetch_one(&u.db)
            .await
            .unwrap();
        assert_eq!(detail, format!(r#"{{"cabang_id":[{},{}]}}"#, u.medan, u.binjai));
    }

    #[tokio::test]
    async fn pensiun_mencabut_token() {
        let u = siapkan().await;
        let id = simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent) VALUES (?, 'x', 1, 'PC-01', 'Windows 11', '1.0.0')")
            .bind(id)
            .execute(&u.db)
            .await
            .unwrap();
        // AC-04.7
        simpan(&u.db, &u.admin, Some(id), &Data { status: "dipensiunkan".into(), versi: 1, ..data("PC-01", u.medan) }).await.unwrap();
        let aktif: i64 = sqlx::query_scalar("SELECT count(*) FROM agent WHERE aktif = 1").fetch_one(&u.db).await.unwrap();
        assert_eq!(aktif, 0);
        let detail: String =
            sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'aset.ubah'").fetch_one(&u.db).await.unwrap();
        assert!(detail.contains(r#""token_agent":"dicabut""#), "{detail}");
    }

    #[tokio::test]
    async fn tambah_banyak_unit() {
        let u = siapkan().await;
        let nama = |pola: &str| {
            let db = u.db.clone();
            let pola = pola.to_owned();
            async move {
                sqlx::query_scalar::<_, String>("SELECT nama FROM aset WHERE nama LIKE ? ORDER BY id").bind(pola).fetch_all(&db).await.unwrap()
            }
        };
        let ups = |n: &str, jumlah| Data { jumlah, merek: "APC".into(), ..data(n, u.medan) };
        // AC-04.12: UPS-08 qty 3 → lanjut dari nomornya, lebar angka tetap; tiap aset punya audit sendiri
        let pertama = simpan(&u.db, &u.admin, None, &ups("UPS-08", 3)).await.unwrap();
        assert_eq!(nama("UPS-%").await, ["UPS-08", "UPS-09", "UPS-10"]);
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE aksi = 'aset.buat'").fetch_one(&u.db).await.unwrap();
        assert_eq!(n, 3);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT nama FROM aset WHERE id = ?").bind(pertama).fetch_one(&u.db).await.unwrap(), "UPS-08");
        // nama tanpa angka di akhir → diberi -01, -02, ...
        simpan(&u.db, &u.admin, None, &ups("UPS APC", 2)).await.unwrap();
        assert_eq!(nama("UPS APC%").await, ["UPS APC-01", "UPS APC-02"]);
        // 1 unit (atau 0 dari isian lama) tidak mengubah nama
        simpan(&u.db, &u.admin, None, &ups("Printer", 0)).await.unwrap();
        assert_eq!(nama("Printer%").await, ["Printer"]);
        // ditolak, tidak ada yang tersimpan
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &ups("UPS-X", 101)).await), ("jumlah", "Jumlah unit maksimal 100"));
        let berseri = Data { nomor_seri: "AB123".into(), ..ups("UPS-Y", 2) };
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &berseri).await).0, "nomor_seri");
        let panjang = ups(&format!("{}98", "A".repeat(98)), 3);
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &panjang).await).0, "nama");
        assert!(nama("UPS-X%").await.is_empty() && nama("UPS-Y%").await.is_empty() && nama("AAA%").await.is_empty());
    }

    #[tokio::test]
    async fn kelompok_sejenis() {
        // AC-04.14
        assert_eq!(
            ["UPS APC-01", "PC-FIN-003", "Lantai 2", "imperator", "123", "UPS-"].map(nama_dasar),
            ["UPS APC", "PC-FIN", "Lantai", "imperator", "123", "UPS-"]
        );
        let u = siapkan().await;
        let ups = |n: &str, jumlah, cabang| Data { jumlah, jenis: "lainnya".into(), ..data(n, cabang) };
        let a = simpan(&u.db, &u.admin, None, &ups("UPS-01", 4, u.medan)).await.unwrap();
        simpan(&u.db, &u.admin, None, &ups("UPS-05", 1, u.binjai)).await.unwrap(); // cabang lain → kelompok lain
        simpan(&u.db, &u.admin, None, &data("ups-06", u.medan)).await.unwrap(); // jenis lain → kelompok lain
        simpan(&u.db, &u.admin, None, &data("Printer", u.medan)).await.unwrap();
        ubah_status_banyak(&u.db, &u.admin, &[a + 1], "rusak").await.unwrap();
        let k = kelompokkan(cari(&u.db, &u.admin, &Filter::default()).await.unwrap());
        let ringkas: Vec<_> = k.iter().map(|k| (k.nama.as_str(), k.unit.len(), k.rusak, k.unit[0].cabang.as_str())).collect();
        assert_eq!(ringkas, [("Printer", 1, 0, "Medan"), ("UPS", 4, 1, "Medan"), ("UPS", 1, 0, "Binjai"), ("ups", 1, 0, "Medan")]);
        assert_eq!(k[1].pantau, "tidak-dipantau");
    }

    #[tokio::test]
    async fn ubah_status_sekaligus() {
        let u = siapkan().await;
        let sari = pengguna_it(&u, 2, "sari", Some(1)).await;
        let a = simpan(&u.db, &u.admin, None, &Data { jumlah: 4, ..data("UPS-01", u.medan) }).await.unwrap();
        let ids: Vec<i64> = (a..a + 4).collect();
        let lain = simpan(&u.db, &u.admin, None, &data("UPS-DPS", u.denpasar)).await.unwrap();
        let status = |id: i64| {
            let db = u.db.clone();
            async move { sqlx::query_scalar::<_, String>("SELECT status FROM aset WHERE id = ?").bind(id).fetch_one(&db).await.unwrap() }
        };
        // AC-04.13: 2 dari 4 rusak; versi naik dan audit per aset
        assert_eq!(ubah_status_banyak(&u.db, &sari, &ids[1..3], "rusak").await.unwrap(), 2);
        assert_eq!([status(ids[0]).await, status(ids[1]).await, status(ids[2]).await, status(ids[3]).await], ["aktif", "rusak", "rusak", "aktif"]);
        let detail: Vec<String> = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'aset.ubah' ORDER BY id").fetch_all(&u.db).await.unwrap();
        assert_eq!(detail, [r#"{"status":["aktif","rusak"]}"#; 2]);
        let versi: i64 = sqlx::query_scalar("SELECT versi FROM aset WHERE id = ?").bind(ids[1]).fetch_one(&u.db).await.unwrap();
        assert_eq!(versi, 2);
        // yang statusnya sudah sama dilewati
        assert_eq!(ubah_status_banyak(&u.db, &sari, &ids[..2], "rusak").await.unwrap(), 1);
        // aset klien lain ikut tercentang → semua batal (404)
        assert!(matches!(ubah_status_banyak(&u.db, &sari, &[ids[3], lain], "rusak").await, Err(Gagal::TidakAda)));
        assert_eq!(status(ids[3]).await, "aktif");
        assert!(matches!(ubah_status_banyak(&u.db, &sari, &[ids[3]], "hilang").await, Err(Gagal::Isian("status", _))));
        assert!(matches!(ubah_status_banyak(&u.db, &sari, &[], "rusak").await, Err(Gagal::Isian("id", _))));
        // BR-15: dipensiunkan sekaligus juga mencabut token agent
        sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent) VALUES (?, 'x', 1, 'PC-01', 'Windows 11', '1.1.0')")
            .bind(ids[3])
            .execute(&u.db)
            .await
            .unwrap();
        ubah_status_banyak(&u.db, &u.admin, &[ids[3]], "dipensiunkan").await.unwrap();
        let aktif: i64 = sqlx::query_scalar("SELECT aktif FROM agent WHERE aset_id = ?").bind(ids[3]).fetch_one(&u.db).await.unwrap();
        assert_eq!(aktif, 0);
    }

    #[tokio::test]
    async fn hapus_hanya_tanpa_aktivitas() {
        let u = siapkan().await;
        let kosong = simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        let sibuk = simpan(&u.db, &u.admin, None, &data("PC-02", u.medan)).await.unwrap();
        for _ in 0..2 {
            sqlx::query(
                "INSERT INTO aktivitas (cabang_id, aset_id, jenis, tgl_kerja, keterangan, dibuat_oleh)
                 VALUES (?, ?, 'perbaikan', '2026-12-01', 'Ganti keyboard', 1)",
            )
            .bind(u.medan)
            .bind(sibuk)
            .execute(&u.db)
            .await
            .unwrap();
        }
        // AC-04.3
        hapus_aset(&u.db, &u.admin, kosong).await.unwrap();
        assert!(matches!(
            hapus_aset(&u.db, &u.admin, sibuk).await,
            Err(Gagal::Isian("umum", "Aset punya riwayat aktivitas. Pensiunkan saja."))
        ));
        let sisa: Vec<i64> = sqlx::query_scalar("SELECT id FROM aset").fetch_all(&u.db).await.unwrap();
        assert_eq!(sisa, vec![sibuk]);
        assert!(matches!(hapus_aset(&u.db, &u.admin, kosong).await, Err(Gagal::TidakAda)));
    }

    #[tokio::test]
    async fn jadwal_dari_cabang() {
        let u = siapkan().await;
        // jadwal setiap hari dari sejam lalu sampai sejam lagi, supaya tesnya lolos jam berapa pun
        let (_, kini) = waktu_lokal(sekarang(), 420);
        let jam = |m: i32| format!("{:02}:{:02}", m.rem_euclid(1440) / 60, m.rem_euclid(1440) % 60);
        let cabang = DataCabang { nama: "Medan".into(), offset: 420, aktif: true, hari: 127, mulai: jam(kini - 60), selesai: jam(kini + 60), ..Default::default() };
        simpan_cabang(&u.db, &u.admin, 1, Some(u.medan), &cabang).await.unwrap();
        let sendiri = Data { jadwal: "sendiri".into(), hari: 127, mulai: jam(kini + 120), selesai: jam(kini + 180), ..data("PC-MALAM", u.medan) };
        for d in [data("PC-IKUT", u.medan), Data { jadwal: "tanpa".into(), hari: 127, ..data("PC-TANPA", u.medan) }, sendiri, data("PC-BINJAI", u.binjai)] {
            let id = simpan(&u.db, &u.admin, None, &d).await.unwrap();
            sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, status_koneksi) VALUES (?1, ?1, 1, 'x', 'x', '1', 'offline')")
                .bind(id)
                .execute(&u.db)
                .await
                .unwrap();
        }
        let merah = async || {
            let b = cari(&u.db, &u.admin, &Filter { pantau: Some("bermasalah".into()), ..Default::default() }).await.unwrap();
            b.into_iter().map(|b| b.nama).collect::<Vec<_>>()
        };
        // AC-23.1: hanya yang ikut jadwal cabangnya
        assert_eq!(merah().await, ["PC-IKUT"]);
        // AC-23.3: cabang libur
        sqlx::query("INSERT INTO libur (nama, mulai, selesai, klien_id) VALUES ('Tutup', date('now', '-2 days'), date('now', '+2 days'), 1)").execute(&u.db).await.unwrap();
        assert!(merah().await.is_empty());
        // form dibuka lagi: pilihannya sama dengan yang disimpan
        let isi = async |id: i64| Data::dari_nilai(nilai(&u.db, id).await.unwrap(), 1).jadwal;
        assert_eq!([isi(1).await, isi(2).await, isi(3).await], ["cabang", "tanpa", "sendiri"]);
        let kosong = Data { jadwal: "sendiri".into(), ..data("X", u.medan) };
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &kosong).await), ("jadwal", "Pilih minimal satu hari"));
        // jenis HP dari impor (tanpa isian jadwal) tidak ikut jadwal cabang
        assert!(!periksa(&Data { jenis: "hp".into(), ..data("HP", u.medan) }).unwrap().ikut_cabang);
    }

    #[tokio::test]
    async fn kode_aset_tidak_dipakai_ulang() {
        let u = siapkan().await;
        let lama = simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        hapus_aset(&u.db, &u.admin, lama).await.unwrap();
        // label AST-000001 bisa sudah tertempel di perangkat, dan log audit masih menyebutnya
        let baru = simpan(&u.db, &u.admin, None, &data("PC-02", u.medan)).await.unwrap();
        let kode: String = sqlx::query_scalar("SELECT kode_aset FROM aset WHERE id = ?").bind(baru).fetch_one(&u.db).await.unwrap();
        assert_eq!(kode, "AST-000002");
    }

    #[tokio::test]
    async fn it_dibatasi_klien() {
        let u = siapkan().await;
        let sari = Sesi { peran: "it".into(), pengguna_id: 1, cabang_boleh: Some(vec![u.medan, u.binjai]), ..u.admin.clone() };
        let di_b = simpan(&u.db, &u.admin, None, &data("SRV-DPS-01", u.denpasar)).await.unwrap();
        simpan(&u.db, &sari, None, &data("PC-MDN-01", u.medan)).await.unwrap();
        // tambah di cabang klien lain → seperti cabang tidak ada; ubah aset klien lain → 404
        assert_eq!(isian_gagal(simpan(&u.db, &sari, None, &data("X", u.denpasar)).await), ("cabang_id", "Pilih cabang"));
        let ubah = Data { versi: 1, ..data("X", u.denpasar) };
        assert!(matches!(simpan(&u.db, &sari, Some(di_b), &ubah).await, Err(Gagal::TidakAda)));
        // daftar hanya aset klien A
        let semua = cari(&u.db, &sari, &Filter::default()).await.unwrap();
        assert_eq!(semua.iter().map(|b| b.nama.as_str()).collect::<Vec<_>>(), ["PC-MDN-01"]);
        let fin = cari(&u.db, &u.admin, &Filter { q: Some("dps".into()), ..Default::default() }).await.unwrap();
        assert_eq!(fin.len(), 1);
        let pantau = cari(&u.db, &u.admin, &Filter { pantau: Some("online".into()), ..Default::default() }).await.unwrap();
        assert!(pantau.is_empty());
    }

    #[tokio::test]
    async fn alias_dan_duplikat() {
        let u = siapkan().await;
        let sari = Sesi { peran: "it".into(), pengguna_id: 1, cabang_boleh: Some(vec![u.medan, u.binjai]), ..u.admin.clone() };
        let d = Data { alias: "UPS kasir depan".into(), merek: "APC".into(), nomor_seri: "AS1".into(), pemakai: "Kasir".into(), ..data("UPS-09", u.medan) };
        let id = simpan(&u.db, &u.admin, None, &d).await.unwrap();
        let b = cari(&u.db, &sari, &Filter { q: Some("kasir dep".into()), ..Default::default() }).await.unwrap();
        assert_eq!((b.len(), b[0].alias.as_deref()), (1, Some("UPS kasir depan")));
        let panjang = Data { alias: "x".repeat(101), ..data("UPS-10", u.medan) };
        assert_eq!(isian_gagal(simpan(&u.db, &u.admin, None, &panjang).await).0, "alias");
        // duplikat: data sama, nomor seri/pemakai/alias kosong, angka nama naik → bisa langsung disimpan
        let (n, _) = muat_aset(&u.db, &sari, id).await.unwrap().unwrap();
        let s = salin(Data::dari_nilai(n, 0));
        assert_eq!((s.nama.as_str(), s.merek.as_str(), s.nomor_seri.as_str(), s.pemakai.as_str(), s.alias.as_str()), ("UPS-10", "APC", "", "", ""));
        simpan(&u.db, &sari, None, &s).await.unwrap();
        // aset klien lain tidak bisa diduplikat (404)
        let di_b = simpan(&u.db, &u.admin, None, &data("UPS-DPS", u.denpasar)).await.unwrap();
        assert!(muat_aset(&u.db, &sari, di_b).await.unwrap().is_none());
        assert_eq!(nama_berikutnya("PC-FIN-009"), "PC-FIN-010");
        assert_eq!(nama_berikutnya("UPS-99"), "UPS-100");
        assert_eq!(nama_berikutnya("UPS Gudang"), "UPS Gudang");
        assert_eq!(nama_berikutnya("CCTV 1"), "CCTV 2");
    }
}
