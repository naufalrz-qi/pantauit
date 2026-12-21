//! Format JSON antara agent dan server (FR-05, FR-06, BR-20), beserta batas isinya.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// Ukuran maksimal satu request agent (FR-06).
pub const BATAS_BODY: usize = 8 * 1024;
pub const MAKS_HOSTNAME: usize = 63;
/// os, nomor seri, dan model disk
pub const MAKS_TEKS: usize = 100;
pub const MAKS_VERSI: usize = 20;
pub const MAKS_IP: usize = 16;
pub const MAKS_DRIVE: usize = 26;
pub const MAKS_DISK: usize = 16;
pub const MAKS_RAM: usize = 16;
pub const MAKS_GPU: usize = 4;
pub const MAKS_NIC: usize = 8;

/// EC-03: nomor seri bawaan pabrik PC rakitan, sama di banyak PC.
const SERI_SAMPAH: [&str; 5] = ["TO BE FILLED BY O.E.M.", "DEFAULT STRING", "SYSTEM SERIAL NUMBER", "0", "NONE"];

/// BR-10 + EC-03: huruf besar, tanpa spasi di ujung; nomor seri sampah dianggap kosong.
pub fn bersihkan_seri(s: Option<&str>) -> Option<String> {
    let s = s?.trim().to_uppercase();
    (!s.is_empty() && !SERI_SAMPAH.contains(&s.as_str())).then_some(s)
}

/// Isi `POST /api/agent/daftar`
#[derive(Debug, Deserialize, Serialize)]
pub struct Pendaftaran {
    pub kode: String,
    pub hostname: String,
    #[serde(default)]
    pub nomor_seri: Option<String>,
    pub os: String,
    pub versi_agent: String,
    /// Token dari pemasangan sebelumnya di PC yang sama. Dipakai mengenali PC tanpa nomor seri (EC-03).
    #[serde(default)]
    pub token_lama: Option<String>,
}

/// Balasan 201 dari `/api/agent/daftar`
#[derive(Deserialize, Serialize)]
pub struct Terdaftar {
    pub token: String,
}

/// Balasan selain 2xx
#[derive(Deserialize, Serialize)]
pub struct Galat {
    pub error: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Drive {
    pub huruf: char,
    pub total_gb: i64,
    pub sisa_persen: i64,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum JenisDisk {
    Ssd,
    Hdd,
    Lain,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Kesehatan {
    Sehat,
    Peringatan,
    Rusak,
    TidakDiketahui,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Disk {
    pub model: String,
    pub jenis: JenisDisk,
    pub kesehatan: Kesehatan,
    pub suhu_c: Option<i64>,
    pub aus_persen: Option<i64>,
    /// kosong dari agent 1.0.0
    #[serde(default)]
    pub total_gb: Option<i64>,
}

/// Satu keping RAM.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Ram {
    pub kapasitas_mb: i64,
    pub kecepatan_mhz: Option<i64>,
}

/// Kartu jaringan fisik.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Nic {
    pub nama: String,
    /// "AA-BB-CC-DD-EE-FF"
    pub mac: String,
}

/// FR-15: spesifikasi PC, dibaca agent paling sering sekali per 60 menit. Semua isi boleh kosong
/// (PC rakitan sering tidak mengisi pabrikan/model, mesin virtual tidak punya keping RAM).
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Spek {
    pub pabrikan: Option<String>,
    pub model: Option<String>,
    /// "ASRock B450M Pro4"
    pub motherboard: Option<String>,
    /// "P4.30, 2023-05-15"
    pub bios: Option<String>,
    pub cpu: Option<String>,
    pub cpu_core: Option<i64>,
    pub cpu_thread: Option<i64>,
    pub ram: Vec<Ram>,
    pub gpu: Vec<String>,
    /// "64-bit, build 19045"
    pub os_build: Option<String>,
    pub nic: Vec<Nic>,
}

impl Spek {
    fn periksa(&self) -> Result<(), &'static str> {
        let teks = [&self.pabrikan, &self.model, &self.motherboard, &self.bios, &self.cpu, &self.os_build];
        let teks_sah = |s: &str| (1..=MAKS_TEKS).contains(&panjang(s));
        if !teks.iter().all(|t| t.as_deref().is_none_or(teks_sah)) || !self.gpu.iter().all(|g| teks_sah(g)) {
            return Err("teks spek harus 1-100 karakter");
        }
        if self.ram.len() > MAKS_RAM || self.gpu.len() > MAKS_GPU || self.nic.len() > MAKS_NIC {
            return Err("spek: ram maksimal 16, gpu 4, nic 8");
        }
        let jumlah = |n: Option<i64>| n.is_none_or(|n| (1..=4096).contains(&n));
        let ram_sah = |r: &Ram| (1..=4_194_304).contains(&r.kapasitas_mb) && r.kecepatan_mhz.is_none_or(|k| (1..=100_000).contains(&k));
        let nic_sah = |n: &Nic| teks_sah(&n.nama) && (1..=32).contains(&panjang(&n.mac));
        if !jumlah(self.cpu_core) || !jumlah(self.cpu_thread) || !self.ram.iter().all(ram_sah) || !self.nic.iter().all(nic_sah) {
            return Err("isi spek tidak valid");
        }
        Ok(())
    }
}

/// Isi `POST /api/agent/lapor`
#[derive(Debug, Deserialize, Serialize)]
pub struct Laporan {
    pub hostname: String,
    #[serde(default)]
    pub nomor_seri: Option<String>,
    pub os: String,
    #[serde(default)]
    pub ip_lokal: Vec<IpAddr>,
    pub uptime_detik: Option<i64>,
    pub versi_agent: String,
    /// rata-rata sejak laporan sebelumnya
    pub cpu_persen: Option<i64>,
    pub ram_persen: Option<i64>,
    pub ram_total_mb: Option<i64>,
    #[serde(default)]
    pub drive: Vec<Drive>,
    #[serde(default)]
    pub disk: Vec<Disk>,
    /// kosong dari agent 1.0.0, dan saat Windows tidak menjawab; server lalu menyimpan yang lama
    #[serde(default)]
    pub spek: Option<Spek>,
}

fn panjang(s: &str) -> usize {
    s.chars().count()
}

fn cek_identitas(hostname: &str, seri: Option<&str>, os: &str, versi: &str) -> Result<(), &'static str> {
    if !(1..=MAKS_HOSTNAME).contains(&panjang(hostname)) {
        return Err("hostname harus 1-63 karakter");
    }
    if !(1..=MAKS_TEKS).contains(&panjang(os)) {
        return Err("os harus 1-100 karakter");
    }
    if !(1..=MAKS_VERSI).contains(&panjang(versi)) {
        return Err("versi_agent harus 1-20 karakter");
    }
    if seri.is_some_and(|s| panjang(s) > MAKS_TEKS) {
        return Err("nomor_seri maksimal 100 karakter");
    }
    Ok(())
}

impl Pendaftaran {
    pub fn periksa(&self) -> Result<(), &'static str> {
        cek_identitas(&self.hostname, self.nomor_seri.as_deref(), &self.os, &self.versi_agent)
    }
}

impl Laporan {
    /// BR-20
    pub fn periksa(&self) -> Result<(), &'static str> {
        cek_identitas(&self.hostname, self.nomor_seri.as_deref(), &self.os, &self.versi_agent)?;
        let persen = |n: i64| (0..=100).contains(&n);
        if self.ip_lokal.len() > MAKS_IP {
            return Err("ip_lokal maksimal 16");
        }
        if self.uptime_detik.is_some_and(|n| n < 0) || self.ram_total_mb.is_some_and(|n| n <= 0) {
            return Err("uptime_detik atau ram_total_mb tidak valid");
        }
        if !self.cpu_persen.is_none_or(persen) || !self.ram_persen.is_none_or(persen) {
            return Err("cpu_persen dan ram_persen harus 0-100");
        }
        if self.drive.len() > MAKS_DRIVE || self.disk.len() > MAKS_DISK {
            return Err("drive maksimal 26, disk maksimal 16");
        }
        if !self.drive.iter().all(|d| d.huruf.is_ascii_uppercase() && d.total_gb >= 0 && persen(d.sisa_persen)) {
            return Err("isi drive tidak valid");
        }
        let disk_sah = |d: &Disk| {
            (1..=MAKS_TEKS).contains(&panjang(&d.model))
                && d.suhu_c.is_none_or(|s| (-50..=200).contains(&s))
                && d.aus_persen.is_none_or(persen)
                && d.total_gb.is_none_or(|g| g >= 0)
        };
        if !self.disk.iter().all(disk_sah) {
            return Err("isi disk tidak valid");
        }
        self.spek.as_ref().map_or(Ok(()), Spek::periksa)
    }
}
