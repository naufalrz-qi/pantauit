//! Membaca kondisi PC ini untuk laporan (BR-20).

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use pantauit_shared::{Disk, Drive, JenisDisk, Kesehatan, Laporan, MAKS_DISK, MAKS_DRIVE, MAKS_HOSTNAME, MAKS_IP, MAKS_TEKS};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sysinfo::{DiskRefreshKind, Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, Product, System};
use wmi::{WMIConnection, WMIResult};

use crate::{VERSI, log, system32};

/// AC-12.7: kesehatan disk dibaca paling sering sekali per 60 menit.
const JEDA_DISK: Duration = Duration::from_secs(3600);
const STORAGE: &str = r"ROOT\Microsoft\Windows\Storage";

fn potong(s: &str, maks: usize) -> String {
    s.trim().chars().take(maks).collect()
}

/// Yang tidak berubah selama agent menyala.
pub struct Identitas {
    pub hostname: String,
    pub nomor_seri: Option<String>,
    pub os: String,
}

impl Identitas {
    pub fn baca() -> Self {
        Identitas {
            hostname: potong(&System::host_name().unwrap_or_default(), MAKS_HOSTNAME),
            // sama dengan Win32_BIOS.SerialNumber, dibaca langsung dari tabel SMBIOS tanpa WMI
            nomor_seri: Product::serial_number().ok().map(|s| potong(&s, MAKS_TEKS)).filter(|s| !s.is_empty()),
            os: potong(&nama_os(), MAKS_TEKS),
        }
    }
}

/// "Windows 11 Pro 23H2"
fn nama_os() -> String {
    let nama = System::long_os_version().unwrap_or_else(|_| "Windows".into());
    let hasil = system32("reg.exe").args(["query", r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "/v", "DisplayVersion"]).output();
    let teks = hasil.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    match teks.split_once("REG_SZ") {
        Some((_, versi)) => format!("{nama} {}", versi.trim()),
        None => nama, // Windows Server 2016/2019 tidak punya nilai ini
    }
}

pub struct Kondisi {
    identitas: Identitas,
    sistem: System,
    disk: Vec<Disk>,
    disk_dibaca: Option<Instant>,
    /// huruf drive tetap yang terakhir terlihat, dan yang ternyata disk eksternal
    terlihat: BTreeSet<char>,
    eksternal: BTreeSet<char>,
}

impl Kondisi {
    pub fn baru() -> Self {
        let mut sistem = System::new().expect("sysinfo hanya gagal di OS yang tidak didukung");
        sistem.refresh_cpu_usage(); // titik awal; CPU dihitung dari selisih dua bacaan
        thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_secs(1)));
        Kondisi { identitas: Identitas::baca(), sistem, disk: Vec::new(), disk_dibaca: None, terlihat: BTreeSet::new(), eksternal: BTreeSet::new() }
    }

    pub fn laporan(&mut self) -> Laporan {
        self.sistem.refresh_cpu_usage(); // rata-rata sejak laporan sebelumnya
        self.sistem.refresh_memory();
        if self.disk_dibaca.is_none_or(|t| t.elapsed() >= JEDA_DISK) {
            self.disk_dibaca = Some(Instant::now());
            // AC-12.8: gagal = disk kosong, laporan tetap jalan
            self.disk = dari_windows(baca_disk).unwrap_or_else(|e| {
                log(&format!("Kesehatan disk tidak bisa dibaca: {e}"));
                Vec::new()
            });
        }
        let total = self.sistem.total_memory();
        Laporan {
            hostname: self.identitas.hostname.clone(),
            nomor_seri: self.identitas.nomor_seri.clone(),
            os: self.identitas.os.clone(),
            ip_lokal: ip_lokal(),
            uptime_detik: System::uptime().ok().map(|s| s as i64),
            versi_agent: VERSI.into(),
            cpu_persen: Some((self.sistem.global_cpu_usage().round() as i64).clamp(0, 100)),
            ram_persen: (total > 0).then(|| (self.sistem.used_memory() * 100 / total.max(1)) as i64),
            ram_total_mb: (total > 0).then_some((total / 1_048_576) as i64),
            drive: self.drive(),
            disk: self.disk.clone(),
        }
    }

    /// Drive lokal tetap. Hardisk USB dilaporkan Windows sebagai drive tetap juga, jadi disaring lewat jenis bus (EC-25).
    fn drive(&mut self) -> Vec<Drive> {
        let mut drive: Vec<Drive> = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_storage())
            .iter()
            .flat_map(|d| d.iter())
            .filter(|d| !d.is_removable() && d.total_space() > 0)
            .filter_map(|d| {
                Some(Drive {
                    huruf: huruf_drive(d.mount_point())?,
                    total_gb: (d.total_space() >> 30) as i64,
                    sisa_persen: ((d.available_space() as u128 * 100 / d.total_space() as u128) as i64).min(100),
                })
            })
            .collect();
        let terlihat: BTreeSet<char> = drive.iter().map(|d| d.huruf).collect();
        // ditanyakan ulang hanya jika ada drive yang muncul atau hilang
        if terlihat != self.terlihat {
            match dari_windows(baca_eksternal) {
                Ok(e) => (self.eksternal, self.terlihat) = (e, terlihat),
                Err(e) => log(&format!("Jenis drive tidak bisa dibaca: {e}")), // dicoba lagi di laporan berikutnya
            }
        }
        drive.retain(|d| !self.eksternal.contains(&d.huruf));
        drive.sort_by_key(|d| d.huruf);
        drive.dedup_by_key(|d| d.huruf);
        drive.truncate(MAKS_DRIVE);
        drive
    }
}

/// `C:\` → 'C'. Volume yang dipasang di folder tidak punya huruf.
fn huruf_drive(p: &Path) -> Option<char> {
    let mut c = p.to_str()?.trim_end_matches('\\').chars();
    match (c.next()?, c.next(), c.next()) {
        (h, Some(':'), None) if h.is_ascii_alphabetic() => Some(h.to_ascii_uppercase()),
        _ => None,
    }
}

/// IPv4 yang dipakai di jaringan; loopback dan 169.254.x.x dilewati.
fn ip_lokal() -> Vec<IpAddr> {
    let semua: BTreeSet<IpAddr> = Networks::new_with_refreshed_list().iter().flat_map(|n| n.values()).flat_map(|n| n.ip_networks()).map(|i| i.addr).collect();
    semua.into_iter().filter(|ip| matches!(ip, IpAddr::V4(v) if !v.is_loopback() && !v.is_link_local() && !v.is_unspecified())).take(MAKS_IP).collect()
}

// ---------- WMI: kesehatan disk ----------

/// Jalankan `baca` di thread lain. WMI yang macet tidak boleh menahan laporan.
fn dari_windows<T: Send + 'static>(baca: fn() -> WMIResult<T>) -> Result<T, String> {
    static SIBUK: AtomicBool = AtomicBool::new(false);
    if SIBUK.swap(true, Ordering::SeqCst) {
        return Err("bacaan sebelumnya belum dijawab Windows".into());
    }
    let (kirim, terima) = mpsc::channel();
    thread::spawn(move || {
        let hasil = baca();
        SIBUK.store(false, Ordering::SeqCst);
        let _ = kirim.send(hasil);
    });
    match terima.recv_timeout(Duration::from_secs(30)) {
        Ok(h) => h.map_err(|e| e.to_string()),
        Err(_) => Err("Windows tidak menjawab dalam 30 detik".into()),
    }
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_PhysicalDisk", rename_all = "PascalCase")]
struct DiskFisik {
    #[serde(rename = "__Path")]
    path: String,
    friendly_name: Option<String>,
    media_type: Option<i64>,
    health_status: Option<i64>,
    bus_type: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_StorageReliabilityCounter", rename_all = "PascalCase")]
struct Penghitung {
    temperature: Option<i64>,
    wear: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_PhysicalDiskToStorageReliabilityCounter")]
struct DiskKePenghitung {}

#[derive(Deserialize)]
#[serde(rename = "MSFT_Partition", rename_all = "PascalCase")]
struct Partisi {
    disk_number: Option<i64>,
    drive_letter: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_Disk", rename_all = "PascalCase")]
struct DiskLogis {
    number: Option<i64>,
    bus_type: Option<i64>,
}

fn baca_disk() -> WMIResult<Vec<Disk>> {
    let wmi = WMIConnection::with_namespace_path(STORAGE)?;
    let fisik: Vec<DiskFisik> = wmi.query()?;
    let mut disk: Vec<Disk> = fisik
        .into_iter()
        .map(|d| {
            // banyak disk (RAID, USB, VM) memang tidak punya penghitung ini (EC-24)
            let p: Option<Penghitung> = ambil(wmi.associators::<Penghitung, DiskKePenghitung>(&d.path), d.friendly_name.as_deref());
            nilai_disk(&d, p)
        })
        .collect();
    disk.sort_by(|a, b| a.model.cmp(&b.model));
    disk.truncate(MAKS_DISK);
    Ok(disk)
}

fn ambil<T: DeserializeOwned>(hasil: WMIResult<Vec<T>>, disk: Option<&str>) -> Option<T> {
    match hasil {
        Ok(v) => v.into_iter().next(),
        Err(e) => {
            log(&format!("Suhu disk {} tidak bisa dibaca: {e}", disk.unwrap_or("?")));
            None
        }
    }
}

/// Terjemahkan nilai Windows ke BR-20.
fn nilai_disk(d: &DiskFisik, p: Option<Penghitung>) -> Disk {
    let jenis = match d.media_type {
        Some(3) => JenisDisk::Hdd,
        Some(4) => JenisDisk::Ssd,
        _ => JenisDisk::Lain,
    };
    // 0 berarti Windows tidak tahu suhunya
    let suhu_c = p.as_ref().and_then(|p| p.temperature).filter(|t| (1..=200).contains(t));
    let kesehatan = match d.health_status {
        Some(1) => Kesehatan::Peringatan,
        Some(2) => Kesehatan::Rusak,
        // Disk RAID, USB, dan mesin virtual selalu disebut "Healthy" walau Windows tidak bisa memeriksanya.
        // Dipercaya hanya jika disknya tersambung langsung (ATA 3, SATA 11, NVMe 17) atau bisa dibaca suhunya.
        Some(0) if matches!(d.bus_type, Some(3 | 11 | 17)) || suhu_c.is_some() => Kesehatan::Sehat,
        _ => Kesehatan::TidakDiketahui,
    };
    let model = potong(d.friendly_name.as_deref().unwrap_or_default(), MAKS_TEKS);
    Disk {
        model: if model.is_empty() { "Tanpa nama".into() } else { model },
        jenis,
        kesehatan,
        suhu_c,
        // hardisk selalu dilaporkan aus 0, jadi hanya berarti untuk SSD
        aus_persen: p.and_then(|p| p.wear).filter(|w| jenis == JenisDisk::Ssd && (0..=100).contains(w)),
    }
}

/// Huruf drive yang ada di disk eksternal: FireWire 4, USB 7, kartu SD 12.
fn baca_eksternal() -> WMIResult<BTreeSet<char>> {
    let wmi = WMIConnection::with_namespace_path(STORAGE)?;
    let bus: HashMap<i64, i64> = wmi.query::<DiskLogis>()?.into_iter().filter_map(|d| Some((d.number?, d.bus_type?))).collect();
    let partisi: Vec<Partisi> = wmi.query()?;
    Ok(partisi
        .into_iter()
        .filter(|p| p.disk_number.and_then(|n| bus.get(&n)).is_some_and(|b| matches!(b, 4 | 7 | 12)))
        .filter_map(|p| p.drive_letter?.chars().next())
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect())
}

#[cfg(test)]
mod tes {
    use super::*;

    fn fisik(media: i64, sehat: i64, bus: i64) -> DiskFisik {
        DiskFisik { path: String::new(), friendly_name: Some(" Samsung SSD 870 EVO ".into()), media_type: Some(media), health_status: Some(sehat), bus_type: Some(bus) }
    }
    fn hitung(t: i64, w: i64) -> Option<Penghitung> {
        Some(Penghitung { temperature: Some(t), wear: Some(w) })
    }

    #[test]
    fn kesehatan_disk() {
        let d = nilai_disk(&fisik(4, 0, 11), hitung(38, 12));
        assert_eq!((d.model.as_str(), d.jenis, d.kesehatan, d.suhu_c, d.aus_persen), ("Samsung SSD 870 EVO", JenisDisk::Ssd, Kesehatan::Sehat, Some(38), Some(12)));
        // hardisk: aus tidak berarti; suhu 0 = tidak diketahui
        let d = nilai_disk(&fisik(3, 1, 11), hitung(0, 0));
        assert_eq!((d.jenis, d.kesehatan, d.suhu_c, d.aus_persen), (JenisDisk::Hdd, Kesehatan::Peringatan, None, None));
        // AC-14.3, EC-24: di balik RAID (8), USB (7), atau mesin virtual (10)
        for bus in [7, 8, 10] {
            assert_eq!(nilai_disk(&fisik(0, 0, bus), None).kesehatan, Kesehatan::TidakDiketahui);
        }
        assert_eq!(nilai_disk(&fisik(4, 0, 8), hitung(40, 1)).kesehatan, Kesehatan::Sehat);
        assert_eq!(nilai_disk(&fisik(4, 2, 8), None).kesehatan, Kesehatan::Rusak);
        assert_eq!(nilai_disk(&fisik(4, 5, 11), None).kesehatan, Kesehatan::TidakDiketahui);
        assert_eq!(nilai_disk(&DiskFisik { friendly_name: None, ..fisik(4, 0, 11) }, None).model, "Tanpa nama");
    }

    #[test]
    fn huruf() {
        let h = |p: &str| huruf_drive(Path::new(p));
        assert_eq!((h(r"C:\"), h(r"d:\"), h(r"C:\mnt\data\"), h("")), (Some('C'), Some('D'), None, None));
    }

    /// Membaca PC sungguhan: apa pun isinya, server harus mau menerimanya.
    #[test]
    fn laporan_diterima_server() {
        let mut k = Kondisi::baru();
        let l = k.laporan();
        assert_eq!(l.periksa(), Ok(()));
        assert!(serde_json::to_vec(&l).unwrap().len() < pantauit_shared::BATAS_BODY);
        assert!(l.drive.iter().any(|d| d.huruf == 'C'));
        // AC-12.7: bacaan disk kedua memakai hasil yang sama
        let t = k.disk_dibaca;
        k.laporan();
        assert_eq!(k.disk_dibaca, t);
    }

    #[test]
    fn wmi_error_tidak_menggagalkan() {
        // AC-12.8
        let e = dari_windows(|| WMIConnection::with_namespace_path(r"ROOT\TidakAda").map(|_| ()));
        assert!(e.is_err());
    }
}
