//! Format JSON antara agent dan server (FR-05, FR-06, FR-19, FR-26, FR-27, BR-20), beserta batas isinya.

use std::net::{IpAddr, Ipv4Addr};

use serde::{Deserialize, Serialize};

/// Ukuran maksimal satu request agent (FR-06). Laporan biasa di bawah 10 KB; hasil memindai 254 perangkat (FR-27) sekitar 40 KB.
pub const BATAS_BODY: usize = 64 * 1024;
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
/// FR-19: alamat yang dicek satu penjaga cabang. 100 alamat = 1,8 KB, jadi laporannya tetap jauh di bawah `BATAS_BODY`.
pub const MAKS_CEK: usize = 100;
/// FR-26: gangguan yang diingat agent selama server belum bisa dihubungi
pub const MAKS_PUTUS: usize = 100;
/// FR-27: sekali memindai = .1 sampai .254 di jaringan penjaga
pub const MAKS_ALAT: usize = 254;

/// EC-03: nomor seri bawaan pabrik PC rakitan dan mesin virtual, sama di banyak PC.
const SERI_SAMPAH: [&str; 7] = ["TO BE FILLED BY O.E.M.", "DEFAULT STRING", "SYSTEM SERIAL NUMBER", "0", "NONE", "NOT SPECIFIED", "NOT APPLICABLE"];

/// BR-10 + EC-03: huruf besar, tanpa spasi di ujung; nomor seri sampah dianggap kosong.
pub fn bersihkan_seri(s: Option<&str>) -> Option<String> {
    let s = s?.trim().to_uppercase();
    (!s.is_empty() && !SERI_SAMPAH.contains(&s.as_str())).then_some(s)
}

/// FR-21: nomor seri RAM dan disk. Selain isian pabrik, "00000000" dan "SerNum0" (BIOS lama) juga dianggap kosong.
pub fn bersihkan_seri_komponen(s: Option<&str>) -> Option<String> {
    let s = bersihkan_seri(s)?;
    let mut huruf = s.chars().filter(|c| c.is_ascii_alphanumeric());
    let pertama = huruf.next()?;
    (huruf.any(|c| c != pertama) && s != "UNKNOWN" && !s.starts_with("SERNUM")).then_some(s)
}

/// ID RustDesk: angka ("123456789") atau nama buatan sendiri. Dipakai menyusun tautan, jadi karakter lain ditolak.
pub fn id_rustdesk_sah(s: &str) -> bool {
    (6..=32).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

/// BR-23: hanya alamat jaringan lokal (10.x, 172.16-31.x, 192.168.x). Diperiksa server saat aset disimpan dan
/// sekali lagi oleh agent, jadi server yang dibobol pun tidak bisa menyuruh agent menghubungi internet.
pub fn boleh_dicek(ip: Ipv4Addr) -> bool {
    ip.is_private()
}

/// Balasan 200 dari `/api/agent/lapor` untuk penjaga cabang (FR-19); agent lain dibalas 204 tanpa isi.
#[derive(Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Tugas {
    pub cek: Vec<Ipv4Addr>,
    /// FR-27: pindai jaringannya sendiri. Hanya ditulis saat diminta, karena agent Linux sebelum 1.3.0 hanya mengenali
    /// balasan yang isinya `cek` saja.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pindai: bool,
}

/// Hasil mengecek alamat di `Tugas` yang terakhir diterima. Yang tidak bisa dicek tidak masuk keduanya.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct HasilCek {
    pub hidup: Vec<Ipv4Addr>,
    pub mati: Vec<Ipv4Addr>,
}

/// Hasil beberapa ping ke satu tujuan.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
pub struct Ping {
    pub kirim: i64,
    pub terima: i64,
    /// rata-rata waktu tanggap; kosong jika tidak ada yang dijawab
    pub ms: Option<i64>,
}

impl Ping {
    pub fn hilang_persen(&self) -> i64 {
        (self.kirim - self.terima) * 100 / self.kirim.max(1)
    }

    fn periksa(&self) -> bool {
        (1..=100).contains(&self.kirim) && (0..=self.kirim).contains(&self.terima) && self.ms.is_some() == (self.terima > 0) && self.ms.is_none_or(|m| (0..=60_000).contains(&m))
    }
}

/// FR-26: koneksi cabang, diukur penjaganya sebelum tiap laporan.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct Internet {
    /// kosong jika router tidak ketemu, atau memang tidak pernah menjawab ping
    pub router: Option<Ping>,
    /// ke internet; kosong jika ping-nya tidak pernah dijawab, biasanya karena diblokir di jaringan itu
    pub luar: Option<Ping>,
    /// yang selesai sejak laporan terakhir diterima server
    #[serde(default)]
    pub putus: Vec<Putus>,
}

/// Internet sempat putus. Waktunya "sekian detik sebelum laporan ini", karena jam perangkat tidak dipercaya (EC-06).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Putus {
    pub mulai: i64,
    pub selesai: i64,
    /// router menjawab saat putusnya mulai; kosong = tidak diketahui
    pub router: Option<bool>,
}

impl Internet {
    fn periksa(&self) -> Result<(), &'static str> {
        let putus_sah = |p: &Putus| (0..=p.mulai).contains(&p.selesai) && p.mulai <= 366 * 86_400;
        if ![self.router, self.luar].iter().flatten().all(Ping::periksa) || self.putus.len() > MAKS_PUTUS || !self.putus.iter().all(putus_sah) {
            return Err("isi internet tidak valid");
        }
        Ok(())
    }
}

/// FR-27: perangkat yang menjawab di jaringan penjaga cabang.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Pindai {
    /// "192.168.1.0": yang dipindai .1 sampai .254
    pub jaringan: Ipv4Addr,
    pub router: Option<Ipv4Addr>,
    pub alat: Vec<Alat>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Alat {
    pub ip: Ipv4Addr,
    /// "AA-BB-CC-DD-EE-FF"
    pub mac: String,
    /// yang terbuka dari daftar port di agent; server yang menebak jenisnya
    #[serde(default)]
    pub port: Vec<u16>,
    /// judul halaman web perangkat itu, misalnya "HP LaserJet M402n"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nama: Option<String>,
}

/// "AA-BB-CC-DD-EE-FF"
pub fn mac_sah(s: &str) -> bool {
    s.len() == 17 && s.bytes().enumerate().all(|(i, c)| if i % 3 == 2 { c == b'-' } else { c.is_ascii_digit() || (b'A'..=b'F').contains(&c) })
}

impl Pindai {
    fn periksa(&self) -> Result<(), &'static str> {
        let alat_sah = |a: &Alat| boleh_dicek(a.ip) && mac_sah(&a.mac) && a.port.len() <= 16 && a.nama.as_deref().is_none_or(|n| (1..=MAKS_TEKS).contains(&panjang(n)));
        if !boleh_dicek(self.jaringan) || self.alat.len() > MAKS_ALAT || !self.alat.iter().all(alat_sah) {
            return Err("isi pindai tidak valid");
        }
        Ok(())
    }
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
    /// "C" di Windows; di OS lain tempat pasangnya, misalnya "/home"
    pub huruf: String,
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
    /// FR-21. Kosong untuk disk USB (EC-25): yang tanpa nomor seri tidak dicatat sebagai komponen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nomor_seri: Option<String>,
}

/// Satu keping RAM.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct Ram {
    pub kapasitas_mb: i64,
    pub kecepatan_mhz: Option<i64>,
    /// "Kingston KF3200C16D4/8GX"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nama: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nomor_seri: Option<String>,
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
    /// ID RustDesk, jika terpasang
    pub rustdesk: Option<String>,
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
        let ram_sah = |r: &Ram| {
            (1..=4_194_304).contains(&r.kapasitas_mb)
                && r.kecepatan_mhz.is_none_or(|k| (1..=100_000).contains(&k))
                && [&r.nama, &r.nomor_seri].iter().all(|t| t.as_deref().is_none_or(teks_sah))
        };
        let nic_sah = |n: &Nic| teks_sah(&n.nama) && (1..=32).contains(&panjang(&n.mac));
        if !jumlah(self.cpu_core) || !jumlah(self.cpu_thread) || !self.ram.iter().all(ram_sah) || !self.nic.iter().all(nic_sah) {
            return Err("isi spek tidak valid");
        }
        if !self.rustdesk.as_deref().is_none_or(id_rustdesk_sah) {
            return Err("id rustdesk tidak valid");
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
    /// FR-19; tidak ada dari agent lama dan Android
    #[serde(default)]
    pub cek: HasilCek,
    /// FR-26: hanya dari penjaga cabang. Agent yang mengirim ini juga bisa memindai (FR-27).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internet: Option<Internet>,
    /// FR-27: hanya di laporan setelah diminta lewat `Tugas`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pindai: Option<Pindai>,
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
        if !self.drive.iter().all(|d| (1..=MAKS_TEKS).contains(&panjang(&d.huruf)) && d.total_gb >= 0 && persen(d.sisa_persen)) {
            return Err("isi drive tidak valid");
        }
        let disk_sah = |d: &Disk| {
            (1..=MAKS_TEKS).contains(&panjang(&d.model))
                && d.suhu_c.is_none_or(|s| (-50..=200).contains(&s))
                && d.aus_persen.is_none_or(persen)
                && d.total_gb.is_none_or(|g| g >= 0)
                && d.nomor_seri.as_deref().is_none_or(|s| (1..=MAKS_TEKS).contains(&panjang(s)))
        };
        if !self.disk.iter().all(disk_sah) {
            return Err("isi disk tidak valid");
        }
        if self.cek.hidup.len() + self.cek.mati.len() > MAKS_CEK {
            return Err("cek maksimal 100 alamat");
        }
        self.internet.as_ref().map_or(Ok(()), Internet::periksa)?;
        self.pindai.as_ref().map_or(Ok(()), Pindai::periksa)?;
        self.spek.as_ref().map_or(Ok(()), Spek::periksa)
    }
}
