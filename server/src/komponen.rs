//! FR-21: komponen PC (RAM, disk, VGA, PSU, dst.) dan sparepart. Superadmin dan IT; hapus hanya Superadmin.
//! Satu baris = satu barang selama terpasang di satu aset, jadi yang sudah dilepas tetap tercatat asal dan nasibnya.

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use pantauit_shared::{Laporan, Spek, bersihkan_seri_komponen};
use serde::Deserialize;
use serde_json::{Map, json};
use sqlx::{SqliteConnection, SqlitePool};

use crate::agent::gb;
use crate::aset::{DIUBAH_ORANG_LAIN, Grup, Opsi, PER_HALAMAN, label, opsi, panjang, pilihan_cabang, tanggal};
use crate::audit::{self, Audit, beda};
use crate::auth::{FormCsrf, Sesi};
use crate::web::{Gagal, angka, gagal_server, halaman, id_url, isi, query, tak_ada};

const JENIS: [(&str, &str); 7] = [
    ("motherboard", "Motherboard"),
    ("cpu", "Prosesor"),
    ("ram", "RAM"),
    ("disk", "Disk"),
    ("gpu", "VGA"),
    ("psu", "Power supply"),
    ("lainnya", "Lainnya"),
];
/// Yang dibaca agent, jadi tidak perlu dicatat manual di PC ber-agent.
const DARI_AGENT: [&str; 5] = ["motherboard", "cpu", "ram", "disk", "gpu"];
/// Ke mana barang yang sudah dilepas. Belum dipilih (NULL) = belum dicatat.
const NASIB: [(&str, &str); 5] =
    [("disimpan", "Disimpan"), ("dipindah", "Dipasang di aset lain"), ("rusak", "Rusak"), ("dibuang", "Dibuang atau dijual"), ("hilang", "Hilang")];
const NASIB_FILTER: [(&str, &str); 7] = [("belum", "Belum dicatat"), NASIB[0], NASIB[1], NASIB[2], NASIB[3], NASIB[4], ("semua", "Semua yang pernah dilepas")];

/// "Kingston KF3200C16D4/8GX, 8 GB", atau "RAM 8 GB" dari agent lama
fn judul(jenis: &str, nama: &str, kapasitas: Option<i64>) -> String {
    let ukuran = kapasitas.map(|k| if jenis == "ram" { gb(k) } else { format!("{k} GB") });
    match ukuran {
        Some(u) if nama.is_empty() => format!("{} {u}", label(&JENIS, jenis)),
        Some(u) => format!("{nama}, {u}"),
        None => nama.to_owned(),
    }
}

// ---------- Dari laporan agent (BR-25) ----------

/// Barang yang tidak terbaca lalu kembali dalam 24 jam dianggap tidak pernah dilepas (disk telat siap, RAM dibersihkan).
const BATAS_KEMBALI: i64 = 86_400;

/// Satu barang di laporan agent.
struct Barang {
    jenis: &'static str,
    /// kosong untuk RAM dari agent lama
    nama: String,
    kapasitas: Option<i64>,
    seri: Option<String>,
}

/// Komponen yang sudah tercatat di aset ini.
#[derive(sqlx::FromRow)]
struct Lama {
    id: i64,
    jenis: String,
    nama: String,
    kapasitas: Option<i64>,
    nomor_seri: Option<String>,
    otomatis: bool,
    terpasang: bool,
    /// sudah dilepas, tapi boleh dibuka lagi jika barangnya terbaca lagi
    bisa_kembali: bool,
}

impl Lama {
    fn sama_seri(&self, b: &Barang) -> bool {
        self.jenis == b.jenis && b.seri.is_some() && self.nomor_seri == b.seri
    }

    /// Tanpa nomor seri di salah satu sisi (agent lama, atau RAM yang tidak punya), cukup kapasitas dan namanya.
    fn serupa(&self, b: &Barang) -> bool {
        self.otomatis
            && self.jenis == b.jenis
            && (self.nomor_seri.is_none() || b.seri.is_none())
            && self.kapasitas == b.kapasitas
            && (self.nama.is_empty() || b.nama.is_empty() || kunci(&self.nama) == kunci(&b.nama))
    }
}

/// "AMD Radeon(TM) RX 560 Series" dan "Radeon RX 560" sama: update driver suka mengganti nama kartu yang sama.
fn kunci(nama: &str) -> String {
    let nama = nama.to_uppercase().replace("(TM)", " ").replace("(R)", " ");
    let kata = nama.split(|c: char| !c.is_alphanumeric()).filter(|k| !["", "AMD", "ATI", "NVIDIA", "SERIES", "GRAPHICS"].contains(k));
    kata.collect::<Vec<_>>().join(" ")
}

/// Kartu VGA yang bisa dicopot. Grafis bawaan prosesor sering mati sendiri begitu kartu dipasang, jadi tidak dicatat.
fn kartu_vga(nama: &str) -> bool {
    let n = nama.to_uppercase().replace("(TM)", "").replace("(R)", "");
    let ada = |kata: &[&str]| kata.iter().any(|k| n.contains(k));
    // "AMD Radeon RX Vega 11 Graphics", "AMD Radeon 780M", dan "Intel Arc Graphics" ada di dalam prosesor
    let radeon = ada(&["RADEON"]) && !ada(&["VEGA"]) && (ada(&[" RX "]) || !n.ends_with("GRAPHICS") && !n.ends_with(['D', 'M', 'G']));
    ada(&["NVIDIA", "GEFORCE", "QUADRO", "ARC A", "ARC B", "ARC PRO"]) || radeon
}

/// Perangkat keras mesin virtual hanya setelan, bukan barang.
fn mesin_virtual(s: &Spek) -> bool {
    let teks = [&s.pabrikan, &s.model].map(|t| t.as_deref().unwrap_or_default().to_uppercase());
    teks[0] == "XEN" || teks.iter().any(|t| ["VIRTUAL", "VMWARE", "QEMU", "KVM"].iter().any(|k| t.contains(k)))
}

fn barang(l: &Laporan, s: &Spek) -> Vec<Barang> {
    let satu = |jenis, nama: &String| Barang { jenis, nama: nama.clone(), kapasitas: None, seri: None };
    let mut b: Vec<Barang> = s.motherboard.iter().map(|m| satu("motherboard", m)).collect();
    b.extend(s.cpu.iter().map(|c| satu("cpu", c)));
    b.extend(s.ram.iter().map(|r| Barang {
        jenis: "ram",
        nama: r.nama.clone().unwrap_or_default(),
        kapasitas: Some(r.kapasitas_mb),
        seri: bersihkan_seri_komponen(r.nomor_seri.as_deref()),
    }));
    b.extend(l.disk.iter().map(|d| Barang {
        jenis: "disk",
        nama: d.model.clone(),
        kapasitas: d.total_gb.filter(|g| *g > 0),
        seri: bersihkan_seri_komponen(d.nomor_seri.as_deref()),
    }));
    b.extend(s.gpu.iter().filter(|g| kartu_vga(g)).map(|g| satu("gpu", g)));
    // RAM murah kadang bernomor seri sama semua, jadi nomornya tidak membedakan apa pun
    let kembar: Vec<bool> =
        b.iter().map(|x| x.seri.is_some() && b.iter().filter(|y| y.jenis == x.jenis && y.seri == x.seri).count() > 1).collect();
    b.iter_mut().zip(kembar).filter(|(_, kembar)| *kembar).for_each(|(x, _)| x.seri = None);
    b
}

/// Jenis yang tidak terbaca di laporan ini jangan dianggap dilepas.
fn terbaca(l: &Laporan, s: &Spek, jenis: &str) -> bool {
    match jenis {
        "motherboard" => s.motherboard.is_some(),
        "cpu" => s.cpu.is_some(),
        "ram" => !s.ram.is_empty(),
        "disk" => !l.disk.is_empty(),
        // tanpa driver, Windows menyebut kartu apa pun "Microsoft Basic Display Adapter" atau "Standard VGA Graphics Adapter"
        _ => !s.gpu.is_empty() && !s.gpu.iter().any(|g| g.contains("Basic Display") || g.contains("Standard VGA")),
    }
}

/// Samakan komponen aset dengan laporan agent: barang baru dicatat, yang tidak terbaca lagi dianggap dilepas.
pub async fn samakan(tx: &mut SqliteConnection, aset_id: i64, l: &Laporan, ip: Option<&str>, kini: i64) -> sqlx::Result<()> {
    // HP dan tablet: RAM-nya tidak bisa dicopot, dan ukuran yang dilaporkan berubah tiap pembaruan Android
    let Some(s) = l.spek.as_ref().filter(|s| !mesin_virtual(s) && !l.os.starts_with("Android")) else { return Ok(()) };
    let barang = barang(l, s);
    // tercatat pindah, tapi aset tujuannya masih memasangnya juga: nomor serinya ternyata tidak unik
    let lama: Vec<Lama> = sqlx::query_as(
        "SELECT id, jenis, nama, kapasitas, nomor_seri, otomatis = 1 AS otomatis, dilepas_at IS NULL AS terpasang,
                dilepas_at IS NOT NULL AND CASE
                  WHEN nasib IS NULL THEN unixepoch(dilepas_at) > ?2
                  WHEN nasib = 'dipindah' THEN EXISTS (SELECT 1 FROM komponen x WHERE x.jenis = k.jenis AND x.nomor_seri = k.nomor_seri
                                                         AND x.dilepas_at IS NULL AND x.aset_id <> k.aset_id)
                  ELSE 0 END AS bisa_kembali
         FROM komponen k WHERE aset_id = ?1 ORDER BY id",
    )
    .bind(aset_id)
    .bind(kini - BATAS_KEMBALI)
    .fetch_all(&mut *tx)
    .await?;

    // Pasangkan tiap barang dengan catatannya: yang terpasang dulu, nomor seri dulu.
    let mut pasangan: Vec<Option<usize>> = vec![None; barang.len()];
    let mut dipakai = vec![false; lama.len()];
    let cara: [(bool, fn(&Lama, &Barang) -> bool); 4] =
        [(true, Lama::sama_seri), (true, Lama::serupa), (false, Lama::sama_seri), (false, Lama::serupa)];
    for (terpasang, cocok) in cara {
        for (b, p) in barang.iter().zip(&mut pasangan).filter(|(_, p)| p.is_none()) {
            let ada = |i: &usize| {
                let k = &lama[*i];
                !dipakai[*i] && if terpasang { k.terpasang } else { k.bisa_kembali } && cocok(k, b)
            };
            if let Some(i) = (0..lama.len()).find(ada) {
                dipakai[i] = true;
                *p = Some(i);
            }
        }
    }

    let (mut dipasang, mut dilepas) = (Vec::new(), Vec::new());
    for (b, p) in barang.iter().zip(&pasangan) {
        let Some(k) = p.map(|i| &lama[i]) else {
            // AC-21.7: disk tanpa nomor seri = disk USB, atau dari agent lama yang tidak bisa membedakannya
            if b.jenis == "disk" && b.seri.is_none() {
                continue;
            }
            // grafis bawaan tidak dicatat, jadi "belum ada VGA" di PC yang sudah tercatat berarti kartunya memang baru
            let pertama = !lama.iter().any(|k| k.otomatis && (k.jenis == b.jenis || b.jenis == "gpu"));
            let id = sqlx::query(
                "INSERT INTO komponen (aset_id, jenis, nama, kapasitas, nomor_seri, otomatis, dipasang)
                 SELECT a.id, ?2, ?3, ?4, ?5, 1, iif(?6, NULL, date(?7, 'unixepoch', c.utc_offset_menit || ' minutes'))
                 FROM aset a JOIN cabang c ON c.id = a.cabang_id WHERE a.id = ?1",
            )
            .bind(aset_id)
            .bind(b.jenis)
            .bind(&b.nama)
            .bind(b.kapasitas)
            .bind(&b.seri)
            .bind(pertama)
            .bind(kini)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
            tutup_yang_lama(tx, id, b, aset_id, false, kini).await?;
            if !pertama {
                dipasang.push(judul(b.jenis, &b.nama, b.kapasitas));
            }
            continue;
        };
        // agent baru melengkapi catatan dari agent lama, dan mengambil alih yang diketik manual
        let nama = if b.nama.is_empty() { &k.nama } else { &b.nama };
        let (kapasitas, seri) = (b.kapasitas.or(k.kapasitas), b.seri.as_ref().or(k.nomor_seri.as_ref()));
        if !k.terpasang || !k.otomatis || *nama != k.nama || kapasitas != k.kapasitas || seri != k.nomor_seri.as_ref() {
            sqlx::query(
                "UPDATE komponen SET nama = ?, kapasitas = ?, nomor_seri = ?, otomatis = 1, dilepas_at = NULL, nasib = NULL, pindah_ke = NULL,
                        versi = versi + 1 WHERE id = ?",
            )
            .bind(nama)
            .bind(kapasitas)
            .bind(seri)
            .bind(k.id)
            .execute(&mut *tx)
            .await?;
        }
        if !k.terpasang {
            tutup_yang_lama(tx, k.id, b, aset_id, true, kini).await?;
            dipasang.push(judul(b.jenis, nama, kapasitas));
        }
    }

    for (k, _) in lama.iter().zip(&dipakai).filter(|(k, dipakai)| k.terpasang && k.otomatis && !**dipakai && terbaca(l, s, &k.jenis)) {
        // PC tujuannya lebih dulu menyala dan melapor: langsung tercatat pindah
        let tujuan: Option<i64> = sqlx::query_scalar(
            "SELECT x.aset_id FROM komponen x JOIN aset t ON t.id = x.aset_id
             WHERE x.jenis = ?1 AND x.nomor_seri = ?2 AND x.dilepas_at IS NULL AND x.aset_id <> ?3
               AND t.klien_id = (SELECT klien_id FROM aset WHERE id = ?3)",
        )
        .bind(&k.jenis)
        .bind(&k.nomor_seri)
        .bind(aset_id)
        .fetch_optional(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE komponen SET dilepas_at = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), nasib = ?, pindah_ke = ?, versi = versi + 1 WHERE id = ?",
        )
        .bind(kini)
        .bind(tujuan.map(|_| "dipindah"))
        .bind(tujuan)
        .bind(k.id)
        .execute(&mut *tx)
        .await?;
        dilepas.push(judul(&k.jenis, &k.nama, k.kapasitas));
    }

    let mut detail = Map::new();
    for (kunci, isi) in [("dipasang", dipasang), ("dilepas", dilepas)] {
        if !isi.is_empty() {
            detail.insert(kunci.into(), json!(isi.join("; ")));
        }
    }
    if detail.is_empty() {
        return Ok(());
    }
    let klien_id = sqlx::query_scalar("SELECT klien_id FROM aset WHERE id = ?").bind(aset_id).fetch_one(&mut *tx).await?;
    let a = Audit { aksi: "agent.komponen", objek_tipe: Some("aset"), objek_id: Some(aset_id), klien_id, detail: Some(detail.into()), ip, ..Default::default() };
    audit::catat(&mut *tx, a).await
}

/// Barang bernomor seri yang muncul di `aset_id` tidak mungkin masih di tempat lama: catatan lamanya di klien yang sama
/// ditutup sebagai pindah. Aset lama yang agent-nya sedang online dibiarkan, karena dia sendiri yang akan melapor.
/// `kembali` = barangnya terbaca lagi di aset yang sama; aset lain yang cuma sedang mati juga dibiarkan.
async fn tutup_yang_lama(tx: &mut SqliteConnection, id: i64, b: &Barang, aset_id: i64, kembali: bool, kini: i64) -> sqlx::Result<()> {
    let Some(seri) = &b.seri else { return Ok(()) };
    sqlx::query(
        "UPDATE komponen SET dilepas_at = coalesce(dilepas_at, strftime('%Y-%m-%dT%H:%M:%SZ', ?5, 'unixepoch')), nasib = 'dipindah',
                pindah_ke = ?4, versi = versi + 1
         WHERE jenis = ?2 AND nomor_seri = ?3 AND id <> ?1
           AND aset_id IN (SELECT id FROM aset WHERE klien_id = (SELECT klien_id FROM aset WHERE id = ?4))
           AND iif(dilepas_at IS NULL,
                   NOT EXISTS (SELECT 1 FROM agent g WHERE g.aset_id = komponen.aset_id AND g.aktif = 1 AND (?6 OR g.status_koneksi = 'online')),
                   nasib IS NOT 'dipindah')",
    )
    .bind(id)
    .bind(b.jenis)
    .bind(seri)
    .bind(aset_id)
    .bind(kini)
    .bind(kembali)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

// ---------- Daftar: panel di detail aset, dan halaman Sparepart ----------

#[derive(sqlx::FromRow)]
pub struct Baris {
    pub id: i64,
    jenis: String,
    nama: String,
    kapasitas: Option<i64>,
    pub nomor_seri: Option<String>,
    dipasang: Option<String>,
    /// tanggal di zona cabang; None = masih terpasang
    dilepas: Option<String>,
    nasib: Option<String>,
    pindah_ke: Option<i64>,
    tujuan: Option<String>,
    aset_id: i64,
    pub aset: String,
    pub cabang: String,
    pub catatan: Option<String>,
    total: i64,
}

impl Baris {
    pub fn judul(&self) -> String {
        judul(&self.jenis, &self.nama, self.kapasitas)
    }
    pub fn jenis(&self) -> &'static str {
        label(&JENIS, &self.jenis)
    }
    pub fn terpasang(&self) -> bool {
        self.dilepas.is_none()
    }
    pub fn belum_dicatat(&self) -> bool {
        !self.terpasang() && self.nasib.is_none()
    }
    pub fn keadaan(&self) -> String {
        match (self.nasib.as_deref(), &self.tujuan) {
            (None, _) => "Belum dicatat".into(),
            (Some("dipindah"), _) if self.pindah_ke == Some(self.aset_id) => "Dipasang lagi di sini".into(),
            (Some("dipindah"), Some(t)) => format!("Dipasang di {t}"),
            (Some(n), _) => label(&NASIB, n).into(),
        }
    }
    /// "Dipasang 24 Des 2026", "Dilepas 24 Des 2026", atau kosong jika sudah ada sejak pertama dicatat
    pub fn kapan(&self) -> String {
        match (&self.dilepas, &self.dipasang) {
            (Some(t), _) => format!("Dilepas {}", tanggal(t)),
            (None, Some(t)) => format!("Dipasang {}", tanggal(t)),
            _ => String::new(),
        }
    }
    fn tgl(&self) -> String {
        self.dilepas.as_deref().map(tanggal).unwrap_or_default()
    }
}

macro_rules! kolom {
    () => {
        "SELECT k.id, k.jenis, k.nama, k.kapasitas, k.nomor_seri, k.dipasang, date(k.dilepas_at, c.utc_offset_menit || ' minutes') AS dilepas,
                k.nasib, k.pindah_ke, t.nama AS tujuan, k.aset_id, a.nama AS aset, c.nama AS cabang, k.catatan, count(*) OVER () AS total
         FROM komponen k JOIN aset a ON a.id = k.aset_id JOIN cabang c ON c.id = a.cabang_id LEFT JOIN aset t ON t.id = k.pindah_ke "
    };
}

/// Semua komponen satu aset: yang terpasang (motherboard dulu), lalu yang pernah terpasang (terbaru dulu).
pub async fn di_aset(db: &SqlitePool, sesi: &Sesi, aset_id: i64) -> sqlx::Result<Vec<Baris>> {
    let mut baris: Vec<Baris> = sqlx::query_as(concat!(
        kolom!(),
        "WHERE k.aset_id = ? ORDER BY k.dilepas_at IS NOT NULL, k.dilepas_at DESC,
                instr('motherboard cpu ram disk gpu psu lainnya', k.jenis), k.nama COLLATE NOCASE, k.id LIMIT 100"
    ))
    .bind(aset_id)
    .fetch_all(db)
    .await?;
    if sesi.viewer() {
        baris.iter_mut().for_each(|b| b.catatan = None); // teks bebas, seperti catatan aset
    }
    Ok(baris)
}

/// Yang sudah dilepas dan belum dicatat ke mana, untuk beranda.
pub async fn belum_dicatat(db: &SqlitePool, klien: Option<i64>) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM komponen k JOIN aset a ON a.id = k.aset_id
         WHERE k.dilepas_at IS NOT NULL AND k.nasib IS NULL AND (?1 IS NULL OR a.klien_id = ?1)",
    )
    .bind(klien)
    .fetch_one(db)
    .await
}

/// Yang hilang dari laporan agent sebelum `sebelum` dan belum dicatat ke mana: (aset, komponen, judul), untuk notifikasi (FR-24).
pub async fn tidak_terbaca(db: &SqlitePool, sebelum: i64) -> sqlx::Result<Vec<(i64, i64, String)>> {
    let rows: Vec<(i64, i64, String, String, Option<i64>)> = sqlx::query_as(
        "SELECT aset_id, id, jenis, nama, kapasitas FROM komponen WHERE otomatis = 1 AND nasib IS NULL AND unixepoch(dilepas_at) <= ?",
    )
    .bind(sebelum)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(aset, id, jenis, nama, kapasitas)| (aset, id, judul(&jenis, &nama, kapasitas))).collect())
}

#[derive(Deserialize, Default)]
pub struct Filter {
    q: Option<String>,
    klien: Option<String>,
    cabang: Option<String>,
    jenis: Option<String>,
    nasib: Option<String>,
    hal: Option<String>,
    tersimpan: Option<String>,
}

/// Tanpa pilihan keadaan: yang belum dicatat dan yang disimpan, karena hanya itu yang masih perlu diurus atau bisa dipakai.
async fn cari(db: &SqlitePool, sesi: &Sesi, f: &Filter, lewati: i64) -> sqlx::Result<Vec<Baris>> {
    sqlx::query_as(concat!(
        kolom!(),
        "WHERE k.dilepas_at IS NOT NULL
           AND (?1 IS NULL OR a.cabang_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR a.klien_id = ?2)
           AND (?3 IS NULL OR a.cabang_id = ?3)
           AND (?4 IS NULL OR k.jenis = ?4)
           AND CASE WHEN ?5 IS NULL THEN coalesce(k.nasib, 'disimpan') = 'disimpan' WHEN ?5 = 'semua' THEN 1 ELSE coalesce(k.nasib, 'belum') = ?5 END
           AND (?6 IS NULL OR k.nama LIKE ?6 ESCAPE '\\' OR k.nomor_seri LIKE ?6 ESCAPE '\\' OR a.nama LIKE ?6 ESCAPE '\\')
         ORDER BY k.nasib IS NOT NULL, k.dilepas_at DESC, k.id DESC LIMIT ?7 OFFSET ?8"
    ))
    .bind(sesi.filter_cabang())
    .bind(angka(&f.klien))
    .bind(angka(&f.cabang))
    .bind(isi(&f.jenis))
    .bind(isi(&f.nasib))
    .bind(isi(&f.q).map(|q| format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))))
    .bind(PER_HALAMAN as i64)
    .bind(lewati)
    .fetch_all(db)
    .await
}

#[derive(Template)]
#[template(path = "sparepart.html")]
struct HalamanDaftar {
    menu: &'static str,
    sesi: Sesi,
    q: String,
    klien_dipilih: i64,
    cabang_dipilih: i64,
    jenis: Vec<Opsi>,
    nasib: Vec<Opsi>,
    jumlah_filter: usize,
    grup: Vec<Grup>,
    baris: Vec<Baris>,
    total: i64,
    dari: i64,
    sampai: i64,
    hal: i64,
    query: String,
    pesan: Option<&'static str>,
}

/// Pesan setelah `?tersimpan=`, juga dipakai detail aset
pub fn pesan(kode: &str) -> &'static str {
    if kode == "komponen-hapus" { "Catatan komponen dihapus" } else { "Komponen disimpan" }
}

/// Kembali ke aset selama masih terpasang di sana, selain itu ke daftar sparepart.
fn ke_tempat(aset: Option<i64>, kode: &str) -> Response {
    let halaman = aset.map_or("/sparepart".into(), |a| format!("/aset/{a}"));
    Redirect::to(&format!("{halaman}?tersimpan={kode}")).into_response()
}

/// GET /sparepart
pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    let hal = angka(&f.hal).unwrap_or(1).clamp(1, 100_000);
    let dari = (hal - 1) * PER_HALAMAN as i64;
    let (grup, baris) = match tokio::try_join!(pilihan_cabang(&db, &sesi, false, None, 0), cari(&db, &sesi, &f, dari)) {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let h = HalamanDaftar {
        menu: "sparepart",
        sesi,
        q: isi(&f.q).unwrap_or_default().to_owned(),
        klien_dipilih: angka(&f.klien).unwrap_or(0),
        cabang_dipilih: angka(&f.cabang).unwrap_or(0),
        jenis: opsi(&JENIS, isi(&f.jenis).unwrap_or_default()),
        nasib: opsi(&NASIB_FILTER, isi(&f.nasib).unwrap_or_default()),
        jumlah_filter: [&f.klien, &f.cabang, &f.jenis, &f.nasib].iter().filter(|v| isi(v).is_some()).count(),
        grup,
        total: baris.first().map_or(0, |b| b.total),
        dari,
        sampai: dari + baris.len() as i64,
        baris,
        hal,
        query: query(&[("q", &f.q), ("klien", &f.klien), ("cabang", &f.cabang), ("jenis", &f.jenis), ("nasib", &f.nasib)]),
        pesan: f.tersimpan.as_deref().map(pesan),
    };
    halaman(StatusCode::OK, h)
}

// ---------- Tambah, ubah, lepas ----------

/// Isi form. Jenis, nama, nomor seri, dan tanggal pasang hanya dipakai untuk komponen yang dicatat manual.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Data {
    csrf: String,
    /// id aset, hanya saat menambah
    aset: String,
    jenis: String,
    nama: String,
    nomor_seri: String,
    dipasang: String,
    /// "terpasang" atau kode NASIB
    keadaan: String,
    pindah_ke: String,
    catatan: String,
    versi: i64,
}

struct Identitas {
    nama: String,
    seri: Option<String>,
    dipasang: Option<String>,
}

fn terisi(s: &str) -> Option<String> {
    Some(s.trim().to_owned()).filter(|s| !s.is_empty())
}

async fn periksa(tx: &mut SqliteConnection, d: &Data) -> Result<Identitas, Gagal> {
    let i = Identitas { nama: d.nama.trim().to_owned(), seri: terisi(&d.nomor_seri).map(|s| s.to_uppercase()), dipasang: terisi(&d.dipasang) };
    if label(&JENIS, &d.jenis).is_empty() {
        return Err(Gagal::Isian("jenis", "Pilih jenis komponen"));
    }
    if !(1..=100).contains(&panjang(&i.nama)) {
        return Err(Gagal::Isian("nama", "Nama wajib diisi, maksimal 100 karakter"));
    }
    if i.seri.as_deref().is_some_and(|s| panjang(s) > 100) {
        return Err(Gagal::Isian("nomor_seri", "Nomor seri maksimal 100 karakter"));
    }
    let (sah, lewat): (bool, bool) = sqlx::query_as("SELECT ?1 IS NULL OR ?1 IS date(?1), coalesce(?1 > date('now', '+9 hours'), 0)")
        .bind(&i.dipasang)
        .fetch_one(&mut *tx)
        .await?;
    if !sah || lewat {
        return Err(Gagal::Isian("dipasang", if sah { "Tanggal dipasang tidak boleh lewat dari hari ini" } else { "Tanggal dipasang tidak valid" }));
    }
    Ok(i)
}

fn catatan(d: &Data) -> Result<Option<String>, Gagal> {
    let c = terisi(&d.catatan);
    if c.as_deref().is_some_and(|c| panjang(c) > 500) { Err(Gagal::Isian("catatan", "Catatan maksimal 500 karakter")) } else { Ok(c) }
}

/// Aset untuk form tambah.
#[derive(sqlx::FromRow)]
struct Aset {
    id: i64,
    nama: String,
    cabang_id: i64,
    cabang: String,
    klien_id: i64,
    ada_agent: bool,
    hari_ini: String,
}

async fn aset(tx: &mut SqliteConnection, pelaku: &Sesi, id: i64) -> Result<Aset, Gagal> {
    let a: Option<Aset> = sqlx::query_as(
        "SELECT a.id, a.nama, a.cabang_id, c.nama AS cabang, a.klien_id, date('now', c.utc_offset_menit || ' minutes') AS hari_ini,
                EXISTS (SELECT 1 FROM agent g WHERE g.aset_id = a.id AND g.aktif = 1) AS ada_agent
         FROM aset a JOIN cabang c ON c.id = a.cabang_id WHERE a.id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    a.filter(|a| pelaku.boleh_cabang(a.cabang_id)).ok_or(Gagal::TidakAda)
}

#[derive(sqlx::FromRow)]
struct Komponen {
    aset_id: i64,
    jenis: String,
    nama: String,
    kapasitas: Option<i64>,
    nomor_seri: Option<String>,
    otomatis: bool,
    dipasang: Option<String>,
    dilepas: Option<String>,
    nasib: Option<String>,
    pindah_ke: Option<i64>,
    catatan: Option<String>,
    versi: i64,
}

impl Komponen {
    fn judul(&self) -> String {
        judul(&self.jenis, &self.nama, self.kapasitas)
    }
}

async fn komponen(tx: &mut SqliteConnection, pelaku: &Sesi, id: i64) -> Result<(Komponen, Aset), Gagal> {
    let k: Option<Komponen> = sqlx::query_as(
        "SELECT k.aset_id, k.jenis, k.nama, k.kapasitas, k.nomor_seri, k.otomatis = 1 AS otomatis, k.dipasang, k.nasib, k.pindah_ke, k.catatan,
                date(k.dilepas_at, c.utc_offset_menit || ' minutes') AS dilepas, k.versi
         FROM komponen k JOIN aset a ON a.id = k.aset_id JOIN cabang c ON c.id = a.cabang_id WHERE k.id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let k = k.ok_or(Gagal::TidakAda)?;
    let a = aset(tx, pelaku, k.aset_id).await?;
    Ok((k, a))
}

async fn catat(tx: &mut SqliteConnection, pelaku: &Sesi, aksi: &str, a: &Aset, detail: Map<String, serde_json::Value>) -> sqlx::Result<()> {
    let audit = Audit {
        pengguna_id: Some(pelaku.pengguna_id),
        aksi,
        objek_tipe: Some("aset"),
        objek_id: Some(a.id),
        klien_id: Some(a.klien_id),
        detail: Some(detail.into()),
        ip: pelaku.ip.as_deref(),
    };
    audit::catat(&mut *tx, audit).await
}

/// Komponen yang tidak terbaca agent (PSU, casing), atau di perangkat tanpa agent.
async fn tambah_komponen(db: &SqlitePool, pelaku: &Sesi, d: &Data) -> Result<i64, Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let a = aset(&mut tx, pelaku, d.aset.parse().unwrap_or(0)).await?;
    let i = periksa(&mut tx, d).await?;
    let catatan = catatan(d)?;
    sqlx::query("INSERT INTO komponen (aset_id, jenis, nama, nomor_seri, otomatis, dipasang, catatan) VALUES (?, ?, ?, ?, 0, ?, ?)")
        .bind(a.id)
        .bind(&d.jenis)
        .bind(&i.nama)
        .bind(&i.seri)
        .bind(&i.dipasang)
        .bind(&catatan)
        .execute(&mut *tx)
        .await?;
    let detail = Map::from_iter([("komponen".into(), json!(judul(&d.jenis, &i.nama, None))), ("nomor_seri".into(), json!(i.seri))]);
    catat(&mut tx, pelaku, "komponen.buat", &a, detail).await?;
    tx.commit().await?;
    Ok(a.id)
}

/// Ubah catatan komponen, lepas, atau isi ke mana perginya (BR-26). Mengembalikan id aset jika masih terpasang.
async fn ubah_komponen(db: &SqlitePool, pelaku: &Sesi, id: i64, d: &Data) -> Result<Option<i64>, Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (k, a) = komponen(&mut tx, pelaku, id).await?;
    if k.versi != d.versi {
        return Err(Gagal::Isian("umum", DIUBAH_ORANG_LAIN));
    }
    let i = if k.otomatis {
        Identitas { nama: k.nama.clone(), seri: k.nomor_seri.clone(), dipasang: k.dipasang.clone() }
    } else {
        periksa(&mut tx, d).await?
    };
    let jenis = if k.otomatis { &k.jenis } else { &d.jenis };
    let catatan = catatan(d)?;

    // yang dipantau agent hanya bisa dilepas dan dipasang dengan benar-benar mencabut dan memasangnya
    let ikut_agent = k.otomatis && a.ada_agent;
    let nasib = match d.keadaan.as_str() {
        _ if ikut_agent && k.dilepas.is_none() => None,
        "terpasang" if !ikut_agent => None,
        n if !label(&NASIB, n).is_empty() => Some(n),
        _ => return Err(Gagal::Isian("keadaan", "Pilih keadaan komponen ini")),
    };
    let tujuan = if nasib == Some("dipindah") {
        let salah = Gagal::Isian("pindah_ke", "Pilih aset tempat komponen ini dipasang");
        let t = match d.pindah_ke.parse() {
            // RAM tanpa nomor seri yang dipasang lagi di PC yang sama tidak dikenali agent, jadi asetnya sendiri boleh dipilih
            Ok(t) if t != a.id || ikut_agent => aset(&mut tx, pelaku, t).await,
            _ => return Err(salah),
        };
        match t {
            Ok(t) if t.klien_id == a.klien_id => Some(t),
            Ok(_) | Err(Gagal::TidakAda) => return Err(salah),
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    let pindah_ke = tujuan.as_ref().map(|t| t.id);

    sqlx::query(
        "UPDATE komponen SET jenis = ?2, nama = ?3, nomor_seri = ?4, dipasang = ?5, catatan = ?6, nasib = ?7, pindah_ke = ?8, versi = versi + 1,
                dilepas_at = iif(?9, NULL, coalesce(dilepas_at, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))) WHERE id = ?1",
    )
    .bind(id)
    .bind(jenis)
    .bind(&i.nama)
    .bind(&i.seri)
    .bind(&i.dipasang)
    .bind(&catatan)
    .bind(nasib)
    .bind(pindah_ke)
    .bind(nasib.is_none())
    .execute(&mut *tx)
    .await?;
    if pindah_ke != k.pindah_ke {
        // tujuannya dikoreksi: catatan yang dibuat di tujuan lama ditarik, kecuali agent di sana sudah membacanya
        sqlx::query("DELETE FROM komponen WHERE asal_id = ? AND otomatis = 0 AND dilepas_at IS NULL").bind(id).execute(&mut *tx).await?;
        // di PC ber-agent, RAM dan disk tercatat sendiri begitu terbaca
        if let Some(t) = tujuan.as_ref().filter(|t| !t.ada_agent || !DARI_AGENT.contains(&jenis.as_str())) {
            sqlx::query(
                "INSERT INTO komponen (aset_id, jenis, nama, kapasitas, nomor_seri, otomatis, dipasang, asal_id) VALUES (?, ?, ?, ?, ?, 0, ?, ?)",
            )
            .bind(t.id)
            .bind(jenis)
            .bind(&i.nama)
            .bind(k.kapasitas)
            .bind(&i.seri)
            .bind(&t.hari_ini)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }

    let mut detail = Map::from_iter([("komponen".into(), json!(k.judul()))]);
    beda(&mut detail, "jenis", &k.jenis, jenis);
    beda(&mut detail, "nama", &k.nama, &i.nama);
    beda(&mut detail, "nomor_seri", &k.nomor_seri, &i.seri);
    beda(&mut detail, "dipasang", &k.dipasang, &i.dipasang);
    beda(&mut detail, "catatan", &k.catatan, &catatan);
    let keadaan = |terpasang: bool, nasib: Option<&str>| if terpasang { "terpasang" } else { nasib.unwrap_or("belum dicatat") }.to_owned();
    beda(&mut detail, "keadaan", keadaan(k.dilepas.is_none(), k.nasib.as_deref()), keadaan(nasib.is_none(), nasib));
    if let Some(t) = tujuan.filter(|t| Some(t.id) != k.pindah_ke) {
        detail.insert("dipasang_di".into(), json!(t.nama));
    }
    if detail.len() > 1 {
        catat(&mut tx, pelaku, "komponen.ubah", &a, detail).await?;
    }
    tx.commit().await?;
    Ok(nasib.is_none().then_some(a.id))
}

/// Untuk yang salah catat. Pengecekan Superadmin di handler. Mengembalikan id aset jika masih terpasang.
async fn hapus_komponen(db: &SqlitePool, pelaku: &Sesi, id: i64) -> Result<Option<i64>, Gagal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (k, a) = komponen(&mut tx, pelaku, id).await?;
    sqlx::query("DELETE FROM komponen WHERE id = ?").bind(id).execute(&mut *tx).await?;
    let detail = Map::from_iter([("komponen".into(), json!(k.judul())), ("nomor_seri".into(), json!(k.nomor_seri))]);
    catat(&mut tx, pelaku, "komponen.hapus", &a, detail).await?;
    tx.commit().await?;
    Ok(k.dilepas.is_none().then_some(a.id))
}

/// Aset lain di klien yang sama, per cabang: (nama cabang, [(id, nama, terpilih)])
type Tujuan = Vec<(String, Vec<(i64, String, bool)>)>;

#[derive(Template)]
#[template(path = "komponen-form.html")]
struct HalamanForm {
    menu: &'static str,
    sesi: Sesi,
    id: Option<i64>,
    /// None saat menambah
    k: Option<Komponen>,
    a: Aset,
    jenis: Vec<Opsi>,
    /// pilihan keadaan; kosong = mengikuti agent
    keadaan: Vec<Opsi>,
    tujuan: Tujuan,
    d: Data,
    err_kolom: &'static str,
    err_pesan: &'static str,
}

impl HalamanForm {
    fn judul(&self) -> String {
        self.k.as_ref().map_or("Tambah komponen".into(), Komponen::judul)
    }
    /// identitasnya dari agent, jadi tidak diketik
    fn otomatis(&self) -> bool {
        self.k.as_ref().is_some_and(|k| k.otomatis)
    }
    fn terpasang(&self) -> bool {
        self.k.as_ref().is_none_or(|k| k.dilepas.is_none())
    }
    fn kembali(&self) -> String {
        if self.terpasang() { format!("/aset/{}", self.a.id) } else { "/sparepart".into() }
    }
    fn label_jenis(&self) -> &'static str {
        self.k.as_ref().map_or("", |k| label(&JENIS, &k.jenis))
    }
    fn tanggal(&self, iso: &str) -> String {
        tanggal(iso)
    }
    fn bisa_dihapus(&self) -> bool {
        // yang masih dibaca agent akan tercatat lagi semenit kemudian
        self.id.is_some() && self.sesi.peran == "superadmin" && !(self.otomatis() && self.terpasang() && self.a.ada_agent)
    }
}

async fn muat_form(db: &SqlitePool, sesi: &Sesi, id: Option<i64>, aset_id: i64) -> Result<(Option<Komponen>, Aset, Vec<(i64, String, String)>), Gagal> {
    let mut c = db.acquire().await?;
    let (k, a) = match id {
        Some(id) => komponen(&mut c, sesi, id).await.map(|(k, a)| (Some(k), a))?,
        None => (None, aset(&mut c, sesi, aset_id).await?),
    };
    // ponytail: satu <select> per klien; ganti ke pencarian jika asetnya sampai ribuan
    let lain = sqlx::query_as(
        "SELECT a.id, a.nama, c.nama FROM aset a JOIN cabang c ON c.id = a.cabang_id
         WHERE a.klien_id = ?1 AND (a.id <> ?2 OR ?5) AND (a.status <> 'dipensiunkan' OR a.id IS ?3)
           AND (?4 IS NULL OR a.cabang_id IN (SELECT value FROM json_each(?4)))
         ORDER BY c.nama COLLATE NOCASE, a.nama COLLATE NOCASE",
    )
    .bind(a.klien_id)
    .bind(a.id)
    .bind(k.as_ref().and_then(|k| k.pindah_ke))
    .bind(sesi.filter_cabang())
    .bind(a.ada_agent && k.as_ref().is_some_and(|k| k.otomatis))
    .fetch_all(&mut *c)
    .await?;
    Ok((k, a, lain))
}

/// `d` None = isi form dari database.
async fn tampil_form(db: &SqlitePool, sesi: Sesi, id: Option<i64>, aset_id: i64, d: Option<Data>, err: (&'static str, &'static str)) -> Response {
    let (k, a, lain) = match muat_form(db, &sesi, id, aset_id).await {
        Ok(x) => x,
        Err(Gagal::Db(e)) => return gagal_server(e),
        Err(_) => return tak_ada(),
    };
    let d = d.unwrap_or_else(|| {
        let Some(k) = &k else { return Data { jenis: "psu".into(), ..Default::default() } };
        Data {
            jenis: k.jenis.clone(),
            nama: k.nama.clone(),
            nomor_seri: k.nomor_seri.clone().unwrap_or_default(),
            dipasang: k.dipasang.clone().unwrap_or_default(),
            keadaan: if k.dilepas.is_none() { "terpasang".into() } else { k.nasib.clone().unwrap_or_default() },
            pindah_ke: k.pindah_ke.map(|p| p.to_string()).unwrap_or_default(),
            catatan: k.catatan.clone().unwrap_or_default(),
            versi: k.versi,
            ..Default::default()
        }
    });
    let ikut_agent = k.as_ref().is_some_and(|k| k.otomatis) && a.ada_agent;
    let mut keadaan = Vec::new();
    if let Some(k) = &k {
        if !ikut_agent {
            keadaan.extend(opsi(&[("terpasang", "Terpasang")], &d.keadaan));
        }
        if !ikut_agent || k.dilepas.is_some() {
            keadaan.extend(opsi(&NASIB, &d.keadaan));
        }
    }
    let mut tujuan: Tujuan = Vec::new();
    for (id, nama, cabang) in lain {
        if tujuan.last().is_none_or(|t| t.0 != cabang) {
            tujuan.push((cabang, Vec::new()));
        }
        let terpilih = d.pindah_ke == id.to_string();
        tujuan.last_mut().expect("baru saja ditambah").1.push((id, nama, terpilih));
    }
    let status = if err.0.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    let menu = if k.as_ref().is_some_and(|k| k.dilepas.is_some()) { "sparepart" } else { "aset" };
    let jenis = opsi(&JENIS, &d.jenis);
    halaman(status, HalamanForm { menu, sesi, id, k, a, jenis, keadaan, tujuan, d, err_kolom: err.0, err_pesan: err.1 })
}

#[derive(Deserialize)]
pub struct QueryBaru {
    aset: Option<String>,
}

/// GET /komponen/baru?aset=12
pub async fn form_baru(State(db): State<SqlitePool>, sesi: Sesi, Query(q): Query<QueryBaru>) -> Response {
    tampil_form(&db, sesi, None, angka(&q.aset).unwrap_or(0), None, ("", "")).await
}

pub async fn tambah(State(db): State<SqlitePool>, sesi: Sesi, Form(d): Form<Data>) -> Response {
    if let Err(r) = sesi.cek_csrf(&d.csrf) {
        return r;
    }
    match tambah_komponen(&db, &sesi, &d).await {
        Ok(aset) => ke_tempat(Some(aset), "komponen"),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(&db, sesi, None, d.aset.parse().unwrap_or(0), Some(d), (kolom, pesan)).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// GET /komponen/{id}
pub async fn form_ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi) -> Response {
    let Ok(id) = id_url(&id) else { return tak_ada() };
    tampil_form(&db, sesi, Some(id), 0, None, ("", "")).await
}

pub async fn ubah(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(d): Form<Data>) -> Response {
    if let Err(r) = sesi.cek_csrf(&d.csrf) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match ubah_komponen(&db, &sesi, id, &d).await {
        Ok(aset) => ke_tempat(aset, "komponen"),
        Err(Gagal::Isian(kolom, pesan)) => tampil_form(&db, sesi, Some(id), 0, Some(d), (kolom, pesan)).await,
        Err(Gagal::TidakAda) => tak_ada(),
        Err(Gagal::Db(e)) => gagal_server(e),
    }
}

/// POST /komponen/{id}/hapus
pub async fn hapus(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    if let Err(r) = sesi.wajib_superadmin().and_then(|_| sesi.cek_csrf(&f.csrf)) {
        return r;
    }
    let Ok(id) = id_url(&id) else { return tak_ada() };
    match hapus_komponen(&db, &sesi, id).await {
        Ok(aset) => ke_tempat(aset, "komponen-hapus"),
        Err(Gagal::Db(e)) => gagal_server(e),
        Err(_) => tak_ada(),
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::{
        self,
        tes::{Uji, data, siapkan},
    };
    use pantauit_shared::{Disk, JenisDisk, Kesehatan, Ram};

    /// 25 Des 2026, 10:00 WIB
    const KINI: i64 = 1_798_167_600;
    const JAM: i64 = 3600;

    async fn pc(u: &Uji, nama: &str, cabang: i64, agent: bool) -> i64 {
        let id = aset::simpan(&u.db, &u.admin, None, &aset::Data { jenis: "pc".into(), ..data(nama, cabang) }).await.unwrap();
        if agent {
            sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, status_koneksi) VALUES (?1, ?1, 1, 'x', 'Windows', '1', 'online')")
                .bind(id)
                .execute(&u.db)
                .await
                .unwrap();
        }
        id
    }

    fn ram(gb: i64, nama: &str, seri: &str) -> Ram {
        let isi = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        Ram { kapasitas_mb: gb * 1024, kecepatan_mhz: None, nama: isi(nama), nomor_seri: isi(seri) }
    }

    fn disk(model: &str, gb: i64, seri: &str) -> Disk {
        let nomor_seri = (!seri.is_empty()).then(|| seri.to_owned());
        Disk { model: model.into(), jenis: JenisDisk::Ssd, kesehatan: Kesehatan::Sehat, suhu_c: None, aus_persen: None, total_gb: Some(gb), nomor_seri }
    }

    fn laporan(ram: Vec<Ram>, disk: Vec<Disk>, gpu: &[&str]) -> Laporan {
        let mut l: Laporan = serde_json::from_value(json!({ "hostname": "x", "os": "Windows 11 Pro 24H2", "versi_agent": "1.4.2" })).unwrap();
        l.spek = Some(Spek { motherboard: Some("ASRock B450M Pro4".into()), ram, gpu: gpu.iter().map(|g| (*g).into()).collect(), ..Default::default() });
        l.disk = disk;
        l
    }

    async fn kirim(u: &Uji, aset: i64, l: &Laporan, kini: i64) {
        assert_eq!(l.periksa(), Ok(()));
        let mut tx = u.db.begin_with("BEGIN IMMEDIATE").await.unwrap();
        samakan(&mut tx, aset, l, None, kini).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Selain motherboard: "Kingston A, 8 GB #SN1 | Dilepas 25 Des 2026 | Belum dicatat"
    async fn tercatat(u: &Uji, aset: i64) -> Vec<String> {
        let baris = di_aset(&u.db, &u.admin, aset).await.unwrap();
        let teks = |b: &Baris| {
            let seri = b.nomor_seri.as_ref().map(|s| format!(" #{s}")).unwrap_or_default();
            let keadaan = if b.terpasang() { String::new() } else { b.keadaan() };
            [b.judul() + &seri, b.kapan(), keadaan].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" | ")
        };
        baris.iter().filter(|b| b.jenis != "motherboard").map(teks).collect()
    }

    #[tokio::test]
    async fn ram_ditambah_dan_diganti() {
        let u = siapkan().await;
        let a = pc(&u, "PC-01", u.medan, true).await;
        // AC-21.1: laporan pertama hanya mencatat isinya. Agent lama: tanpa nama dan nomor seri.
        kirim(&u, a, &laporan(vec![ram(8, "", "")], vec![], &[]), KINI).await;
        assert_eq!(tercatat(&u, a).await, ["RAM 8 GB"]);
        // agent diperbarui: melengkapi, bukan penggantian
        kirim(&u, a, &laporan(vec![ram(8, "Kingston A", "sn-1")], vec![disk("Samsung", 500, "D1")], &[]), KINI).await;
        assert_eq!(tercatat(&u, a).await, ["Kingston A, 8 GB #SN-1", "Samsung, 500 GB #D1"]);
        // agent lama lagi, atau nomor serinya sedang tidak terbaca
        kirim(&u, a, &laporan(vec![ram(8, "", "")], vec![disk("Samsung", 500, "")], &[]), KINI).await;
        assert_eq!(tercatat(&u, a).await, ["Kingston A, 8 GB #SN-1", "Samsung, 500 GB #D1"]);
        // AC-21.2: ditambah satu keping
        let dua = laporan(vec![ram(8, "Kingston A", "SN-1"), ram(8, "Kingston A", "SN-2")], vec![disk("Samsung", 500, "D1")], &[]);
        kirim(&u, a, &dua, KINI).await;
        assert_eq!(tercatat(&u, a).await, ["Kingston A, 8 GB #SN-1", "Kingston A, 8 GB #SN-2 | Dipasang 25 Des 2026", "Samsung, 500 GB #D1"]);
        // AC-21.3: diganti yang lebih besar, yang lama masuk sparepart
        let ganti = laporan(vec![ram(16, "Corsair", "SN-3"), ram(8, "Kingston A", "SN-2")], vec![disk("Samsung", 500, "D1")], &[]);
        kirim(&u, a, &ganti, KINI).await;
        let t = tercatat(&u, a).await;
        assert_eq!((t.len(), t[3].as_str()), (4, "Kingston A, 8 GB #SN-1 | Dilepas 25 Des 2026 | Belum dicatat"));
        assert_eq!(belum_dicatat(&u.db, None).await.unwrap(), 1);
        let audit: String = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'agent.komponen' ORDER BY id DESC LIMIT 1").fetch_one(&u.db).await.unwrap();
        assert_eq!(audit, r#"{"dilepas":"Kingston A, 8 GB","dipasang":"Corsair, 16 GB"}"#);
        // AC-21.4: kembali dalam 24 jam = tidak pernah dilepas
        let tiga = laporan(vec![ram(16, "Corsair", "SN-3"), ram(8, "Kingston A", "SN-2"), ram(8, "Kingston A", "SN-1")], vec![disk("Samsung", 500, "D1")], &[]);
        kirim(&u, a, &tiga, KINI + 23 * JAM).await;
        assert_eq!(belum_dicatat(&u.db, None).await.unwrap(), 0);
        // lebih dari itu: pelepasannya tetap jadi riwayat
        kirim(&u, a, &ganti, KINI + 30 * JAM).await;
        kirim(&u, a, &tiga, KINI + 60 * JAM).await;
        let t = tercatat(&u, a).await;
        assert!(t.contains(&"Kingston A, 8 GB #SN-1 | Dipasang 27 Des 2026".into()), "{t:?}");
        assert!(t.contains(&"Kingston A, 8 GB #SN-1 | Dilepas 26 Des 2026 | Dipasang lagi di sini".into()), "{t:?}");
        // laporan yang sama tidak mengubah apa pun
        let sebelum: i64 = sqlx::query_scalar("SELECT sum(versi) FROM komponen").fetch_one(&u.db).await.unwrap();
        kirim(&u, a, &tiga, KINI + 61 * JAM).await;
        assert_eq!(sqlx::query_scalar::<_, i64>("SELECT sum(versi) FROM komponen").fetch_one(&u.db).await.unwrap(), sebelum);
    }

    #[tokio::test]
    async fn pindah_antar_pc() {
        let u = siapkan().await;
        let (a, b) = (pc(&u, "PC-01", u.medan, true).await, pc(&u, "PC-02", u.binjai, true).await);
        let luar = pc(&u, "PC-LUAR", u.denpasar, true).await;
        let isi = |seri: &[&str]| laporan(vec![ram(4, "", "")], seri.iter().map(|s| disk("WD", 1000, s)).collect(), &[]);
        kirim(&u, a, &isi(&["D1", "D2", "D3"]), KINI).await;
        kirim(&u, b, &isi(&["E1"]), KINI).await;
        kirim(&u, luar, &isi(&["F1"]), KINI).await;
        // AC-21.5: dilepas dulu, lalu muncul di PC lain
        kirim(&u, a, &isi(&["D2", "D3"]), KINI).await;
        kirim(&u, b, &isi(&["E1", "D1"]), KINI + 48 * JAM).await;
        assert!(tercatat(&u, a).await.contains(&"WD, 1000 GB #D1 | Dilepas 25 Des 2026 | Dipasang di PC-02".into()));
        // klien lain tidak ikut dihubungkan, supaya nama asetnya tidak bocor
        kirim(&u, a, &isi(&["D3"]), KINI).await;
        kirim(&u, luar, &isi(&["F1", "D2"]), KINI).await;
        assert!(tercatat(&u, a).await.contains(&"WD, 1000 GB #D2 | Dilepas 25 Des 2026 | Belum dicatat".into()));
        // PC asal sedang mati: PC tujuan melapor lebih dulu
        sqlx::query("UPDATE agent SET status_koneksi = 'offline' WHERE aset_id = ?").bind(a).execute(&u.db).await.unwrap();
        kirim(&u, b, &isi(&["E1", "D1", "D3"]), KINI).await;
        let t = tercatat(&u, a).await;
        assert!(t.contains(&"WD, 1000 GB #D3 | Dilepas 25 Des 2026 | Dipasang di PC-02".into()), "{t:?}");

        // EC-36: nomor seri yang ternyata sama di dua PC tidak membuat catatannya bolak-balik
        let jumlah = async || sqlx::query_scalar::<_, i64>("SELECT count(*) FROM komponen").fetch_one(&u.db).await.unwrap();
        sqlx::query("UPDATE agent SET status_koneksi = 'online' WHERE aset_id = ?").bind(a).execute(&u.db).await.unwrap();
        let sebelum = jumlah().await;
        for _ in 0..3 {
            kirim(&u, a, &isi(&["D3"]), KINI).await;
            kirim(&u, b, &isi(&["E1", "D1", "D3"]), KINI).await;
        }
        assert_eq!(jumlah().await, sebelum);
        assert!(tercatat(&u, a).await.contains(&"WD, 1000 GB #D3".into()) && tercatat(&u, b).await.iter().any(|t| t.starts_with("WD, 1000 GB #D3 | Dipasang")));
    }

    #[tokio::test]
    async fn yang_tidak_dianggap_dilepas() {
        let u = siapkan().await;
        let a = pc(&u, "PC-01", u.medan, true).await;
        const IGPU: &str = "AMD Radeon(TM) Graphics";
        let awal = laporan(vec![ram(8, "K", "S1")], vec![disk("Samsung", 500, "D1")], &[IGPU]);
        kirim(&u, a, &awal, KINI).await;
        // AC-21.7: disk USB dicolok lalu dicabut
        kirim(&u, a, &laporan(vec![ram(8, "K", "S1")], vec![disk("Samsung", 500, "D1"), disk("WD Elements", 1000, "")], &[IGPU]), KINI).await;
        kirim(&u, a, &awal, KINI).await;
        assert_eq!(tercatat(&u, a).await, ["K, 8 GB #S1", "Samsung, 500 GB #D1"]);
        // AC-21.6: bacaan yang kosong bukan pelepasan; begitu juga laporan tanpa spek
        kirim(&u, a, &laporan(vec![], vec![], &[]), KINI).await;
        kirim(&u, a, &Laporan { spek: None, ..laporan(vec![], vec![disk("Lain", 1, "X9")], &[]) }, KINI).await;
        assert_eq!(tercatat(&u, a).await, ["K, 8 GB #S1", "Samsung, 500 GB #D1"]);
        // VGA dipasang: grafis bawaan mati sendiri, tidak dianggap barang yang dilepas
        let vga = |nama: &str| laporan(vec![ram(8, "K", "S1")], vec![disk("Samsung", 500, "D1")], &[nama]);
        kirim(&u, a, &vga("Radeon RX 560 Series"), KINI).await;
        kirim(&u, a, &vga("Microsoft Basic Display Adapter"), KINI).await;
        kirim(&u, a, &vga("AMD Radeon(TM) RX 560"), KINI).await;
        let t = tercatat(&u, a).await;
        assert_eq!((t.len(), t[2].as_str()), (3, "AMD Radeon(TM) RX 560 | Dipasang 25 Des 2026"));
        kirim(&u, a, &awal, KINI).await;
        assert_eq!(tercatat(&u, a).await[2], "AMD Radeon(TM) RX 560 | Dilepas 25 Des 2026 | Belum dicatat");
        // RAM kembar: nomor serinya tidak dipakai
        let b = pc(&u, "PC-02", u.medan, true).await;
        kirim(&u, b, &laporan(vec![ram(8, "X", "11"), ram(8, "X", "12345678"), ram(8, "X", "12345678")], vec![], &[]), KINI).await;
        assert_eq!(tercatat(&u, b).await, ["X, 8 GB", "X, 8 GB", "X, 8 GB"]);
        // mesin virtual
        let v = pc(&u, "VM-01", u.medan, true).await;
        let mut l = awal;
        l.spek.as_mut().unwrap().model = Some("Virtual Machine".into());
        kirim(&u, v, &l, KINI).await;
        assert!(di_aset(&u.db, &u.admin, v).await.unwrap().is_empty());
        kirim(&u, v, &Laporan { os: "Android 14".into(), ..laporan(vec![ram(8, "", "")], vec![], &[]) }, KINI).await;
        assert!(di_aset(&u.db, &u.admin, v).await.unwrap().is_empty());
    }

    #[test]
    fn hanya_kartu_yang_bisa_dicopot() {
        for ya in ["NVIDIA GeForce GTX 1650", "Radeon RX 580 Series", "Radeon (TM) RX 480 Graphics", "AMD Radeon HD 6450", "AMD Radeon R7 200 Series", "Intel(R) Arc(TM) A380 Graphics", "NVIDIA Corporation TU117 [GeForce GTX 1650]", "NVIDIA Quadro P400"] {
            assert!(kartu_vga(ya), "{ya}");
        }
        for tidak in ["AMD Radeon(TM) Graphics", "Intel(R) UHD Graphics 630", "AMD Radeon(TM) RX Vega 11 Graphics", "AMD Radeon(TM) 780M", "Intel(R) Arc(TM) Graphics", "Intel(R) Iris(R) Xe Graphics", "ASPEED Graphics Family(WDDM)"] {
            assert!(!kartu_vga(tidak), "{tidak}");
        }
    }

    async fn id_di(u: &Uji, aset: i64) -> Vec<(i64, i64)> {
        sqlx::query_as("SELECT id, versi FROM komponen WHERE aset_id = ? ORDER BY id").bind(aset).fetch_all(&u.db).await.unwrap()
    }

    fn salah(r: Result<Option<i64>, Gagal>) -> &'static str {
        match r {
            Err(Gagal::Isian(kolom, _)) => kolom,
            Err(Gagal::TidakAda) => "tidak ada",
            x => panic!("{x:?}"),
        }
    }

    #[tokio::test]
    async fn dicatat_manual() {
        let u = siapkan().await;
        let (a, b, c) = (pc(&u, "PC-01", u.medan, false).await, pc(&u, "PC-02", u.medan, false).await, pc(&u, "PC-03", u.binjai, true).await);
        let luar = pc(&u, "PC-LUAR", u.denpasar, false).await;
        let d = Data { aset: a.to_string(), jenis: "psu".into(), nama: " Corsair CV550 ".into(), nomor_seri: "abc1".into(), ..Default::default() };
        assert_eq!(tambah_komponen(&u.db, &u.admin, &d).await.unwrap(), a);
        assert!(tambah_komponen(&u.db, &u.admin, &Data { nama: " ".into(), aset: a.to_string(), jenis: "psu".into(), ..Default::default() }).await.is_err());
        assert_eq!(tercatat(&u, a).await, ["Corsair CV550 #ABC1"]);
        let id = id_di(&u, a).await[0].0;
        let ubah = async |keadaan: &str, ke: i64| {
            let versi = sqlx::query_scalar("SELECT versi FROM komponen WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap();
            let d = Data { jenis: "psu".into(), nama: "Corsair CV550".into(), nomor_seri: "ABC1".into(), keadaan: keadaan.into(), pindah_ke: ke.to_string(), versi, ..Default::default() };
            ubah_komponen(&u.db, &u.admin, id, &d).await
        };
        // AC-21.8: dilepas manual, lalu dipasang di aset lain
        assert_eq!(ubah("disimpan", 0).await.unwrap(), None);
        assert!(tercatat(&u, a).await[0].ends_with("| Disimpan"));
        assert_eq!((salah(ubah("dipindah", 0).await), salah(ubah("dipindah", a).await), salah(ubah("dipindah", luar).await)), ("pindah_ke", "pindah_ke", "pindah_ke"));
        assert_eq!(salah(ubah("entah", 0).await), "keadaan");
        ubah("dipindah", b).await.unwrap();
        assert!(tercatat(&u, a).await[0].ends_with("| Dipasang di PC-02"));
        assert!(tercatat(&u, b).await[0].starts_with("Corsair CV550 #ABC1 | Dipasang"));
        // tujuannya salah pilih: ditarik dari PC-02. Agent tidak membaca PSU, jadi tetap dicatat di PC-03.
        ubah("dipindah", c).await.unwrap();
        assert_eq!((tercatat(&u, b).await.len(), tercatat(&u, c).await.len()), (0, 1));
        // batal dilepas
        assert_eq!(ubah("terpasang", 0).await.unwrap(), Some(a));
        assert_eq!((tercatat(&u, a).await.as_slice(), tercatat(&u, c).await.len()), (["Corsair CV550 #ABC1".to_owned()].as_slice(), 0));
        // BR-05: asal sparepart tidak bisa dihapus
        ubah("rusak", 0).await.unwrap();
        assert!(matches!(aset::hapus_aset(&u.db, &u.admin, a).await, Err(Gagal::Isian("umum", _))));
        assert_eq!(hapus_komponen(&u.db, &u.admin, id).await.unwrap(), None);
        aset::hapus_aset(&u.db, &u.admin, a).await.unwrap();
    }

    #[tokio::test]
    async fn yang_dipantau_agent() {
        let u = siapkan().await;
        let (a, b) = (pc(&u, "PC-01", u.medan, true).await, pc(&u, "PC-02", u.medan, true).await);
        kirim(&u, a, &laporan(vec![ram(8, "K", "S1"), ram(8, "K", "S2")], vec![], &[]), KINI).await;
        let (id, versi) = id_di(&u, a).await[1];
        let d = |keadaan: &str, ke: i64, versi| Data { nama: "Palsu".into(), keadaan: keadaan.into(), pindah_ke: ke.to_string(), catatan: "beli 2024".into(), versi, ..Default::default() };
        // AC-21.9: selama terpasang hanya catatannya yang bisa diubah
        assert_eq!(ubah_komponen(&u.db, &u.admin, id, &d("dibuang", 0, versi)).await.unwrap(), Some(a));
        assert_eq!(tercatat(&u, a).await, ["K, 8 GB #S1", "K, 8 GB #S2"]);
        // EC-12: dilepas agent saat formnya terbuka
        kirim(&u, a, &laporan(vec![ram(8, "K", "S2")], vec![], &[]), KINI).await;
        assert_eq!(salah(ubah_komponen(&u.db, &u.admin, id, &d("disimpan", 0, versi + 1)).await), "umum");
        assert_eq!(salah(ubah_komponen(&u.db, &u.admin, id, &d("terpasang", 0, versi + 2)).await), "keadaan");
        // PC tujuan ada agent-nya: RAM-nya dicatat agent di sana, bukan formulir
        ubah_komponen(&u.db, &u.admin, id, &d("dipindah", b, versi + 2)).await.unwrap();
        assert!(tercatat(&u, b).await.is_empty());
        kirim(&u, b, &laporan(vec![ram(8, "K", "S1")], vec![], &[]), KINI).await;
        assert_eq!(tercatat(&u, a).await[1], "K, 8 GB #S1 | Dilepas 25 Des 2026 | Dipasang di PC-02");
        // Viewer tidak membaca catatan
        let viewer = Sesi { peran: "viewer".into(), ..u.admin.clone() };
        assert!(di_aset(&u.db, &viewer, a).await.unwrap().iter().all(|b| b.catatan.is_none()));
        assert_eq!(di_aset(&u.db, &u.admin, a).await.unwrap().iter().filter(|b| b.catatan.is_some()).count(), 1);
        // filter bawaan hanya yang masih perlu diurus atau bisa dipakai
        let f = |nasib: Option<&str>| Filter { nasib: nasib.map(Into::into), ..Default::default() };
        assert_eq!((cari(&u.db, &u.admin, &f(None), 0).await.unwrap().len(), cari(&u.db, &u.admin, &f(Some("semua")), 0).await.unwrap().len()), (0, 1));
    }
}
