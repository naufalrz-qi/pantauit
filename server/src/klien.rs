//! FR-03: klien dan cabang. Superadmin mengubah; IT hanya melihat klien sendiri (BR-04).

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::SqlitePool;

use crate::aset::{self, Hitung, Opsi, opsi_hari};
use crate::audit::{self, Audit, beda};
use crate::{agent, aktivitas, jaringan, tiket};
use crate::auth::{FormCsrf, Sesi};
use crate::web::{Gagal, Isian, QueryTersimpan, gagal_server, halaman, id_url, isian, tak_ada};

/// 12 karakter A–Z dan 2–9 tanpa O, I, 0, 1. 32 huruf → 256 % 32 = 0, jadi tiap huruf sama peluangnya.
const HURUF_KODE: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub fn kode_baru() -> String {
    rand::random::<[u8; 12]>().iter().map(|b| HURUF_KODE[(*b % 32) as usize] as char).collect()
}

pub fn zona(offset_menit: i64) -> &'static str {
    match offset_menit {
        480 => "WITA",
        540 => "WIT",
        _ => "WIB",
    }
}

/// Alamat server untuk perintah pemasang agent dan link tiket, dari `.env`.
pub fn url_publik() -> String {
    std::env::var("URL_PUBLIK").unwrap_or_else(|_| "http://localhost:8080".into())
}

/// Satu baris PowerShell (Administrator) yang mengunduh agent dari server ini lalu memasangnya.
/// TLS 1.2 dipaksa karena PowerShell 5.1 di Windows lama memakai TLS 1.0; progress bar dimatikan karena membuat unduhan lambat.
fn perintah_pasang(url: &str, kode: &str) -> String {
    format!(
        "[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; $ProgressPreference = 'SilentlyContinue'; \
         Invoke-WebRequest {url}{AGENT_URL} -UseBasicParsing -OutFile $env:TEMP\\pantauit-agent.exe; \
         & $env:TEMP\\pantauit-agent.exe install --server {url} --kode {kode}"
    )
}

/// Satu baris untuk cmd di Windows lama: PowerShell bawaan Windows 7 belum punya Invoke-WebRequest, dan bitsadmin di sana
/// gagal mengunduh. Pengunduhnya JScript yang membuka koneksi persis seperti `post` di agent-win7/pantauit-agent.cmd, jadi
/// PC yang bisa melapor pasti bisa mengunduh. Gagal ditangani sendiri: cscript tetap exit 0 walau skripnya error.
fn perintah_cmd(url: &str, kode: &str) -> String {
    format!(
        "cd /d \"%TEMP%\" && >pantauit-unduh.js echo \
         try{{h=new ActiveXObject(\"WinHttp.WinHttpRequest.5.1\");h.Open(\"GET\",\"{url}/static/pantauit-agent.cmd\",false);\
         try{{h.Option(9)=2048}}catch(e){{}}h.Send();if(h.Status!=200)throw new Error(\"HTTP \"+h.Status);\
         f=new ActiveXObject(\"Scripting.FileSystemObject\").CreateTextFile(\"pantauit-agent.cmd\",true);f.Write(h.ResponseText);f.Close()}}\
         catch(e){{WScript.Echo(\"Unduhan gagal: \"+e.message);WScript.Quit(1)}} \
         && cscript //Nologo pantauit-unduh.js && .\\pantauit-agent.cmd install --server {url} --kode {kode}"
    )
}

/// Satu baris untuk terminal Linux, macOS, dan BSD. Skripnya sendiri yang memanggil sudo jika perlu. Folder sementara
/// baru dari mktemp, supaya skripnya tidak bisa ditukar pengguna lain sebelum dijalankan sebagai root.
fn perintah_unix(url: &str, kode: &str) -> String {
    format!("(cd \"$(mktemp -d)\" && curl -fsSLO {url}/static/pantauit-agent.sh && sh pantauit-agent.sh install --server {url} --kode {kode})")
}

/// Bagian "Pasang agent" yang cocok untuk perangkat pembuka halaman; "" = tidak dikenali atau tidak bisa dipantau.
/// Chrome dan Edge selalu mengaku "Windows NT 10.0; Win64" di User-Agent, juga di Windows 7 dan 32-bit. Aslinya ada di
/// client hints yang diminta lewat Accept-CH di web.rs: versi 0.x = Windows 7 sampai 8.1.
// ponytail: iPad mengaku Mac, hanya JS (maxTouchPoints) yang bisa membedakan
fn agent_cocok(h: &HeaderMap) -> &'static str {
    let isi = |nama: &str| h.get(nama).and_then(|v| v.to_str().ok()).unwrap_or("").trim_matches('"');
    let ua = isi("user-agent");
    let ada = |kata: &[&str]| kata.iter().any(|k| ua.contains(k));
    if ada(&["Android"]) {
        "android"
    } else if ada(&["iPhone", "iPad", "iPod", "CrOS", "Tizen", "Web0S"]) {
        ""
    } else if ada(&["Windows"]) {
        let baru_64 = ada(&["Windows NT 10"]) && ada(&["Win64", "WOW64"]);
        let lama = !baru_64 || isi("sec-ch-ua-platform-version").starts_with("0.") || isi("sec-ch-ua-bitness") == "32";
        if lama { "windows-lama" } else { "windows" }
    } else if ada(&["Macintosh", "Linux", "BSD"]) {
        "unix"
    } else {
        ""
    }
}

/// Exe agent ikut di folder static paket (paket.ps1), jadi bisa diunduh tanpa login.
const AGENT_URL: &str = "/static/pantauit-agent.exe";

fn panjang(s: &str) -> usize {
    s.chars().count()
}

fn kosong_jadi_null(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

// ---------- Daftar klien dan cabang ----------

struct BarisCabang {
    id: i64,
    nama: String,
    zona: &'static str,
    aktif: bool,
    h: Hitung,
}

struct BarisKlien {
    id: i64,
    nama: String,
    aktif: bool,
    cabang: Vec<BarisCabang>,
}

#[derive(Template)]
#[template(path = "klien.html")]
struct HalamanDaftar {
    menu: &'static str,
    sesi: Sesi,
    klien: Vec<BarisKlien>,
    tersimpan: bool,
}

type RowDaftar = (i64, String, bool, Option<i64>, Option<String>, Option<i64>, Option<bool>);

pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    let hasil: sqlx::Result<Vec<RowDaftar>> = sqlx::query_as(
        "SELECT k.id, k.nama, k.aktif = 1, c.id, c.nama, c.utc_offset_menit, c.aktif = 1
         FROM klien k LEFT JOIN cabang c ON c.klien_id = k.id
         WHERE ?1 IS NULL OR c.id IN (SELECT value FROM json_each(?1))
         ORDER BY k.aktif DESC, k.nama, c.aktif DESC, c.nama",
    )
    .bind(sesi.filter_cabang())
    .fetch_all(&db)
    .await;
    let rows = match hasil {
        Ok(r) => r,
        Err(e) => return gagal_server(e),
    };
    let mut hitung = match aset::cari(&db, &sesi, &aset::Filter::default()).await {
        Ok(b) => aset::hitung_per_cabang(&b),
        Err(e) => return gagal_server(e),
    };
    let mut klien: Vec<BarisKlien> = Vec::new();
    for (kid, knama, kaktif, cid, cnama, offset, caktif) in rows {
        if klien.last().is_none_or(|k| k.id != kid) {
            klien.push(BarisKlien { id: kid, nama: knama, aktif: kaktif, cabang: Vec::new() });
        }
        if let (Some(id), Some(nama), Some(offset), Some(aktif)) = (cid, cnama, offset, caktif) {
            klien.last_mut().expect("baru saja ditambah").cabang.push(BarisCabang { id, nama, zona: zona(offset), aktif, h: hitung.remove(&id).unwrap_or_default() });
        }
    }
    halaman(StatusCode::OK, HalamanDaftar { menu: "klien", sesi, klien, tersimpan: q.tersimpan.is_some() })
}

// ---------- Klien ----------

#[derive(Default)]
pub struct DataKlien {
    pub nama: String,
    pub catatan: String,
    pub aktif: bool,
}

#[derive(Deserialize)]
pub struct FormKlien {
    csrf: String,
    nama: String,
    #[serde(default)]
    catatan: String,
    status: Option<String>,
}

impl FormKlien {
    fn data(&self) -> DataKlien {
        DataKlien {
            nama: self.nama.trim().to_owned(),
            catatan: self.catatan.trim().to_owned(),
            aktif: self.status.as_deref() != Some("nonaktif"),
        }
    }
}

#[derive(Template)]
#[template(path = "klien-form.html")]
struct HalamanKlienForm {
    menu: &'static str,
    sesi: Sesi,
    id: Option<i64>,
    d: DataKlien,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

fn form_klien(sesi: Sesi, id: Option<i64>, d: DataKlien, err: (&'static str, &'static str)) -> Response {
    let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    halaman(status, HalamanKlienForm { menu: "klien", sesi, id, d, err_kolom: err.0, err_pesan: err.1 })
}

pub async fn form_klien_baru(sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    form_klien(sesi, None, DataKlien { aktif: true, ..Default::default() }, ("", ""))
}

pub async fn form_klien_ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let hasil: sqlx::Result<Option<(String, Option<String>, bool)>> =
        sqlx::query_as("SELECT nama, catatan, aktif = 1 FROM klien WHERE id = ?").bind(id).fetch_optional(&db).await;
    match hasil {
        Ok(Some((nama, catatan, aktif))) => form_klien(sesi, Some(id), DataKlien { nama, catatan: catatan.unwrap_or_default(), aktif }, ("", "")),
        Ok(None) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

pub async fn tambah_klien(State(db): State<SqlitePool>, sesi: Sesi, Form(f): Form<FormKlien>) -> Response {
    proses_klien(&db, sesi, None, f).await
}

pub async fn ubah_klien(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormKlien>) -> Response {
    match id_url(&id) {
        Ok(id) => proses_klien(&db, sesi, Some(id), f).await,
        Err(r) => r,
    }
}

async fn proses_klien(db: &SqlitePool, sesi: Sesi, id: Option<i64>, f: FormKlien) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(&f.csrf)) {
        return r;
    }
    let d = f.data();
    match simpan_klien(db, &sesi, id, &d).await {
        Ok(_) => Redirect::to("/klien?tersimpan=1").into_response(),
        Err(Gagal::Isian(k, p)) => form_klien(sesi, id, d, (k, p)),
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// Tambah (`id` None) atau ubah klien + audit dalam satu transaction.
pub async fn simpan_klien(db: &SqlitePool, pelaku: &Sesi, id: Option<i64>, d: &DataKlien) -> Result<i64, Gagal> {
    if !(1..=100).contains(&panjang(&d.nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if panjang(&d.catatan) > 1000 {
        return Err(Gagal::Isian("catatan", "Catatan maksimal 1.000 karakter"));
    }
    let catatan = kosong_jadi_null(&d.catatan);
    let dupe = |e| Gagal::unik(e, "nama", "Nama klien sudah dipakai");

    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut detail = Map::new();
    let (id, aksi) = match id {
        None => {
            let id: i64 = sqlx::query_scalar("INSERT INTO klien (nama, catatan) VALUES (?, ?) RETURNING id")
                .bind(&d.nama)
                .bind(catatan)
                .fetch_one(&mut *tx)
                .await
                .map_err(dupe)?;
            detail.insert("nama".into(), json!(d.nama));
            (id, "klien.buat")
        }
        Some(id) => {
            let lama: Option<(String, Option<String>, bool)> =
                sqlx::query_as("SELECT nama, catatan, aktif = 1 FROM klien WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
            let (nama, catatan_lama, aktif) = lama.ok_or(Gagal::TidakAda)?;
            sqlx::query(
                "UPDATE klien SET nama = ?, catatan = ?, aktif = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
            )
            .bind(&d.nama)
            .bind(catatan)
            .bind(d.aktif)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(dupe)?;
            beda(&mut detail, "nama", nama.as_str(), &d.nama);
            beda(&mut detail, "catatan", catatan_lama.as_deref(), catatan);
            beda(&mut detail, "aktif", aktif, d.aktif);
            if detail.is_empty() {
                return Ok(id); // tidak ada yang berubah, tidak perlu audit
            }
            (id, "klien.ubah")
        }
    };
    audit::catat(
        &mut *tx,
        Audit {
            pengguna_id: Some(pelaku.pengguna_id),
            aksi,
            objek_tipe: Some("klien"),
            objek_id: Some(id),
            klien_id: Some(id),
            detail: Some(Value::Object(detail)),
            ip: pelaku.ip.as_deref(),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

// ---------- Cabang ----------

#[derive(Default)]
pub struct DataCabang {
    pub nama: String,
    pub alamat: String,
    pub offset: i64,
    pub aktif: bool,
    /// FR-23: jadwal bawaan, untuk aset yang tidak punya jadwal sendiri
    pub hari: i64,
    pub mulai: String,
    pub selesai: String,
}

impl DataCabang {
    fn dari_isian(f: &Isian) -> DataCabang {
        let t = |k| isian(f, k).trim().to_owned();
        DataCabang {
            nama: t("nama"),
            alamat: t("alamat"),
            offset: t("zona").parse().unwrap_or(0),
            aktif: isian(f, "status") != "nonaktif",
            hari: aset::hari_isian(f),
            mulai: t("jadwal_mulai"),
            selesai: t("jadwal_selesai"),
        }
    }
}

/// "Sen–Jum, 08:00–17:00"; None jika tanpa jadwal
fn teks_jadwal(hari: i64, mulai: Option<&str>, selesai: Option<&str>) -> Option<String> {
    Some(format!("{}, {}–{}", aset::ringkas_hari(hari), mulai?, selesai?))
}

#[derive(Template)]
#[template(path = "cabang-form.html")]
struct HalamanCabangForm {
    menu: &'static str,
    sesi: Sesi,
    id: Option<i64>,
    klien_nama: String,
    hari: Vec<Opsi>,
    d: DataCabang,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

fn tampil_cabang(sesi: Sesi, id: Option<i64>, klien_nama: String, d: DataCabang, err: (&'static str, &'static str)) -> Response {
    let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    halaman(status, HalamanCabangForm { menu: "klien", sesi, id, klien_nama, hari: opsi_hari(d.hari), d, err_kolom: err.0, err_pesan: err.1 })
}

/// Nama klien, jika klien itu ada.
async fn nama_klien(db: &SqlitePool, klien_id: i64) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT nama FROM klien WHERE id = ?").bind(klien_id).fetch_optional(db).await
}

pub async fn form_cabang_baru(State(db): State<SqlitePool>, Path(klien_id): Path<String>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    let Ok(klien_id) = id_url(&klien_id) else { return tak_ada() };
    match nama_klien(&db, klien_id).await {
        Ok(Some(klien_nama)) => tampil_cabang(sesi, None, klien_nama, DataCabang { offset: 420, aktif: true, ..Default::default() }, ("", "")),
        Ok(None) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

pub async fn form_cabang_ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let hasil: sqlx::Result<Option<(String, String, String, i64, bool, i64, String, String)>> = sqlx::query_as(
        "SELECT k.nama, c.nama, coalesce(c.alamat, ''), c.utc_offset_menit, c.aktif = 1,
                c.jadwal_hari, coalesce(c.jadwal_mulai, ''), coalesce(c.jadwal_selesai, '')
         FROM cabang c JOIN klien k ON k.id = c.klien_id WHERE c.id = ?",
    )
    .bind(id)
    .fetch_optional(&db)
    .await;
    match hasil {
        Ok(Some((klien_nama, nama, alamat, offset, aktif, hari, mulai, selesai))) => {
            tampil_cabang(sesi, Some(id), klien_nama, DataCabang { nama, alamat, offset, aktif, hari, mulai, selesai }, ("", ""))
        }
        Ok(None) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

pub async fn tambah_cabang(State(db): State<SqlitePool>, Path(klien_id): Path<String>, sesi: Sesi, Form(f): Form<Isian>) -> Response {
    let Ok(klien_id) = id_url(&klien_id) else { return tak_ada() };
    proses_cabang(&db, sesi, klien_id, None, f).await
}

pub async fn ubah_cabang(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<Isian>) -> Response {
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let klien_id: sqlx::Result<Option<i64>> = sqlx::query_scalar("SELECT klien_id FROM cabang WHERE id = ?").bind(id).fetch_optional(&db).await;
    match klien_id {
        Ok(Some(klien_id)) => proses_cabang(&db, sesi, klien_id, Some(id), f).await,
        Ok(None) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

async fn proses_cabang(db: &SqlitePool, sesi: Sesi, klien_id: i64, id: Option<i64>, f: Isian) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(isian(&f, "csrf"))) {
        return r;
    }
    let d = DataCabang::dari_isian(&f);
    match simpan_cabang(db, &sesi, klien_id, id, &d).await {
        Ok(id) => Redirect::to(&format!("/cabang/{id}?tersimpan=1")).into_response(),
        Err(Gagal::Isian(kolom, pesan)) => match nama_klien(db, klien_id).await {
            Ok(Some(klien_nama)) => tampil_cabang(sesi, id, klien_nama, d, (kolom, pesan)),
            Ok(None) => tak_ada(),
            Err(e) => gagal_server(e),
        },
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// Tambah (`id` None, kode pendaftaran dibuat otomatis) atau ubah cabang + audit.
pub async fn simpan_cabang(db: &SqlitePool, pelaku: &Sesi, klien_id: i64, id: Option<i64>, d: &DataCabang) -> Result<i64, Gagal> {
    if !(1..=100).contains(&panjang(&d.nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if panjang(&d.alamat) > 500 {
        return Err(Gagal::Isian("alamat", "Alamat maksimal 500 karakter"));
    }
    if ![420, 480, 540].contains(&d.offset) {
        return Err(Gagal::Isian("umum", "Pilih zona waktu WIB, WITA, atau WIT."));
    }
    let (mulai, selesai) = aset::jam_jadwal(d.hari, &d.mulai, &d.selesai)?;
    let jadwal = teks_jadwal(d.hari, mulai.as_deref(), selesai.as_deref());
    let alamat = kosong_jadi_null(&d.alamat);
    let dupe = |e| Gagal::unik(e, "nama", "Nama cabang sudah ada di klien ini");

    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut detail = Map::new();
    let (id, aksi) = match id {
        None => {
            if nama_klien(db, klien_id).await?.is_none() {
                return Err(Gagal::TidakAda);
            }
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO cabang (klien_id, nama, alamat, utc_offset_menit, jadwal_hari, jadwal_mulai, jadwal_selesai, kode_pendaftaran)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(klien_id)
            .bind(&d.nama)
            .bind(alamat)
            .bind(d.offset)
            .bind(d.hari)
            .bind(mulai)
            .bind(selesai)
            .bind(kode_baru())
            .fetch_one(&mut *tx)
            .await
            .map_err(dupe)?;
            detail.insert("nama".into(), json!(d.nama));
            detail.insert("zona".into(), json!(zona(d.offset)));
            if let Some(j) = jadwal {
                detail.insert("jadwal".into(), json!(j));
            }
            (id, "cabang.buat")
        }
        Some(id) => {
            let lama: Option<(String, Option<String>, i64, bool, i64, Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT nama, alamat, utc_offset_menit, aktif = 1, jadwal_hari, jadwal_mulai, jadwal_selesai FROM cabang WHERE id = ?",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            let (nama, alamat_lama, offset, aktif, hari_lama, mulai_lama, selesai_lama) = lama.ok_or(Gagal::TidakAda)?;
            sqlx::query(
                "UPDATE cabang SET nama = ?, alamat = ?, utc_offset_menit = ?, aktif = ?, jadwal_hari = ?, jadwal_mulai = ?, jadwal_selesai = ?,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 WHERE id = ?",
            )
            .bind(&d.nama)
            .bind(alamat)
            .bind(d.offset)
            .bind(d.aktif)
            .bind(d.hari)
            .bind(mulai)
            .bind(selesai)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(dupe)?;
            beda(&mut detail, "nama", nama.as_str(), &d.nama);
            beda(&mut detail, "alamat", alamat_lama.as_deref(), alamat);
            beda(&mut detail, "zona", zona(offset), zona(d.offset));
            beda(&mut detail, "aktif", aktif, d.aktif);
            beda(&mut detail, "jadwal", teks_jadwal(hari_lama, mulai_lama.as_deref(), selesai_lama.as_deref()), jadwal);
            if detail.is_empty() {
                return Ok(id);
            }
            (id, "cabang.ubah")
        }
    };
    audit::catat(
        &mut *tx,
        Audit {
            pengguna_id: Some(pelaku.pengguna_id),
            aksi,
            objek_tipe: Some("cabang"),
            objek_id: Some(id),
            klien_id: Some(klien_id),
            detail: Some(Value::Object(detail)),
            ip: pelaku.ip.as_deref(),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Kode pendaftaran agent (AC-03.3) atau link laporan (BR-29) yang baru; yang lama langsung tidak berlaku.
/// Kodenya tidak dicatat di audit.
pub async fn ganti_kode(db: &SqlitePool, pelaku: &Sesi, id: i64, aksi: &str) -> Result<(), Gagal> {
    let sql = if aksi == "cabang.buat_ulang_kode" {
        "UPDATE cabang SET kode_pendaftaran = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ? RETURNING klien_id"
    } else {
        "UPDATE cabang SET kode_laporan = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ? RETURNING klien_id"
    };
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let klien_id: Option<i64> =
        sqlx::query_scalar(sql).bind((aksi != "cabang.matikan_link").then(kode_baru)).bind(id).fetch_optional(&mut *tx).await?;
    let klien_id = klien_id.ok_or(Gagal::TidakAda)?;
    audit::catat(
        &mut *tx,
        Audit {
            pengguna_id: Some(pelaku.pengguna_id),
            aksi,
            objek_tipe: Some("cabang"),
            objek_id: Some(id),
            klien_id: Some(klien_id),
            ip: pelaku.ip.as_deref(),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn buat_ulang_kode(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    proses_kode(&db, sesi, &id, &f.csrf, "cabang.buat_ulang_kode", "kode").await
}

#[derive(Deserialize)]
pub struct FormLink {
    csrf: String,
    /// kosong = buat atau ganti
    #[serde(default)]
    matikan: String,
}

/// POST /cabang/{id}/link-laporan
pub async fn link_laporan(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormLink>) -> Response {
    let (aksi, pesan) = if f.matikan.is_empty() { ("cabang.link_laporan", "link") } else { ("cabang.matikan_link", "link-mati") };
    proses_kode(&db, sesi, &id, &f.csrf, aksi, pesan).await
}

async fn proses_kode(db: &SqlitePool, sesi: Sesi, id: &str, csrf: &str, aksi: &str, pesan: &str) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(csrf)) {
        return r;
    }
    let Ok(id) = id_url(id) else { return tak_ada() };
    match ganti_kode(db, &sesi, id, aksi).await {
        Ok(()) => Redirect::to(&format!("/cabang/{id}?tersimpan={pesan}")).into_response(),
        Err(Gagal::Db(e)) => gagal_server(e),
        Err(_) => tak_ada(),
    }
}

// ---------- Detail cabang ----------

struct Cabang {
    id: i64,
    klien_nama: String,
    klien_aktif: bool,
    nama: String,
    alamat: Option<String>,
    zona: &'static str,
    jadwal: Option<String>,
    kode: String,
    aktif: bool,
    aset: i64,
    /// BR-29: alamat form laporan untuk orang cabang; None = mati
    link_laporan: Option<String>,
}

#[derive(Template)]
#[template(path = "cabang.html")]
struct HalamanCabang {
    h: Hitung,
    bermasalah: Vec<aset::Baris>,
    aktivitas: Vec<aktivitas::Baris>,
    penjaga: Option<agent::Penjaga>,
    internet: jaringan::Panel,
    /// yang belum ditutup
    tiket: Vec<tiket::Baris>,
    menu: &'static str,
    sesi: Sesi,
    c: Cabang,
    perintah: String,
    perintah_cmd: String,
    perintah_unix: String,
    /// lihat `agent_cocok`
    cocok: &'static str,
    url: String,
    pesan: Option<&'static str>,
}

type IsiCabang = (Hitung, Vec<aset::Baris>, Vec<aktivitas::Baris>, Option<agent::Penjaga>, jaringan::Panel, Vec<tiket::Baris>);

async fn isi_cabang(db: &SqlitePool, sesi: &Sesi, id: i64, offset: i64) -> sqlx::Result<IsiCabang> {
    let cabang = Some(id.to_string());
    let mut baris = aset::cari(db, sesi, &aset::Filter { cabang: cabang.clone(), ..Default::default() }).await?;
    let h = aset::hitung_per_cabang(&baris).remove(&id).unwrap_or_default();
    baris.retain(|b| b.pantau == "bermasalah");
    baris.truncate(10);
    let tiket = tiket::cari(db, sesi, &tiket::Filter { cabang: cabang.clone(), ..Default::default() }, 10, 0).await?;
    let f = aktivitas::Filter { cabang, ..Default::default() };
    let internet = jaringan::panel(db, id, offset, aset::sekarang()).await?;
    Ok((h, baris, aktivitas::cari(db, sesi, &f, 10, 0).await?, agent::penjaga(db, id).await?, internet, tiket))
}

type RowCabang = (String, bool, String, Option<String>, i64, String, bool, i64, i64, Option<String>, Option<String>, Option<String>);

pub async fn detail_cabang(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Query(q): Query<QueryTersimpan>, headers: HeaderMap) -> Response {
    let Ok(id) = id_url(&id) else { return tak_ada() };
    let cocok = agent_cocok(&headers);
    let hasil: sqlx::Result<Option<RowCabang>> = sqlx::query_as(
        "SELECT k.nama, k.aktif = 1, c.nama, c.alamat, c.utc_offset_menit, c.kode_pendaftaran, c.aktif = 1,
                (SELECT count(*) FROM aset a WHERE a.cabang_id = c.id), c.jadwal_hari, c.jadwal_mulai, c.jadwal_selesai, c.kode_laporan
         FROM cabang c JOIN klien k ON k.id = c.klien_id WHERE c.id = ?",
    )
    .bind(id)
    .fetch_optional(&db)
    .await;
    let (klien_nama, klien_aktif, nama, alamat, offset, kode, aktif, aset, hari, mulai, selesai, kode_laporan) = match hasil {
        Ok(Some(r)) => r,
        Ok(None) => return tak_ada(),
        Err(e) => return gagal_server(e),
    };
    if !sesi.boleh_cabang(id) {
        return tak_ada(); // EC-13: cabang lain = 404, bukan 403
    }
    let (h, bermasalah, aktivitas, penjaga, internet, tiket) = match isi_cabang(&db, &sesi, id, offset).await {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let url = url_publik();
    let perintah = perintah_pasang(&url, &kode);
    let perintah_cmd = perintah_cmd(&url, &kode);
    let perintah_unix = perintah_unix(&url, &kode);
    let pesan = match q.tersimpan.as_deref() {
        Some("aktivitas") => Some("Aktivitas dicatat"),
        Some("kode") => Some("Kode pendaftaran dibuat ulang. Kode lama sudah tidak berlaku."),
        Some("link") => Some("Link laporan dibuat. Link sebelumnya, kalau ada, sudah tidak berlaku."),
        Some("link-mati") => Some("Link laporan dimatikan."),
        Some(_) => Some("Cabang disimpan."),
        None => None,
    };
    let jadwal = teks_jadwal(hari, mulai.as_deref(), selesai.as_deref());
    let link_laporan = kode_laporan.map(|k| format!("{url}/lapor/{k}"));
    let c = Cabang { id, klien_nama, klien_aktif, nama, alamat, zona: zona(offset), jadwal, kode, aktif, aset, link_laporan };
    let h = HalamanCabang { h, bermasalah, aktivitas, penjaga, internet, tiket, menu: "klien", sesi, c, perintah, perintah_cmd, perintah_unix, cocok, url, pesan };
    halaman(StatusCode::OK, h)
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn perintah_unduh_lalu_pasang() {
        assert_eq!(
            perintah_pasang("https://it.domainmu.com", "ABCD2345EFGH"),
            "[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; $ProgressPreference = 'SilentlyContinue'; \
             Invoke-WebRequest https://it.domainmu.com/static/pantauit-agent.exe -UseBasicParsing -OutFile $env:TEMP\\pantauit-agent.exe; \
             & $env:TEMP\\pantauit-agent.exe install --server https://it.domainmu.com --kode ABCD2345EFGH"
        );
        assert_eq!(
            perintah_cmd("https://it.domainmu.com", "ABCD2345EFGH"),
            "cd /d \"%TEMP%\" && >pantauit-unduh.js echo \
             try{h=new ActiveXObject(\"WinHttp.WinHttpRequest.5.1\");h.Open(\"GET\",\"https://it.domainmu.com/static/pantauit-agent.cmd\",false);\
             try{h.Option(9)=2048}catch(e){}h.Send();if(h.Status!=200)throw new Error(\"HTTP \"+h.Status);\
             f=new ActiveXObject(\"Scripting.FileSystemObject\").CreateTextFile(\"pantauit-agent.cmd\",true);f.Write(h.ResponseText);f.Close()}\
             catch(e){WScript.Echo(\"Unduhan gagal: \"+e.message);WScript.Quit(1)} \
             && cscript //Nologo pantauit-unduh.js && .\\pantauit-agent.cmd install --server https://it.domainmu.com --kode ABCD2345EFGH"
        );
        assert_eq!(
            perintah_unix("https://it.domainmu.com", "ABCD2345EFGH"),
            "(cd \"$(mktemp -d)\" && curl -fsSLO https://it.domainmu.com/static/pantauit-agent.sh \
             && sh pantauit-agent.sh install --server https://it.domainmu.com --kode ABCD2345EFGH)"
        );
    }

    #[test]
    fn agent_sesuai_perangkat() {
        let cek = |ua: &str, versi: &str, bit: &str| {
            let mut h = HeaderMap::new();
            for (k, v) in [("user-agent", ua), ("sec-ch-ua-platform-version", versi), ("sec-ch-ua-bitness", bit)] {
                h.insert(k, v.parse().unwrap());
            }
            agent_cocok(&h)
        };
        let chrome = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/109.0.0.0 Safari/537.36";
        assert_eq!(cek(chrome, "\"10.0.0\"", "\"64\""), "windows");
        assert_eq!(cek(chrome, "\"15.0.0\"", "\"64\""), "windows");
        assert_eq!(cek(chrome, "\"0.1.0\"", "\"64\""), "windows-lama");
        assert_eq!(cek(chrome, "\"10.0.0\"", "\"32\""), "windows-lama");
        // tanpa client hints: Firefox, IE, dan halaman pertama yang dibuka
        for (ua, hasil) in [
            (chrome, "windows"),
            ("Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0", "windows"),
            ("Mozilla/5.0 (Windows NT 10.0; rv:140.0) Gecko/20100101 Firefox/140.0", "windows-lama"),
            ("Mozilla/5.0 (Windows NT 6.1; Win64; x64; rv:115.0) Gecko/20100101 Firefox/115.0", "windows-lama"),
            ("Mozilla/5.0 (Windows NT 6.1; WOW64; Trident/7.0; rv:11.0) like Gecko", "windows-lama"),
            ("Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36", "android"),
            ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15", "unix"),
            ("Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0", "unix"),
            ("Mozilla/5.0 (X11; FreeBSD amd64; rv:140.0) Gecko/20100101 Firefox/140.0", "unix"),
            ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148", ""),
            ("Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36", ""),
            ("", ""),
        ] {
            assert_eq!(cek(ua, "", ""), hasil, "{ua}");
        }
    }

    async fn siapkan() -> (SqlitePool, Sesi) {
        let db = crate::buka_db("sqlite::memory:").await.unwrap();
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
        (db, admin)
    }

    fn klien(nama: &str) -> DataKlien {
        DataKlien { nama: nama.into(), catatan: String::new(), aktif: true }
    }

    fn cabang(nama: &str) -> DataCabang {
        DataCabang { nama: nama.into(), offset: 420, aktif: true, ..Default::default() }
    }

    #[tokio::test]
    async fn nama_kembar() {
        let (db, admin) = siapkan().await;
        let a = simpan_klien(&db, &admin, None, &klien("Klien A")).await.unwrap();
        let b = simpan_klien(&db, &admin, None, &klien("Klien B")).await.unwrap();
        assert!(matches!(simpan_klien(&db, &admin, None, &klien("klien a")).await, Err(Gagal::Isian("nama", "Nama klien sudah dipakai"))));

        // AC-03.1: " medan" dibaca "medan", kembar dengan "Medan" di klien yang sama
        simpan_cabang(&db, &admin, a, None, &cabang("Medan")).await.unwrap();
        let isian = |nama: &str| DataCabang::dari_isian(&vec![("nama".into(), nama.into()), ("zona".into(), "420".into())]);
        let d = isian(" medan");
        assert!(matches!(simpan_cabang(&db, &admin, a, None, &d).await, Err(Gagal::Isian("nama", "Nama cabang sudah ada di klien ini"))));
        simpan_cabang(&db, &admin, b, None, &d).await.unwrap();
    }

    #[tokio::test]
    async fn kode_pendaftaran() {
        let (db, admin) = siapkan().await;
        let a = simpan_klien(&db, &admin, None, &klien("Klien A")).await.unwrap();
        // AC-03.2: tanpa memilih zona → WIB, kode 12 karakter otomatis
        let id = simpan_cabang(&db, &admin, a, None, &cabang("Medan")).await.unwrap();
        let ambil = || sqlx::query_as::<_, (i64, String)>("SELECT utc_offset_menit, kode_pendaftaran FROM cabang WHERE id = ?").bind(id).fetch_one(&db);
        let (offset, kode) = ambil().await.unwrap();
        assert_eq!(offset, 420);
        assert_eq!(kode.len(), 12);
        assert!(kode.bytes().all(|b| HURUF_KODE.contains(&b)));

        // AC-03.3: buat ulang → kode berubah, audit tanpa kode
        ganti_kode(&db, &admin, id, "cabang.buat_ulang_kode").await.unwrap();
        let (_, kode_baru) = ambil().await.unwrap();
        assert_ne!(kode, kode_baru);
        // BR-29: link laporan punya kode sendiri, jadi orang cabang tidak bisa mendaftarkan agent
        let link = || sqlx::query_scalar::<_, Option<String>>("SELECT kode_laporan FROM cabang WHERE id = ?").bind(id).fetch_one(&db);
        assert_eq!(link().await.unwrap(), None);
        ganti_kode(&db, &admin, id, "cabang.link_laporan").await.unwrap();
        let kode_link = link().await.unwrap().unwrap();
        assert!(kode_link.len() == 12 && kode_link != kode_baru && ambil().await.unwrap().1 == kode_baru);
        let bocor: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE detail LIKE '%' || ? || '%' OR detail LIKE '%' || ? || '%'")
            .bind(&kode_link)
            .bind(&kode_baru)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(bocor, 0);
        ganti_kode(&db, &admin, id, "cabang.matikan_link").await.unwrap();
        assert_eq!(link().await.unwrap(), None);
        assert!(matches!(ganti_kode(&db, &admin, 999, "cabang.buat_ulang_kode").await, Err(Gagal::TidakAda)));
    }

    #[tokio::test]
    async fn ubah_dan_nonaktif() {
        let (db, admin) = siapkan().await;
        let a = simpan_klien(&db, &admin, None, &klien("Klien A")).await.unwrap();
        let id = simpan_cabang(&db, &admin, a, None, &cabang("Medan")).await.unwrap();
        simpan_cabang(&db, &admin, a, Some(id), &DataCabang { offset: 480, aktif: false, ..cabang("Medan") }).await.unwrap();
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'cabang.ubah'").fetch_one(&db).await.unwrap();
        assert_eq!(detail, r#"{"aktif":[true,false],"zona":["WIB","WITA"]}"#);
        // jadwal bawaan (FR-23): hari tanpa jam ditolak
        let berjadwal = |mulai: &str| DataCabang { offset: 480, aktif: false, hari: 31, mulai: mulai.into(), selesai: "17:00".into(), ..cabang("Medan") };
        assert!(matches!(simpan_cabang(&db, &admin, a, Some(id), &berjadwal("")).await, Err(Gagal::Isian("jadwal", _))));
        simpan_cabang(&db, &admin, a, Some(id), &berjadwal("08:00")).await.unwrap();
        let detail: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'cabang.ubah' ORDER BY id DESC").fetch_one(&db).await.unwrap();
        assert_eq!(detail, r#"{"jadwal":[null,"Sen–Jum, 08:00–17:00"]}"#);
        simpan_cabang(&db, &admin, a, Some(id), &DataCabang { offset: 480, aktif: false, ..cabang("Medan") }).await.unwrap();
        sqlx::query("DELETE FROM audit_log WHERE id > (SELECT min(id) FROM audit_log WHERE aksi = 'cabang.ubah')").execute(&db).await.unwrap();
        // simpan tanpa perubahan → tidak ada audit baru
        simpan_cabang(&db, &admin, a, Some(id), &DataCabang { offset: 480, aktif: false, ..cabang("Medan") }).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE aksi = 'cabang.ubah'").fetch_one(&db).await.unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn viewer_dibatasi_klien_dan_cabang() {
        let (db, admin) = siapkan().await;
        let a = simpan_klien(&db, &admin, None, &klien("Klien A")).await.unwrap();
        let b = simpan_klien(&db, &admin, None, &klien("Klien B")).await.unwrap();
        let medan = simpan_cabang(&db, &admin, a, None, &cabang("Medan")).await.unwrap();
        let denpasar = simpan_cabang(&db, &admin, b, None, &cabang("Denpasar")).await.unwrap();
        let ubud = simpan_cabang(&db, &admin, b, None, &cabang("Ubud")).await.unwrap();
        let mut bos = crate::pengguna::Data {
            username: "bos".into(),
            nama: "Bos".into(),
            peran: "viewer".into(),
            aktif: true,
            password: "password-bos-1".into(),
            terbatas: true,
            klien: vec![a],
            cabang: vec![denpasar],
            ..Default::default()
        };
        let id = crate::pengguna::simpan(&db, &admin, None, &bos).await.unwrap();
        let crate::auth::HasilLogin::Masuk { token } = crate::auth::coba_login(&db, "bos", "password-bos-1", None).await.unwrap() else {
            panic!()
        };
        // AC-16.2: cabang baru di klien yang dipilih langsung ikut; cabang lain di klien B tidak
        let binjai = simpan_cabang(&db, &admin, a, None, &cabang("Binjai")).await.unwrap();
        let sesi = crate::auth::cek_sesi(&db, &token).await.unwrap().unwrap();
        assert!(sesi.viewer() && !sesi.lihat_jaringan && !sesi.lihat_harga);
        assert_eq!([medan, binjai, denpasar, ubud].map(|c| sesi.boleh_cabang(c)), [true, true, true, false]);
        // AC-16.1: diubah jadi semua klien (owner) → berlaku tanpa login ulang
        (bos.terbatas, bos.password) = (false, String::new());
        crate::pengguna::simpan(&db, &admin, Some(id), &bos).await.unwrap();
        let sesi = crate::auth::cek_sesi(&db, &token).await.unwrap().unwrap();
        assert!(sesi.viewer() && sesi.filter_cabang().is_none());
        // AC-02.2: IT dan Superadmin melihat semua, sisa pembatasan IT dari versi lama diabaikan
        bos.peran = "it".into();
        crate::pengguna::simpan(&db, &admin, Some(id), &bos).await.unwrap();
        sqlx::query("INSERT INTO pengguna_klien (pengguna_id, klien_id) VALUES (?, ?)").bind(id).bind(a).execute(&db).await.unwrap();
        assert!(crate::auth::cek_sesi(&db, &token).await.unwrap().unwrap().filter_cabang().is_none());
        assert_eq!(admin.filter_cabang(), None);
    }
}
