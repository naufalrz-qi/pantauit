//! FR-26 dan FR-27: internet tiap cabang, dan perangkat yang ada di jaringannya. Keduanya dari laporan penjaga cabang.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use askama::Template;
use axum::{
    Form,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use pantauit_shared::{Alat, Internet, Pindai, Ping};
use serde_json::json;
use sqlx::{SqliteConnection, SqliteExecutor, SqlitePool};

use crate::agent::{self, batas_lapor, lama as lama_waktu};
use crate::aset::{JENIS, dalam_jadwal, jam_lokal, label, sekarang, tanggal, tanggal_jam, waktu_lokal};
use crate::audit::{self, Audit};
use crate::auth::{FormCsrf, Sesi};
use crate::web::{QueryTersimpan, gagal_server, galat, halaman, id_url, query, tak_ada};
use crate::{env_angka, libur};

// ---------- FR-26: yang diterima dari penjaga ----------

/// Ukuran berturut-turut yang sama sebelum keadaannya dianggap berubah, sekitar 5 menit. Satu ukuran buruk saat orang
/// mengunduh file besar tidak dihitung lambat.
const BEDA_MAKS: i64 = 5;

/// BR-30. Berlaku juga untuk router: kalau ping ke router sendiri sudah buruk, masalahnya di jaringan cabang, bukan ISP.
fn buruk(p: &Ping) -> bool {
    p.ms.is_none_or(|ms| ms > env_angka("BATAS_INTERNET_MS", 150)) || p.hilang_persen() >= env_angka("BATAS_INTERNET_HILANG_PERSEN", 10)
}

/// `sebelumnya` = laporan terakhir penjaga ini sebelum yang sekarang.
pub async fn simpan_ukuran(tx: &mut SqliteConnection, cabang_id: i64, i: &Internet, sebelumnya: Option<i64>, kini: i64) -> sqlx::Result<()> {
    for p in &i.putus {
        // Selama putus tidak ada laporan yang sampai. Ini sekaligus membuang putus yang terkirim dua kali, dan jam PC yang melompat.
        let (mulai, selesai) = ((kini - p.mulai).max(sebelumnya.unwrap_or(0)), kini - p.selesai);
        if selesai > mulai {
            sqlx::query(
                "INSERT INTO gangguan_internet (cabang_id, jenis, mulai, selesai, router)
                 VALUES (?, 'putus', strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), ?)",
            )
            .bind(cabang_id)
            .bind(mulai)
            .bind(selesai)
            .bind(p.router)
            .execute(&mut *tx)
            .await?;
        }
    }

    tutup_basi(&mut *tx, kini).await?;
    let lama: Option<(i64, Option<i64>)> =
        sqlx::query_as("SELECT beda, unixepoch(beda_sejak) FROM jaringan_cabang WHERE cabang_id = ? AND unixepoch(diukur_at) >= ?")
            .bind(cabang_id)
            .bind(kini - batas_lapor())
            .fetch_optional(&mut *tx)
            .await?;
    let berlangsung: Option<i64> =
        sqlx::query_scalar("SELECT id FROM gangguan_internet WHERE cabang_id = ? AND selesai IS NULL").bind(cabang_id).fetch_optional(&mut *tx).await?;
    let (mut beda, mut sejak) = lama.unwrap_or_default();
    if i.luar.as_ref().is_some_and(buruk) == berlangsung.is_some() {
        (beda, sejak) = (0, None);
    } else {
        beda += 1;
        let awal = *sejak.get_or_insert(kini);
        if beda >= BEDA_MAKS {
            match berlangsung {
                Some(id) => sqlx::query("UPDATE gangguan_internet SET selesai = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch') WHERE id = ?").bind(awal).bind(id),
                None => sqlx::query("INSERT INTO gangguan_internet (jenis, mulai, cabang_id, router) VALUES ('lambat', strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), ?, ?)")
                    .bind(awal)
                    .bind(cabang_id)
                    .bind(i.router.as_ref().map(|r| !buruk(r))),
            }
            .execute(&mut *tx)
            .await?;
            (beda, sejak) = (0, None);
        }
    }
    sqlx::query(
        "INSERT INTO jaringan_cabang (cabang_id, ukuran, diukur_at, beda, beda_sejak)
         VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'))
         ON CONFLICT (cabang_id) DO UPDATE SET ukuran = excluded.ukuran, diukur_at = excluded.diukur_at, beda = excluded.beda, beda_sejak = excluded.beda_sejak",
    )
    .bind(cabang_id)
    .bind(json!({ "router": i.router, "luar": i.luar }).to_string())
    .bind(kini)
    .bind(beda)
    .bind(sejak)
    .execute(&mut *tx)
    .await?;
    let Some(p) = &i.luar else { return Ok(()) };
    sqlx::query(
        "INSERT INTO internet_per_jam (cabang_id, jam, kirim, terima, ms, ukuran) VALUES (?, strftime('%Y-%m-%dT%H:00:00Z', ?, 'unixepoch'), ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET kirim = kirim + excluded.kirim, terima = terima + excluded.terima, ms = ms + excluded.ms, ukuran = ukuran + excluded.ukuran",
    )
    .bind(cabang_id)
    .bind(kini)
    .bind(p.kirim)
    .bind(p.terima)
    .bind(p.ms.unwrap_or(0))
    .bind(p.ms.is_some())
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Penjaga yang berhenti mengukur: keadaan setelahnya tidak diketahui, jadi lambatnya dihitung sampai ukuran terakhir.
/// Dipanggil juga tiap 60 detik.
pub async fn tutup_basi<'e>(db: impl SqliteExecutor<'e>, kini: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE gangguan_internet SET selesai = j.diukur_at FROM jaringan_cabang j
         WHERE gangguan_internet.selesai IS NULL AND j.cabang_id = gangguan_internet.cabang_id AND unixepoch(j.diukur_at) < ?",
    )
    .bind(kini - batas_lapor())
    .execute(db)
    .await?;
    Ok(())
}

// ---------- FR-26: gangguan, untuk halaman cabang dan Telegram ----------

#[derive(sqlx::FromRow)]
struct Gangguan {
    id: i64,
    cabang_id: i64,
    jenis: String,
    mulai: i64,
    selesai: Option<i64>,
    router: Option<bool>,
}

impl Gangguan {
    /// Kosong = tidak diketahui
    fn sebab(&self) -> &'static str {
        match (self.jenis.as_str(), self.router) {
            ("putus", Some(true)) => "Router tetap menyala, kemungkinan dari ISP.",
            ("putus", Some(false)) => "Router juga tidak menjawab, kemungkinan routernya mati atau koneksi penjaga ke router lepas.",
            (_, Some(true)) => "Koneksi ke router lancar, kemungkinan dari ISP atau internetnya sedang banyak dipakai.",
            (_, Some(false)) => "Koneksi ke router juga lambat, kemungkinan WiFi atau jaringan di cabangnya.",
            (_, None) => "",
        }
    }
}

/// Putus yang lebih sebentar dari ini hanya tampil di halaman cabang.
const KABAR_PUTUS: i64 = 300;
const KABAR_LAMBAT: i64 = 900;
/// Harus lancar selama ini dulu, supaya kabarnya tidak bolak-balik.
const KABAR_LANCAR: i64 = 1_800;

#[derive(sqlx::FromRow)]
struct UntukKabar {
    #[sqlx(flatten)]
    g: Gangguan,
    offset: i64,
    jadwal_hari: i64,
    jadwal_mulai: Option<String>,
    jadwal_selesai: Option<String>,
    masih_diukur: bool,
    ukuran: Option<String>,
}

/// FR-24: baris pesan dan kunci yang berlaku, per cabang. `lama` = kunci yang sudah dikabarkan.
/// Di luar jadwal cabang tidak dikabarkan, karena routernya sering memang dimatikan. Cabang tanpa jadwal selalu dikabarkan.
pub async fn kabar(db: &SqlitePool, lama: &HashMap<String, i64>, kini: i64) -> sqlx::Result<HashMap<i64, (Vec<String>, Vec<String>)>> {
    let baris: Vec<UntukKabar> = sqlx::query_as(
        "SELECT g.id, g.cabang_id, g.jenis, unixepoch(g.mulai) AS mulai, unixepoch(g.selesai) AS selesai, g.router,
                c.utc_offset_menit AS offset, c.jadwal_hari, c.jadwal_mulai, c.jadwal_selesai, unixepoch(j.diukur_at) >= ?2 AS masih_diukur, j.ukuran
         FROM gangguan_internet g JOIN cabang c ON c.id = g.cabang_id JOIN jaringan_cabang j ON j.cabang_id = c.id
         WHERE g.selesai IS NULL OR unixepoch(g.selesai) > ?1 - 3600
         ORDER BY g.mulai, g.id",
    )
    .bind(kini)
    .bind(kini - batas_lapor())
    .fetch_all(db)
    .await?;
    if baris.is_empty() {
        return Ok(HashMap::new());
    }
    let libur = libur::berlaku(db, kini).await?;
    let jam_kerja = |b: &UntukKabar, mulai: i64, selesai: i64| {
        let (Some(m), Some(s)) = (&b.jadwal_mulai, &b.jadwal_selesai) else { return true };
        let hari = b.jadwal_hari & !libur.get(&b.g.cabang_id).map_or(0, |l| l.dicoret);
        (mulai..=selesai).step_by(300).any(|t| dalam_jadwal(hari, m, s, waktu_lokal(t, b.offset)))
    };
    let mut hasil: HashMap<i64, (Vec<String>, Vec<String>)> = HashMap::new();
    let mut lambat = HashMap::new();
    for b in &baris {
        let g = &b.g;
        let Some(selesai) = g.selesai.filter(|_| g.jenis == "putus") else {
            lambat.insert(g.cabang_id, b); // hanya yang terakhir
            continue;
        };
        if selesai - g.mulai >= KABAR_PUTUS && jam_kerja(b, g.mulai, selesai) {
            let (pesan, kunci) = hasil.entry(g.cabang_id).or_default();
            let k = format!("putus:{}", g.id);
            if !lama.contains_key(&k) {
                let (dari, sampai) = (jam_lokal(g.mulai, b.offset), jam_lokal(selesai, b.offset));
                pesan.push(format!("🟢 Internet kembali setelah putus {} ({dari}–{sampai}). {}", lama_waktu(selesai - g.mulai), g.sebab()).trim_end().to_owned());
            }
            kunci.push(k);
        }
    }
    for (cabang_id, b) in lambat {
        let (pesan, kunci) = hasil.entry(cabang_id).or_default();
        let k = format!("lambat:{cabang_id}");
        match b.g.selesai {
            Some(t) if lama.contains_key(&k) && kini - t >= KABAR_LANCAR => {
                if b.masih_diukur {
                    pesan.push(format!("🟢 Internet lancar lagi sejak {}", jam_lokal(t, b.offset)));
                }
            }
            _ if lama.contains_key(&k) => kunci.push(k),
            None if kini - b.g.mulai >= KABAR_LAMBAT && jam_kerja(b, kini, kini) => {
                let terakhir = baca_ukuran(b.ukuran.as_deref()).luar.map_or_else(String::new, |p| format!(", terakhir {}", teks_ping(&p)));
                pesan.push(format!("🟡 Internet lambat sejak {}{terakhir}. {}", jam_lokal(b.g.mulai, b.offset), b.g.sebab()).trim_end().to_owned());
                kunci.push(k);
            }
            _ => {}
        }
    }
    Ok(hasil)
}

fn baca_ukuran(json: Option<&str>) -> Internet {
    json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default()
}

/// "30 ms", "480 ms dan 12% paket hilang"
fn teks_ping(p: &Ping) -> String {
    match (p.ms, p.hilang_persen()) {
        (None, _) => "tidak menjawab".into(),
        (Some(ms), 0) => format!("{ms} ms"),
        (Some(ms), h) => format!("{ms} ms dan {h}% paket hilang"),
    }
}

// ---------- FR-27: perangkat di jaringan cabang ----------

/// Dicari ulang sehari sekali, atau tiap jam selama ada perangkat yang hilang dan mungkin hanya pindah alamat.
const PINDAI_RUTIN: i64 = 86_400;
const PINDAI_HILANG: i64 = 3_600;

pub async fn perlu_pindai(tx: &mut SqliteConnection, cabang_id: i64, kini: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS (
           SELECT 1 FROM jaringan_cabang WHERE cabang_id = ?1 AND diminta_at IS NULL AND unixepoch(dipindai_at) >= ?2 - ?3
             AND (unixepoch(dipindai_at) >= ?2 - ?4 OR NOT EXISTS (
               SELECT 1 FROM aset WHERE cabang_id = ?1 AND mac IS NOT NULL AND alamat_ip IS NOT NULL AND cek_status = 'offline' AND status <> 'dipensiunkan')))",
    )
    .bind(cabang_id)
    .bind(kini)
    .bind(PINDAI_RUTIN)
    .bind(PINDAI_HILANG)
    .fetch_one(tx)
    .await
}

/// Router dengan proxy ARP menjawab untuk semua alamat kosong. Jumlah sebanyak ini dari satu MAC bukan perangkat sungguhan.
const MAKS_PER_MAC: usize = 50;

fn per_mac(alat: &[Alat]) -> HashMap<String, usize> {
    let mut n = HashMap::new();
    for a in alat {
        *n.entry(a.mac.clone()).or_default() += 1;
    }
    n
}

pub async fn simpan_temuan(tx: &mut SqliteConnection, cabang_id: i64, p: &Pindai, kini: i64, ip: Option<&str>) -> sqlx::Result<()> {
    let mut p = p.clone();
    let n = per_mac(&p.alat);
    // Windows menjawab alamat broadcast jaringannya dengan MAC-nya sendiri, jadi penjaga bisa ikut ketemu
    let nic: String = sqlx::query_scalar(
        "SELECT coalesce(group_concat(g.spek ->> '$.nic'), '') FROM aset a JOIN agent g ON g.aset_id = a.id AND g.aktif = 1 WHERE a.cabang_id = ? AND a.penjaga = 1",
    )
    .bind(cabang_id)
    .fetch_one(&mut *tx)
    .await?;
    p.alat.retain(|a| (n[&a.mac] <= MAKS_PER_MAC || Some(a.ip) == p.router) && !nic.contains(&a.mac));
    p.alat.sort_by_key(|a| a.ip);
    sqlx::query(
        "INSERT INTO jaringan_cabang (cabang_id, temuan, dipindai_at) VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'))
         ON CONFLICT (cabang_id) DO UPDATE SET temuan = excluded.temuan, dipindai_at = excluded.dipindai_at, diminta_at = NULL",
    )
    .bind(cabang_id)
    .bind(json!(p).to_string())
    .bind(kini)
    .execute(&mut *tx)
    .await?;

    // BR-31: MAC yang sama di alamat lain = perangkatnya pindah alamat. Di belakang repeater WiFi semua perangkat memakai
    // MAC repeater-nya, jadi MAC yang muncul di beberapa alamat tidak menunjukkan apa-apa.
    let dikenal: Vec<(i64, i64, String, String)> = sqlx::query_as(
        "SELECT id, klien_id, alamat_ip, mac FROM aset WHERE cabang_id = ? AND alamat_ip IS NOT NULL AND mac IS NOT NULL AND status <> 'dipensiunkan'",
    )
    .bind(cabang_id)
    .fetch_all(&mut *tx)
    .await?;
    for (id, klien_id, lama, mac) in dikenal {
        let Some(baru) = p.alat.iter().find(|a| a.mac == mac && n[&mac] == 1).map(|a| a.ip.to_string()).filter(|b| *b != lama) else { continue };
        // cek_status dibiarkan, jadi cek berikutnya yang mencatatnya online lagi. Versi naik supaya form yang sedang dibuka
        // tidak mengembalikan alamat lamanya (EC-12).
        sqlx::query("UPDATE aset SET alamat_ip = ?, cek_gagal = 0, versi = versi + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
            .bind(&baru)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let detail = Some(json!({ "alamat_ip": [lama, baru] }));
        audit::catat(&mut *tx, Audit { aksi: "agent.ubah_ip", objek_tipe: Some("aset"), objek_id: Some(id), klien_id: Some(klien_id), detail, ip, ..Default::default() }).await?;
    }
    kenali(tx, cabang_id, kini).await
}

/// Isi MAC aset cabang ini dari pencarian terakhir, lewat alamat IP-nya. Dipanggil juga setelah aset disimpan.
/// Alamat yang dipakai dua aset, atau yang isinya jelas bukan jenis perangkat itu, tidak dipelajari.
pub async fn kenali(tx: &mut SqliteConnection, cabang_id: i64, kini: i64) -> sqlx::Result<()> {
    let kosong: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, alamat_ip, jenis FROM aset a WHERE cabang_id = ?1 AND alamat_ip IS NOT NULL AND mac IS NULL AND status <> 'dipensiunkan'
           AND NOT EXISTS (SELECT 1 FROM aset b WHERE b.cabang_id = ?1 AND b.alamat_ip = a.alamat_ip AND b.id <> a.id AND b.status <> 'dipensiunkan')",
    )
    .bind(cabang_id)
    .fetch_all(&mut *tx)
    .await?;
    if kosong.is_empty() {
        return Ok(());
    }
    // yang lebih lama dari sehari tidak dipakai: alamatnya bisa sudah berganti pemilik
    let temuan: Option<String> =
        sqlx::query_scalar("SELECT temuan FROM jaringan_cabang WHERE cabang_id = ? AND temuan IS NOT NULL AND unixepoch(dipindai_at) >= ?")
            .bind(cabang_id)
            .bind(kini - PINDAI_RUTIN)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(p) = temuan.and_then(|t| serde_json::from_str::<Pindai>(&t).ok()) else { return Ok(()) };
    let n = per_mac(&p.alat);
    for (id, ip, jenis) in kosong {
        let Some(a) = p.alat.iter().find(|a| a.ip.to_string() == ip && n[&a.mac] == 1) else { continue };
        if jenis != "lainnya" && tebak_jenis(a, p.router).is_some_and(|t| t != jenis) {
            continue;
        }
        sqlx::query(
            "UPDATE aset SET mac = ?2 WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM aset b WHERE b.klien_id = aset.klien_id AND b.mac = ?2 AND b.status <> 'dipensiunkan')",
        )
        .bind(id)
        .bind(&a.mac)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Dari port yang terbuka. None = PC, HP, atau perangkat lain yang tidak bisa ditebak.
fn tebak_jenis(a: &Alat, router: Option<Ipv4Addr>) -> Option<&'static str> {
    let ada = |port: &[u16]| a.port.iter().any(|p| port.contains(p));
    if Some(a.ip) == router || ada(&[8291]) {
        Some("router")
    } else if ada(&[515, 631, 9100]) {
        Some("printer")
    } else if ada(&[554, 34567, 37777]) {
        Some("cctv")
    } else {
        None
    }
}

// ---------- FR-26: panel Internet di halaman cabang ----------

/// Riwayatnya disimpan setahun, tapi yang ditampilkan dan dijumlahkan 30 hari terakhir.
const RENTANG: i64 = 30 * 86_400;
const MAKS_TAMPIL: usize = 100;

pub struct Sekarang {
    pub diukur_at: String,
    /// None = ping diblokir
    pub luar: Option<String>,
    pub router: Option<String>,
    /// (sejak kapan, sebabnya)
    pub lambat: Option<(String, &'static str)>,
}

pub struct Jam {
    pub keterangan: String,
    /// tinggi kolom di grafik
    pub persen: i64,
    /// "putus", "lambat", atau kosong
    pub status: &'static str,
}

pub struct BarisGangguan {
    pub putus: bool,
    pub judul: String,
    pub kapan: String,
    pub sebab: &'static str,
}

pub struct Panel {
    /// None = tidak sedang diukur
    pub sekarang: Option<Sekarang>,
    /// 24 jam terakhir; kosong jika belum pernah diukur
    pub jam: Vec<Jam>,
    /// batas lambat dalam ms, dan tingginya di grafik
    pub batas: (i64, i64),
    pub sejak: String,
    pub ringkas: Vec<(&'static str, String)>,
    /// terbaru di atas
    pub gangguan: Vec<BarisGangguan>,
    /// (jumlah yang ditemukan, kapan)
    pub perangkat: Option<(i64, String)>,
}

#[derive(sqlx::FromRow, Default, Clone, Copy)]
struct PerJam {
    jam: i64,
    kirim: i64,
    terima: i64,
    ms: i64,
    ukuran: i64,
}

impl PerJam {
    fn rata_ms(&self) -> Option<i64> {
        (self.ukuran > 0).then(|| (self.ms + self.ukuran / 2) / self.ukuran)
    }

    /// "34 ms, 0,4% paket hilang"
    fn teks(&self) -> String {
        let hilang = (self.kirim - self.terima) * 1000 / self.kirim.max(1);
        let ms = self.rata_ms().map_or_else(|| "tidak menjawab".to_owned(), |m| format!("{m} ms"));
        if hilang == 0 { ms } else { format!("{ms}, {},{}% paket hilang", hilang / 10, hilang % 10) }
    }
}

fn durasi(detik: i64) -> String {
    if detik < 60 { "kurang dari semenit".into() } else { lama_waktu(detik) }
}

/// "25 Des 2026, 19:05–19:42"
fn kapan(mulai: &str, selesai: Option<&str>) -> String {
    match selesai {
        None => format!("sejak {}", tanggal_jam(mulai)),
        Some(s) if s.get(..10) == mulai.get(..10) => format!("{}–{}", tanggal_jam(mulai), s.get(11..16).unwrap_or_default()),
        Some(s) => format!("{} – {}", tanggal_jam(mulai), tanggal_jam(s)),
    }
}

#[derive(sqlx::FromRow)]
struct GangguanLokal {
    #[sqlx(flatten)]
    g: Gangguan,
    mulai_lokal: String,
    selesai_lokal: Option<String>,
}

pub async fn panel(db: &SqlitePool, cabang_id: i64, offset: i64, kini: i64) -> sqlx::Result<Panel> {
    type Terakhir = (Option<String>, Option<String>, Option<i64>, Option<String>);
    let terakhir: Option<Terakhir> = sqlx::query_as(
        "SELECT ukuran, iif(unixepoch(diukur_at) >= ?2, diukur_at, NULL), json_array_length(temuan, '$.alat'), dipindai_at FROM jaringan_cabang WHERE cabang_id = ?1",
    )
    .bind(cabang_id)
    .bind(kini - batas_lapor())
    .fetch_optional(db)
    .await?;
    let (ukuran, diukur_at, jumlah, dipindai_at) = terakhir.unwrap_or_default();
    let gangguan: Vec<GangguanLokal> = sqlx::query_as(
        "SELECT id, cabang_id, jenis, unixepoch(mulai) AS mulai, unixepoch(selesai) AS selesai, router,
                strftime('%Y-%m-%dT%H:%M', mulai, ?3 || ' minutes') AS mulai_lokal, strftime('%Y-%m-%dT%H:%M', selesai, ?3 || ' minutes') AS selesai_lokal
         FROM gangguan_internet WHERE cabang_id = ?1 AND (selesai IS NULL OR unixepoch(selesai) >= ?2) ORDER BY mulai DESC, id DESC",
    )
    .bind(cabang_id)
    .bind(kini - RENTANG)
    .bind(offset)
    .fetch_all(db)
    .await?;
    let per_jam: Vec<PerJam> = sqlx::query_as("SELECT unixepoch(jam) AS jam, kirim, terima, ms, ukuran FROM internet_per_jam WHERE cabang_id = ? AND unixepoch(jam) >= ? ORDER BY jam")
        .bind(cabang_id)
        .bind(kini - RENTANG)
        .fetch_all(db)
        .await?;

    let sekarang = diukur_at.map(|diukur_at| {
        let u = baca_ukuran(ukuran.as_deref());
        let lambat = gangguan.iter().find(|g| g.g.selesai.is_none()).map(|g| (tanggal_jam(&g.mulai_lokal), g.g.sebab()));
        Sekarang { diukur_at, luar: u.luar.as_ref().map(teks_ping), router: u.router.as_ref().map(teks_ping), lambat }
    });

    let jam_ini = kini - kini.rem_euclid(3_600);
    let sehari: Vec<(i64, Option<&PerJam>)> = (0..24).rev().map(|i| jam_ini - i * 3_600).map(|t| (t, per_jam.iter().find(|j| j.jam == t))).collect();
    let batas = env_angka("BATAS_INTERNET_MS", 150).max(1);
    // batas lambat selalu masuk skala, supaya internet yang lancar tampak rendah
    let skala = sehari.iter().filter_map(|j| j.1?.rata_ms()).max().unwrap_or(0).max(batas);
    let jam = sehari.iter().map(|&(t, j)| {
        let selama = |jenis: &str| -> i64 {
            let sejenis = gangguan.iter().map(|g| &g.g).filter(|g| g.jenis == jenis);
            sejenis.map(|g| (g.selesai.unwrap_or(kini).min(t + 3_600) - g.mulai.max(t)).max(0)).sum()
        };
        let (putus, lambat) = (selama("putus"), selama("lambat"));
        let mut isi: Vec<String> = j.map(PerJam::teks).into_iter().collect();
        isi.extend((putus > 0).then(|| format!("putus {}", durasi(putus))));
        isi.extend((lambat > 0).then(|| format!("lambat {}", durasi(lambat))));
        if isi.is_empty() {
            isi.push("tidak diukur".into());
        }
        Jam {
            keterangan: format!("{} {}", jam_lokal(t, offset), isi.join(", ")),
            persen: j.and_then(PerJam::rata_ms).unwrap_or(0) * 100 / skala,
            status: if putus > 0 { "putus" } else if lambat > 0 { "lambat" } else { "" },
        }
    });

    let mut ringkas = Vec::new();
    for (judul, jenis, router) in [
        ("Putus, router menyala", "putus", Some(Some(true))),
        ("Putus, router mati", "putus", Some(Some(false))),
        ("Putus, sebab tidak diketahui", "putus", Some(None)),
        ("Lambat", "lambat", None),
    ] {
        let lama: Vec<i64> = gangguan.iter().map(|g| &g.g).filter(|g| g.jenis == jenis && router.is_none_or(|r| g.router == r)).map(|g| g.selesai.unwrap_or(kini) - g.mulai).collect();
        if !lama.is_empty() {
            ringkas.push((judul, format!("{} kali, total {}", lama.len(), durasi(lama.iter().sum()))));
        }
    }
    if ringkas.is_empty() {
        ringkas.push(("Gangguan", "Tidak ada".into()));
    }
    let semua = per_jam.iter().fold(PerJam::default(), |a, b| PerJam { jam: 0, kirim: a.kirim + b.kirim, terima: a.terima + b.terima, ms: a.ms + b.ms, ukuran: a.ukuran + b.ukuran });
    if semua.kirim > 0 {
        ringkas.push(("Rata-rata", semua.teks()));
    }
    let sejak = match per_jam.first() {
        Some(j) if j.jam > kini - RENTANG + 86_400 => {
            let hari: String = sqlx::query_scalar("SELECT date(?, 'unixepoch', ? || ' minutes')").bind(j.jam).bind(offset).fetch_one(db).await?;
            format!("Sejak {}", tanggal(&hari))
        }
        _ => "30 hari terakhir".into(),
    };
    Ok(Panel {
        sekarang,
        jam: if per_jam.is_empty() && gangguan.is_empty() { Vec::new() } else { jam.collect() },
        batas: (batas, batas * 100 / skala),
        sejak,
        ringkas,
        gangguan: gangguan
            .iter()
            .take(MAKS_TAMPIL)
            .map(|g| {
                let putus = g.g.jenis == "putus";
                let lama = durasi(g.g.selesai.unwrap_or(kini) - g.g.mulai);
                BarisGangguan {
                    putus,
                    judul: format!("{} {lama}", if putus { "Putus" } else { "Lambat" }),
                    kapan: kapan(&g.mulai_lokal, g.selesai_lokal.as_deref()),
                    sebab: g.g.sebab(),
                }
            })
            .collect(),
        perangkat: jumlah.zip(dipindai_at),
    })
}

/// Cabang yang internetnya sedang lambat, dan sejak jam berapa. Untuk beranda.
pub async fn sedang_lambat(db: &SqlitePool) -> sqlx::Result<HashMap<i64, String>> {
    let baris: Vec<(i64, i64, i64)> =
        sqlx::query_as("SELECT g.cabang_id, unixepoch(g.mulai), c.utc_offset_menit FROM gangguan_internet g JOIN cabang c ON c.id = g.cabang_id WHERE g.selesai IS NULL").fetch_all(db).await?;
    Ok(baris.into_iter().map(|(id, mulai, offset)| (id, jam_lokal(mulai, offset))).collect())
}

// ---------- FR-27: halaman perangkat di jaringan ----------

/// Pencarian biasanya selesai dalam 2 menit.
const LEWAT: i64 = 600;

pub struct Perangkat {
    ip: String,
    mac: String,
    /// judul halaman web-nya atau tebakan jenisnya; None = tidak dikenal
    judul: Option<String>,
    petunjuk: Vec<String>,
    /// (id, nama) jika sudah tercatat
    aset: Option<(i64, String)>,
    /// isian form aset baru, untuk ditempel ke alamatnya
    tambah: String,
}

#[derive(sqlx::FromRow)]
struct Dikenal {
    id: i64,
    nama: String,
    /// di cabang ini, bukan cabang lain di klien yang sama
    di_sini: bool,
    alamat_ip: Option<String>,
    mac: Option<String>,
    /// dari agent-nya: "192.168.1.23, 10.0.0.5"
    ip_lokal: String,
    /// kartu jaringan dari agent-nya (JSON)
    nic: String,
    online: bool,
}

impl Dikenal {
    /// Alamat yang sama belum tentu perangkat yang sama: DHCP memberikannya ke yang lain setelah pemilik lamanya mati.
    fn di_alamat(&self, a: &Alat, ip: &str) -> bool {
        self.di_sini
            && (self.alamat_ip.as_deref() == Some(ip) && self.mac.as_ref().is_none_or(|m| *m == a.mac)
                || (self.online || self.nic.is_empty()) && self.ip_lokal.split(", ").any(|i| i == ip))
    }
}

/// Perangkat dari pencarian terakhir, dicocokkan dengan aset klien ini. Yang jenisnya tertebak di atas.
async fn cocokkan(db: &SqlitePool, cabang_id: i64, p: &Pindai) -> sqlx::Result<Vec<Perangkat>> {
    let dikenal: Vec<Dikenal> = sqlx::query_as(
        "SELECT a.id, a.nama, a.cabang_id = ?1 AS di_sini, a.alamat_ip, a.mac, coalesce(g.ip_lokal, '') AS ip_lokal,
                coalesce(g.spek ->> '$.nic', '') AS nic, coalesce(g.status_koneksi, '') = 'online' AS online
         FROM aset a LEFT JOIN agent g ON g.aset_id = a.id AND g.aktif = 1
         WHERE a.klien_id = (SELECT klien_id FROM cabang WHERE id = ?1) AND a.status <> 'dipensiunkan'",
    )
    .bind(cabang_id)
    .fetch_all(db)
    .await?;
    let n = per_mac(&p.alat);
    let mut hasil: Vec<Perangkat> = p
        .alat
        .iter()
        .map(|a| {
            let ip = a.ip.to_string();
            // MAC yang dipakai beberapa alamat milik repeater WiFi, jadi tidak menunjukkan perangkatnya
            let lewat_mac = || dikenal.iter().find(|d| n[&a.mac] == 1 && (d.mac.as_ref() == Some(&a.mac) || d.nic.contains(&a.mac)));
            let aset = lewat_mac().or_else(|| dikenal.iter().find(|d| d.di_alamat(a, &ip))).map(|d| (d.id, d.nama.clone()));
            let jenis = tebak_jenis(a, p.router);
            let label_jenis = jenis.map(|j| label(&JENIS, j).to_owned());
            // bit kedua di byte pertama = MAC buatan sendiri, yang dipakai HP supaya tidak bisa dilacak
            let acak = matches!(a.mac.as_bytes()[1], b'2' | b'6' | b'A' | b'E');
            let nama = a.nama.as_ref().map(|n| n.replace("&nbsp;", " ").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
            let mut petunjuk: Vec<String> = Vec::new();
            petunjuk.extend(label_jenis.clone().filter(|_| nama.is_some()));
            petunjuk.extend((acak && jenis.is_none() && aset.is_none()).then(|| "Kemungkinan HP, MAC-nya acak".into()));
            if !a.port.is_empty() {
                petunjuk.push(format!("Port {}", a.port.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")));
            }
            Perangkat {
                tambah: query(&[
                    ("cabang", &Some(cabang_id.to_string())),
                    ("ip", &Some(ip.clone())),
                    ("jenis", &Some(jenis.unwrap_or("lainnya").into())),
                    ("nama", &nama),
                ]),
                ip,
                mac: a.mac.clone(),
                judul: nama.or(label_jenis),
                petunjuk,
                aset,
            }
        })
        .collect();
    hasil.sort_by_key(|h| h.tambah.contains("jenis=lainnya&"));
    Ok(hasil)
}

async fn temuan(db: &SqlitePool, cabang_id: i64) -> sqlx::Result<Option<Pindai>> {
    let t: Option<Option<String>> = sqlx::query_scalar("SELECT temuan FROM jaringan_cabang WHERE cabang_id = ?").bind(cabang_id).fetch_optional(db).await?;
    Ok(t.flatten().and_then(|t| serde_json::from_str(&t).ok()))
}

/// (alamat IP, perangkatnya) yang belum tercatat, untuk pilihan di form aset.
pub async fn pilihan(db: &SqlitePool, cabang_id: i64) -> sqlx::Result<Vec<(String, String)>> {
    let Some(p) = temuan(db, cabang_id).await? else { return Ok(Vec::new()) };
    let belum = cocokkan(db, cabang_id, &p).await?.into_iter().filter(|p| p.aset.is_none());
    Ok(belum.map(|p| (p.ip, p.judul.unwrap_or(p.mac))).collect())
}

fn rentang([a, b, c, _]: [u8; 4]) -> String {
    format!("{a}.{b}.{c}.1–254")
}

/// (rentang alamat, jumlah aset) jaringan lain di cabang ini, menurut IP dari agent-nya. Terbanyak dulu.
/// Yang alamatnya cuma satu tidak dihitung: itu laptop yang sedang di luar, atau jaringan virtual yang alamatnya sama di semua PC.
async fn jaringan_lain(db: &SqlitePool, cabang_id: i64, dicari: Ipv4Addr) -> sqlx::Result<Vec<(String, usize)>> {
    let ip_lokal: Vec<String> = sqlx::query_scalar(
        "SELECT g.ip_lokal FROM aset a JOIN agent g ON g.aset_id = a.id AND g.aktif = 1
         WHERE a.cabang_id = ? AND a.penjaga = 0 AND a.status <> 'dipensiunkan' AND g.ip_lokal IS NOT NULL",
    )
    .bind(cabang_id)
    .fetch_all(db)
    .await?;
    let mut per: HashMap<[u8; 4], HashSet<Ipv4Addr>> = HashMap::new();
    for ip in ip_lokal.iter().flat_map(|s| s.split(", ")).filter_map(|i| i.parse::<Ipv4Addr>().ok()) {
        let [a, b, c, _] = ip.octets();
        per.entry([a, b, c, 0]).or_default().insert(ip);
    }
    let mut hasil: Vec<(String, usize)> = per.into_iter().filter(|(j, ip)| *j != dicari.octets() && ip.len() > 1).map(|(j, ip)| (rentang(j), ip.len())).collect();
    hasil.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(hasil)
}

#[derive(Template)]
#[template(path = "jaringan.html")]
struct Halaman {
    menu: &'static str,
    sesi: Sesi,
    id: i64,
    cabang: String,
    penjaga: Option<agent::Penjaga>,
    /// agent penjaganya cukup baru
    bisa: bool,
    /// sedang diminta mencari; true = sudah terlalu lama
    mencari: Option<bool>,
    dipindai_at: Option<String>,
    rentang: String,
    lain: Vec<(String, usize)>,
    baru: Vec<Perangkat>,
    tercatat: Vec<Perangkat>,
    pesan: Option<&'static str>,
}

/// BR-22: isinya alamat IP dan MAC. Viewer ditolak di auth.rs, sisanya di sini.
fn boleh(sesi: &Sesi, id: &str) -> Result<i64, Response> {
    let id = id_url(id)?;
    if !sesi.boleh_cabang(id) {
        return Err(tak_ada());
    }
    if !sesi.lihat_jaringan {
        return Err(galat(StatusCode::FORBIDDEN, "Tidak punya akses", "Akunmu tidak boleh melihat alamat IP."));
    }
    Ok(id)
}

pub async fn daftar(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Query(q): Query<QueryTersimpan>) -> Response {
    let id = match boleh(&sesi, &id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let muat = async {
        type Keadaan = (String, Option<String>, Option<i64>, bool);
        let c: Option<Keadaan> = sqlx::query_as(
            "SELECT c.nama, j.dipindai_at, unixepoch(j.diminta_at), coalesce(unixepoch(j.diukur_at) >= ?2, 0)
             FROM cabang c LEFT JOIN jaringan_cabang j ON j.cabang_id = c.id WHERE c.id = ?1",
        )
        .bind(id)
        .bind(sekarang() - batas_lapor())
        .fetch_optional(&db)
        .await?;
        let p = temuan(&db, id).await?;
        let (semua, lain) = match &p {
            Some(p) => (cocokkan(&db, id, p).await?, jaringan_lain(&db, id, p.jaringan).await?),
            None => Default::default(),
        };
        Ok::<_, sqlx::Error>((c, agent::penjaga(&db, id).await?, p, semua, lain))
    };
    let (Some((cabang, dipindai_at, diminta, bisa)), penjaga, p, semua, lain) = (match muat.await {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    }) else {
        return tak_ada();
    };
    let (tercatat, baru) = semua.into_iter().partition(|p| p.aset.is_some());
    let h = Halaman {
        menu: "klien",
        sesi,
        id,
        cabang,
        penjaga,
        bisa,
        mencari: diminta.map(|t| sekarang() - t > LEWAT),
        dipindai_at: dipindai_at.filter(|_| p.is_some()),
        rentang: p.map(|p| rentang(p.jaringan.octets())).unwrap_or_default(),
        lain,
        baru,
        tercatat,
        pesan: q.tersimpan.map(|_| "Aset disimpan"),
    };
    halaman(StatusCode::OK, h)
}

/// Penjaga mengambil permintaannya saat melapor, paling lama semenit lagi.
pub async fn cari(State(db): State<SqlitePool>, Path(id): Path<String>, sesi: Sesi, Form(f): Form<FormCsrf>) -> Response {
    let id = match sesi.cek_csrf(&f.csrf).and_then(|_| boleh(&sesi, &id)) {
        Ok(id) => id,
        Err(r) => return r,
    };
    match minta(&db, &sesi, id).await {
        Ok(true) => Redirect::to(&format!("/cabang/{id}/jaringan")).into_response(),
        Ok(false) => tak_ada(),
        Err(e) => gagal_server(e),
    }
}

async fn minta(db: &SqlitePool, sesi: &Sesi, id: i64) -> sqlx::Result<bool> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let klien: Option<i64> = sqlx::query_scalar("SELECT klien_id FROM cabang WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
    if klien.is_none() {
        return Ok(false);
    }
    // yang belum dijawab dibiarkan, supaya lamanya menunggu tetap terhitung
    sqlx::query(
        "INSERT INTO jaringan_cabang (cabang_id, diminta_at) VALUES (?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
         ON CONFLICT (cabang_id) DO UPDATE SET diminta_at = coalesce(diminta_at, excluded.diminta_at)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let a = Audit { pengguna_id: Some(sesi.pengguna_id), aksi: "cabang.cari_perangkat", objek_tipe: Some("cabang"), objek_id: Some(id), klien_id: klien, ip: sesi.ip.as_deref(), ..Default::default() };
    audit::catat(&mut *tx, a).await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tes {
    use pantauit_shared::Putus;

    use super::*;
    use crate::aset::tes::{Uji, data, siapkan};
    use crate::aset::{Data, simpan};

    const JAM_10: i64 = 1_797_562_800; // 2026-12-18T03:00:00Z = 10:00 WIB

    /// (jenis, mulai, selesai, router) dalam menit sejak JAM_10
    type Gangguan = (String, i64, Option<i64>, Option<bool>);

    async fn gangguan(u: &Uji) -> Vec<Gangguan> {
        sqlx::query_as("SELECT jenis, (unixepoch(mulai) - ?1) / 60, (unixepoch(selesai) - ?1) / 60, router FROM gangguan_internet ORDER BY id")
            .bind(JAM_10)
            .fetch_all(&u.db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn putus_dan_lambat() {
        let u = siapkan().await;
        let ping = |terima: i64, ms: i64| Some(Ping { kirim: 10, terima, ms: (terima > 0).then_some(ms) });
        // laporan sebelumnya selalu semenit lebih awal, kecuali disebut lain
        let ukur = async |menit: i64, router: Option<Ping>, luar: Option<Ping>, putus: Vec<Putus>, sebelumnya: i64| {
            let mut tx = u.db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            let i = Internet { router, luar, putus };
            simpan_ukuran(&mut tx, u.medan, &i, Some(JAM_10 + sebelumnya * 60), JAM_10 + menit * 60).await.unwrap();
            tx.commit().await.unwrap();
        };
        let g = |jenis: &str, mulai, selesai, router| (jenis.to_owned(), mulai, selesai, router);

        // AC-26.3: putus dicatat paling awal sejak laporan terakhir, walau jam PC-nya bilang lebih lama; yang terkirim dua kali sekali saja
        let putus = |mulai: i64, selesai: i64| vec![Putus { mulai: mulai * 60, selesai: selesai * 60, router: Some(true) }];
        ukur(20, ping(10, 1), ping(10, 20), putus(500, 2), 0).await;
        ukur(21, ping(10, 1), ping(10, 20), putus(501, 3), 20).await;
        ukur(40, None, ping(10, 20), putus(9, 1), 21).await;
        assert_eq!(gangguan(&u).await, [g("putus", 0, Some(18), Some(true)), g("putus", 31, Some(39), Some(true))]);
        sqlx::query("DELETE FROM gangguan_internet").execute(&u.db).await.unwrap();

        // AC-26.4: empat ukuran buruk belum lambat; lima berturut-turut lambat sejak yang pertama
        for m in 100..104 {
            ukur(m, ping(10, 1), ping(10, 400), vec![], m - 1).await;
        }
        ukur(104, ping(10, 1), ping(10, 30), vec![], 103).await;
        assert_eq!(gangguan(&u).await, []);
        for m in 105..108 {
            ukur(m, ping(10, 1), ping(10, 400), vec![], m - 1).await;
        }
        ukur(108, ping(10, 1), ping(9, 30), vec![], 107).await; // satu dari sepuluh hilang juga buruk
        ukur(109, ping(10, 1), ping(0, 0), vec![], 108).await;
        assert_eq!(gangguan(&u).await, [g("lambat", 105, None, Some(true))]);
        for m in 110..115 {
            ukur(m, ping(10, 1), ping(10, 30), vec![], m - 1).await;
        }
        assert_eq!(gangguan(&u).await, [g("lambat", 105, Some(110), Some(true))]);

        // ping ke router sendiri juga buruk → bukan ISP; penjaganya mati saat masih lambat → sampai ukuran terakhir
        for m in 200..206 {
            ukur(m, ping(8, 300), ping(8, 400), vec![], m - 1).await;
        }
        tutup_basi(&u.db, JAM_10 + 206 * 60).await.unwrap();
        assert_eq!(gangguan(&u).await[1], g("lambat", 200, None, Some(false)));
        tutup_basi(&u.db, JAM_10 + 211 * 60).await.unwrap();
        assert_eq!(gangguan(&u).await[1], g("lambat", 200, Some(205), Some(false)));
        // hitungan sebelum penjaganya mati tidak diteruskan
        for m in 300..304 {
            ukur(m, None, ping(10, 400), vec![], m - 1).await;
        }
        ukur(330, None, ping(10, 400), vec![], 303).await;
        assert_eq!(gangguan(&u).await.len(), 2);
        // ping diblokir: tidak dianggap buruk, dan tidak masuk rata-rata
        ukur(331, None, None, vec![], 330).await;
        let jam: Vec<(String, i64, i64, i64, i64)> = sqlx::query_as("SELECT jam, kirim, terima, ms, ukuran FROM internet_per_jam ORDER BY jam LIMIT 2").fetch_all(&u.db).await.unwrap();
        assert_eq!(jam, [("2026-12-18T03:00:00Z".into(), 30, 30, 60, 3), ("2026-12-18T04:00:00Z".into(), 150, 139, 400 * 7 + 30 * 7, 14)]);
    }

    #[tokio::test]
    async fn kabar_internet() {
        let u = siapkan().await;
        // Medan dipantau Senin–Jumat 08:00–17:00 WIB (18 Des 2026 hari Jumat). Binjai tanpa jadwal.
        sqlx::query("UPDATE cabang SET jadwal_hari = 31, jadwal_mulai = '08:00', jadwal_selesai = '17:00' WHERE id = ?").bind(u.medan).execute(&u.db).await.unwrap();
        let ukuran = json!({"router": null, "luar": {"kirim": 8, "terima": 7, "ms": 480}}).to_string();
        for id in [u.medan, u.binjai] {
            sqlx::query("INSERT INTO jaringan_cabang (cabang_id, ukuran) VALUES (?, ?)").bind(id).bind(&ukuran).execute(&u.db).await.unwrap();
        }
        let catat = async |cabang: i64, jenis: &str, mulai: i64, selesai: Option<i64>, router: Option<bool>| {
            sqlx::query(
                "INSERT INTO gangguan_internet (cabang_id, jenis, mulai, selesai, router)
                 VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch'), ?)",
            )
            .bind(cabang)
            .bind(jenis)
            .bind(JAM_10 + mulai * 60)
            .bind(selesai.map(|s| JAM_10 + s * 60))
            .bind(router)
            .execute(&u.db)
            .await
            .unwrap();
        };
        // seperti telegram.rs: kunci dari kabar sebelumnya dibawa ke menit berikutnya
        let mut lama = HashMap::new();
        let mut menit = async |m: i64, diukur: bool| -> Vec<String> {
            sqlx::query("UPDATE jaringan_cabang SET diukur_at = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch')").bind(JAM_10 + (if diukur { m } else { m - 30 }) * 60).execute(&u.db).await.unwrap();
            let hasil = kabar(&u.db, &lama, JAM_10 + m * 60).await.unwrap();
            lama = hasil.values().flat_map(|h| h.1.iter().map(|k| (k.clone(), 0))).collect();
            let mut pesan: Vec<String> = hasil.into_values().flat_map(|h| h.0).collect();
            pesan.sort();
            pesan
        };

        // AC-26.5: putus di jam kerja dikabarkan sekali; yang sebentar, dan yang seluruhnya di luar jadwal, tidak
        catat(u.medan, "putus", -30, Some(-26), Some(true)).await;
        catat(u.medan, "putus", -20, Some(-5), Some(false)).await;
        catat(u.binjai, "putus", -900, Some(-8), None).await;
        assert_eq!(
            menit(0, true).await,
            [
                "🟢 Internet kembali setelah putus 14 jam 52 menit (19:00–09:52).",
                "🟢 Internet kembali setelah putus 15 menit (09:40–09:55). Router juga tidak menjawab, kemungkinan routernya mati atau koneksi penjaga ke router lepas."
            ]
        );
        assert!(menit(1, true).await.is_empty());
        catat(u.medan, "putus", 14 * 60, Some(21 * 60 + 50), Some(false)).await; // 00:00–07:50, sebelum buka
        assert!(menit(21 * 60 + 51, true).await.is_empty());

        // AC-26.6: lambat dikabarkan setelah 15 menit, dan selesainya setelah lancar 30 menit
        catat(u.medan, "lambat", 100, None, Some(true)).await;
        assert!(menit(114, true).await.is_empty());
        assert_eq!(menit(115, true).await, ["🟡 Internet lambat sejak 11:40, terakhir 480 ms dan 12% paket hilang. Koneksi ke router lancar, kemungkinan dari ISP atau internetnya sedang banyak dipakai."]);
        assert!(menit(116, true).await.is_empty());
        let selesai = async |m: i64| sqlx::query("UPDATE gangguan_internet SET selesai = strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch') WHERE selesai IS NULL").bind(JAM_10 + m * 60).execute(&u.db).await.unwrap();
        selesai(120).await;
        assert!(menit(140, true).await.is_empty());
        catat(u.medan, "lambat", 141, None, Some(true)).await; // kambuh sebelum 30 menit: masih kabar yang sama
        assert!(menit(160, true).await.is_empty());
        selesai(161).await;
        assert_eq!(menit(191, true).await, ["🟢 Internet lancar lagi sejak 12:41"]);
        assert!(menit(192, true).await.is_empty());
        // penjaganya mati: tidak ada yang tahu apakah sudah lancar
        catat(u.medan, "lambat", 200, None, None).await;
        assert_eq!(menit(220, true).await.len(), 1);
        selesai(221).await;
        assert!(menit(252, false).await.is_empty() && menit(253, true).await.is_empty());
        // di luar jadwal dan hari libur
        catat(u.medan, "lambat", 500, None, None).await;
        assert!(menit(520, true).await.is_empty());
        sqlx::raw_sql("DELETE FROM gangguan_internet; INSERT INTO libur (nama, mulai, selesai) VALUES ('Cuti', '2026-12-18', '2026-12-18')").execute(&u.db).await.unwrap();
        catat(u.medan, "putus", 0, Some(20), Some(true)).await;
        assert!(menit(21, true).await.is_empty());
    }

    #[tokio::test]
    async fn panel_internet() {
        let u = siapkan().await;
        let kosong = panel(&u.db, u.medan, 420, JAM_10).await.unwrap();
        assert!(kosong.sekarang.is_none() && kosong.jam.is_empty() && kosong.gangguan.is_empty() && kosong.perangkat.is_none());
        // jam 08:xx dan 09:xx WIB diukur; 09:10–09:40 putus, 08:50 semalam–07:30 router mati, lambat sejak 09:45
        sqlx::raw_sql(
            r#"INSERT INTO jaringan_cabang (cabang_id, ukuran, diukur_at) VALUES (1, '{"router":{"kirim":5,"terima":5,"ms":0},"luar":{"kirim":10,"terima":8,"ms":300}}', '2026-12-18T02:58:00Z');
            INSERT INTO internet_per_jam VALUES (1, '2026-12-18T01:00:00Z', 600, 597, 1800, 60), (1, '2026-12-18T02:00:00Z', 200, 200, 6000, 20);
            INSERT INTO gangguan_internet (cabang_id, jenis, mulai, selesai, router) VALUES
              (1, 'putus', '2026-12-17T13:50:00Z', '2026-12-18T00:30:00Z', 0), (1, 'putus', '2026-12-18T02:10:00Z', '2026-12-18T02:40:00Z', 1),
              (1, 'putus', '2026-10-01T00:00:00Z', '2026-10-02T00:00:00Z', 1), (1, 'lambat', '2026-12-18T02:45:00Z', NULL, 1), (2, 'lambat', '2026-12-18T02:45:00Z', NULL, 1)"#,
        )
        .execute(&u.db)
        .await
        .unwrap();
        let p = panel(&u.db, u.medan, 420, JAM_10 - 60).await.unwrap();
        let s = p.sekarang.unwrap();
        assert_eq!((s.luar.as_deref(), s.router.as_deref(), s.lambat.unwrap().0.as_str()), (Some("300 ms dan 20% paket hilang"), Some("0 ms"), "18 Des 2026, 09:45"));
        assert_eq!(
            p.ringkas,
            [
                ("Putus, router menyala", "1 kali, total 30 menit".to_owned()),
                ("Putus, router mati", "1 kali, total 10 jam 40 menit".into()),
                ("Lambat", "1 kali, total 14 menit".into()),
                ("Rata-rata", "98 ms, 0,3% paket hilang".into())
            ]
        );
        assert_eq!(p.sejak, "Sejak 18 Des 2026");
        let g: Vec<_> = p.gangguan.iter().map(|g| (g.judul.as_str(), g.kapan.as_str())).collect();
        assert_eq!(
            g,
            [
                ("Lambat 14 menit", "sejak 18 Des 2026, 09:45"),
                ("Putus 30 menit", "18 Des 2026, 09:10–09:40"),
                ("Putus 10 jam 40 menit", "17 Des 2026, 20:50 – 18 Des 2026, 07:30")
            ]
        );
        // 24 kolom sampai jam 09 sekarang; skalanya jam tertinggi, 300 ms
        let jam: Vec<_> = p.jam.iter().map(|j| (j.keterangan.as_str(), j.persen, j.status)).collect();
        assert_eq!((jam.len(), jam[0], p.batas), (24, ("10:00 tidak diukur", 0, ""), (150, 50)));
        assert_eq!(jam[10], ("20:00 putus 10 menit", 0, "putus"));
        assert_eq!(jam[21..], [("07:00 putus 30 menit", 0, "putus"), ("08:00 30 ms, 0,5% paket hilang", 10, ""), ("09:00 300 ms, putus 30 menit, lambat 14 menit", 100, "putus")]);
        // penjaganya berhenti mengukur: riwayatnya tetap ada
        let p = panel(&u.db, u.medan, 420, JAM_10 + 600).await.unwrap();
        assert!(p.sekarang.is_none() && p.jam.len() == 24 && p.gangguan.len() == 3);
        assert_eq!(sedang_lambat(&u.db).await.unwrap()[&u.binjai], "09:45");
    }

    /// AC-27.6, AC-27.7
    #[tokio::test]
    async fn penjaga_dan_jaringan_lain() {
        let u = siapkan().await;
        for (nama, ip, mac) in [
            ("PENJAGA", "192.168.200.3, 172.27.208.1", "9C-00-00-00-00-03"),
            ("PC-1", "192.168.200.2", "9C-00-00-00-00-02"),
            ("KASIR-1", "192.168.0.11, 192.168.56.1", "9C-00-00-00-00-11"), // .56.1 = jaringan virtual, sama di semua PC
            ("KASIR-2", "fe80::1, 192.168.0.12, 192.168.56.1", "9C-00-00-00-00-12"),
            ("KASIR-3", "192.168.0.13", "9C-00-00-00-00-13"),
            ("GUDANG-1", "10.0.0.5", "9C-00-00-00-00-21"),
            ("GUDANG-2", "10.0.0.6", "9C-00-00-00-00-22"),
            ("LAPTOP", "192.168.43.7", "9C-00-00-00-00-31"),
        ] {
            let id = simpan(&u.db, &u.admin, None, &data(nama, u.medan)).await.unwrap();
            sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, ip_lokal, spek) VALUES (?1, ?1, 1, 'x', 'x', '1', ?2, ?3)")
                .bind(id)
                .bind(ip)
                .bind(json!({ "nic": [{ "nama": "x", "mac": mac }] }).to_string())
                .execute(&u.db)
                .await
                .unwrap();
        }
        sqlx::query("UPDATE aset SET penjaga = 1 WHERE nama = 'PENJAGA'").execute(&u.db).await.unwrap();
        // jaringan /29: .7 alamat broadcast-nya, dijawab Windows dengan MAC penjaga sendiri
        let alat = [(1, "18"), (2, "02"), (7, "03")].map(|(n, m)| Alat { ip: Ipv4Addr::new(192, 168, 200, n), mac: format!("9C-00-00-00-00-{m}"), port: vec![], nama: None });
        let p = Pindai { jaringan: Ipv4Addr::new(192, 168, 200, 0), router: None, alat: alat.to_vec() };
        simpan_temuan(&mut *u.db.acquire().await.unwrap(), u.medan, &p, crate::aset::sekarang(), None).await.unwrap();
        let p = temuan(&u.db, u.medan).await.unwrap().unwrap();
        assert_eq!(p.alat.iter().map(|a| a.ip.octets()[3]).collect::<Vec<_>>(), [1, 2]);

        let ada = |r: &str, n| (r.to_owned(), n);
        assert_eq!(jaringan_lain(&u.db, u.medan, p.jaringan).await.unwrap(), [ada("192.168.0.1–254", 3), ada("10.0.0.1–254", 2)]);
        assert!(jaringan_lain(&u.db, u.binjai, p.jaringan).await.unwrap().is_empty());
    }

    /// AC-27.4
    #[tokio::test]
    async fn dicocokkan_dengan_aset() {
        let u = siapkan().await;
        let alat = async |nama: &str, cabang, ip: &str, mac: Option<&str>| {
            let id = simpan(&u.db, &u.admin, None, &Data { jenis: "printer".into(), alamat_ip: ip.into(), ..data(nama, cabang) }).await.unwrap();
            sqlx::query("UPDATE aset SET mac = ? WHERE id = ?").bind(mac).bind(id).execute(&u.db).await.unwrap();
        };
        let pc = async |nama: &str, ip: &str, mac: &str, status: &str| {
            let id = simpan(&u.db, &u.admin, None, &data(nama, u.medan)).await.unwrap();
            sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, ip_lokal, spek, status_koneksi) VALUES (?1, ?1, 1, 'x', 'x', '1', ?2, ?3, ?4)")
                .bind(id)
                .bind(ip)
                .bind(json!({ "nic": [{ "nama": "x", "mac": mac }] }).to_string())
                .bind(status)
                .execute(&u.db)
                .await
                .unwrap();
        };
        alat("PRN-IP", u.medan, "10.0.0.10", None).await;
        alat("PRN-PINDAH", u.medan, "10.0.0.11", Some("AA-00-00-00-00-99")).await; // sekarang di .12
        alat("PRN-BINJAI", u.binjai, "10.0.0.13", None).await; // IP sama, cabang lain
        alat("PRN-DIPINJAM", u.binjai, "10.0.0.77", Some("AA-00-00-00-00-14")).await; // dari cabang lain di klien yang sama
        pc("PC-WIFI", "10.0.0.15", "AA-00-00-00-00-01", "online").await; // MAC WiFi-nya acak, tapi sedang melapor dari alamat itu
        pc("PC-MATI", "10.0.0.16", "AA-00-00-00-00-02", "offline").await; // alamatnya sudah dipakai perangkat lain
        pc("PC-LAN", "10.0.0.5, 172.16.0.5", "AA-00-00-00-00-17", "offline").await;
        let isi: [(u8, &str, &[u16], Option<&str>); 11] = [
            (1, "AA-00-00-00-00-AA", &[80], Some("RouterOS")),
            (10, "AA-00-00-00-00-10", &[], None),
            (11, "3A-00-00-00-00-11", &[], None),
            (12, "AA-00-00-00-00-99", &[], None),
            (13, "A8-00-00-00-00-13", &[37777], None),
            (14, "AA-00-00-00-00-14", &[], None),
            (15, "D2-00-00-00-00-15", &[], None),
            (16, "D2-00-00-00-00-16", &[], None),
            (17, "AA-00-00-00-00-17", &[], None),
            (18, "A8-00-00-00-00-18", &[80], None),
            (19, "A8-00-00-00-00-18", &[], None),
        ];
        let ip = |n| Ipv4Addr::new(10, 0, 0, n);
        let alat = isi.iter().map(|(n, mac, port, nama)| Alat { ip: ip(*n), mac: (*mac).into(), port: port.to_vec(), nama: nama.map(Into::into) }).collect();
        let p = Pindai { jaringan: ip(0), router: Some(ip(1)), alat };
        let hasil: Vec<(String, String, String)> = cocokkan(&u.db, u.medan, &p).await.unwrap().into_iter().map(|p| (p.ip, p.aset.map(|a| a.1).or(p.judul).unwrap_or_default(), p.petunjuk.join("; "))).collect();
        let hasil: Vec<(&str, &str, &str)> = hasil.iter().map(|(a, b, c)| (&a[7..], b.as_str(), c.as_str())).collect();
        assert_eq!(
            hasil,
            [
                ("1", "RouterOS", "Router; Port 80"),
                ("13", "CCTV", "Port 37777"),
                ("10", "PRN-IP", ""),
                ("11", "", "Kemungkinan HP, MAC-nya acak"),
                ("12", "PRN-PINDAH", ""),
                ("14", "PRN-DIPINJAM", ""),
                ("15", "PC-WIFI", ""),
                ("16", "", "Kemungkinan HP, MAC-nya acak"),
                ("17", "PC-LAN", ""),
                ("18", "", "Port 80"),
                ("19", "", ""),
            ]
        );
    }

    #[tokio::test]
    async fn perangkat_dikenali_dan_diikuti() {
        let u = siapkan().await;
        let alat = async |nama: &str, jenis: &str, ip: &str| simpan(&u.db, &u.admin, None, &Data { jenis: jenis.into(), alamat_ip: ip.into(), ..data(nama, u.medan) }).await.unwrap();
        let prn = alat("PRN-01", "printer", "192.168.1.50").await;
        let cam = alat("CCTV-01", "cctv", "192.168.1.51").await;
        let nas = alat("NAS-01", "lainnya", "192.168.1.52").await;
        // (akhir alamat, akhir MAC, port)
        let pindai = async |kini: i64, isi: &[(u8, u8, &[u16])]| {
            let ip = |n| Ipv4Addr::new(192, 168, 1, n);
            let alat = isi.iter().map(|(n, mac, port)| Alat { ip: ip(*n), mac: format!("AA-BB-CC-00-00-{mac:02X}"), port: port.to_vec(), nama: None }).collect();
            let mut tx = u.db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            simpan_temuan(&mut tx, u.medan, &Pindai { jaringan: ip(0), router: Some(ip(1)), alat }, kini, None).await.unwrap();
            tx.commit().await.unwrap();
        };
        // akhir alamat IP dan akhir MAC
        let isi = async |id: i64| -> (String, Option<String>) { sqlx::query_as("SELECT substr(alamat_ip, 11), substr(mac, 16) FROM aset WHERE id = ?").bind(id).fetch_one(&u.db).await.unwrap() };
        let ada = |ip: &str, mac: &str| (ip.to_owned(), (!mac.is_empty()).then(|| mac.to_owned()));
        let kini = crate::aset::sekarang();

        // AC-27.2: MAC dipelajari dari alamat yang sama. Yang jenisnya jelas beda, atau MAC-nya di beberapa alamat, tidak.
        pindai(kini, &[(1, 1, &[80]), (50, 0x50, &[9100]), (51, 0x51, &[9100]), (52, 9, &[]), (53, 9, &[])]).await;
        assert_eq!((isi(prn).await, isi(cam).await, isi(nas).await), (ada("50", "50"), ada("51", ""), ada("52", "")));
        pindai(kini, &[(50, 0x50, &[9100]), (51, 0x77, &[554]), (52, 0x52, &[])]).await;
        assert_eq!((isi(cam).await, isi(nas).await), (ada("51", "77"), ada("52", "52")));

        // AC-27.3: dua perangkat bertukar alamat, satu lagi muncul di dua alamat sekaligus (belum tentu pindah)
        pindai(kini, &[(50, 0x77, &[]), (51, 0x50, &[]), (52, 0x52, &[]), (60, 0x52, &[])]).await;
        assert_eq!((isi(prn).await, isi(cam).await, isi(nas).await), (ada("51", "50"), ada("50", "77"), ada("52", "52")));
        let audit: Vec<String> = sqlx::query_scalar("SELECT detail FROM audit_log WHERE aksi = 'agent.ubah_ip' ORDER BY id").fetch_all(&u.db).await.unwrap();
        assert_eq!(audit, [r#"{"alamat_ip":["192.168.1.50","192.168.1.51"]}"#, r#"{"alamat_ip":["192.168.1.51","192.168.1.50"]}"#]);

        // alamat diganti orang lewat form: MAC lama dilupakan, lalu dipelajari lagi dari pencarian terakhir
        let versi: i64 = sqlx::query_scalar("SELECT versi FROM aset WHERE id = ?").bind(prn).fetch_one(&u.db).await.unwrap();
        let ubah = |ip: &str, versi| Data { jenis: "printer".into(), alamat_ip: ip.into(), versi, ..data("PRN-01", u.medan) };
        simpan(&u.db, &u.admin, Some(prn), &ubah("192.168.1.99", versi)).await.unwrap();
        assert_eq!(isi(prn).await, ada("99", ""));
        simpan(&u.db, &u.admin, Some(prn), &ubah("192.168.1.51", versi + 1)).await.unwrap();
        assert_eq!(isi(prn).await, ada("51", "50"));

        // router yang menjawab untuk semua alamat kosong
        let mut penuh: Vec<(u8, u8, &[u16])> = (1..=200).map(|n| (n, 1, &[][..])).collect();
        penuh.push((201, 0xAB, &[]));
        pindai(kini, &penuh).await;
        let sisa: String = sqlx::query_scalar("SELECT group_concat(value ->> 'ip', ' ') FROM jaringan_cabang, json_each(temuan, '$.alat')").fetch_one(&u.db).await.unwrap();
        assert_eq!(sisa, "192.168.1.1 192.168.1.201");

        // AC-27.1: kapan penjaga diminta mencari
        let perlu = async |detik: i64| perlu_pindai(&mut *u.db.acquire().await.unwrap(), u.medan, kini + detik).await.unwrap();
        assert!(!perlu(PINDAI_RUTIN).await && perlu(PINDAI_RUTIN + 1).await);
        sqlx::query("UPDATE aset SET cek_status = 'offline' WHERE id = ?").bind(prn).execute(&u.db).await.unwrap();
        assert!(!perlu(PINDAI_HILANG).await && perlu(PINDAI_HILANG + 1).await);
        sqlx::query("UPDATE jaringan_cabang SET diminta_at = dipindai_at").execute(&u.db).await.unwrap();
        assert!(perlu(0).await);
        assert!(perlu_pindai(&mut *u.db.acquire().await.unwrap(), u.binjai, kini).await.unwrap()); // belum pernah
    }
}
