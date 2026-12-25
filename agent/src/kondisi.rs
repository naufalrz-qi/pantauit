//! Membaca kondisi PC ini untuk laporan (BR-20).

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::{env, process::Command, thread};
use std::time::{Duration, Instant};

use pantauit_shared::{
    Disk, Drive, JenisDisk, Kesehatan, Laporan, MAKS_DISK, MAKS_DRIVE, MAKS_GPU, MAKS_HOSTNAME, MAKS_IP, MAKS_NIC, MAKS_RAM, MAKS_TEKS, Nic, Ram, Spek,
    id_rustdesk_sah,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sysinfo::{DiskRefreshKind, Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, Product, System};
use wmi::{WMIConnection, WMIResult};

use crate::{VERSI, log, system32};

/// AC-12.7: kesehatan disk (dan spesifikasi, FR-15) dibaca paling sering sekali per 60 menit.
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
    spek: Option<Spek>,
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
        Kondisi {
            identitas: Identitas::baca(),
            sistem,
            disk: Vec::new(),
            spek: None,
            disk_dibaca: None,
            terlihat: BTreeSet::new(),
            eksternal: BTreeSet::new(),
        }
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
            // gagal = tidak dikirim, server menyimpan spesifikasi yang lama
            self.spek = dari_windows(baca_spek).map_err(|e| log(&format!("Spesifikasi tidak bisa dibaca: {e}"))).ok();
            if let Some(s) = &mut self.spek {
                s.rustdesk = rustdesk();
            }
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
            spek: self.spek.clone(),
            // diisi `melapor`
            cek: Default::default(),
            internet: None,
            pindai: None,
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
                    huruf: huruf_drive(d.mount_point())?.to_string(),
                    total_gb: (d.total_space() >> 30) as i64,
                    sisa_persen: ((d.available_space() as u128 * 100 / d.total_space() as u128) as i64).min(100),
                })
            })
            .collect();
        let huruf = |d: &Drive| d.huruf.chars().next().unwrap_or_default();
        let terlihat: BTreeSet<char> = drive.iter().map(huruf).collect();
        // ditanyakan ulang hanya jika ada drive yang muncul atau hilang
        if terlihat != self.terlihat {
            match dari_windows(baca_eksternal) {
                Ok(e) => (self.eksternal, self.terlihat) = (e, terlihat),
                Err(e) => log(&format!("Jenis drive tidak bisa dibaca: {e}")), // dicoba lagi di laporan berikutnya
            }
        }
        drive.retain(|d| !self.eksternal.contains(&huruf(d)));
        drive.sort_by_key(huruf);
        drive.dedup_by_key(|d| huruf(d));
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

/// FR-18: ID RustDesk, jika terpasang di Program Files (folder yang tidak bisa ditimpa pengguna biasa).
/// ponytail: RustDesk yang macet ditinggal saja, paling banyak satu proses per jam; matikan prosesnya jika itu pernah terjadi.
fn rustdesk() -> Option<String> {
    let exe = PathBuf::from(env::var_os("ProgramFiles")?).join(r"RustDesk\rustdesk.exe");
    if !exe.exists() {
        return None;
    }
    let (kirim, terima) = mpsc::channel();
    thread::spawn(move || kirim.send(Command::new(exe).arg("--get-id").output()));
    let hasil = terima.recv_timeout(Duration::from_secs(15)).ok()?.ok()?;
    let id = String::from_utf8_lossy(&hasil.stdout).lines().last()?.trim().to_owned();
    id_rustdesk_sah(&id).then_some(id)
}

/// IPv4 yang dipakai di jaringan; loopback dan 169.254.x.x dilewati.
fn ip_lokal() -> Vec<IpAddr> {
    let semua: BTreeSet<IpAddr> = Networks::new_with_refreshed_list().iter().flat_map(|n| n.values()).flat_map(|n| n.ip_networks()).map(|i| i.addr).collect();
    semua.into_iter().filter(|ip| matches!(ip, IpAddr::V4(v) if !v.is_loopback() && !v.is_link_local() && !v.is_unspecified())).take(MAKS_IP).collect()
}

// ---------- WMI: kesehatan disk ----------

/// Jalankan `baca` di thread lain. WMI yang macet tidak boleh menahan laporan.
/// Tes yang membaca Windows dijalankan bergiliran: `dari_windows` menolak bacaan yang tumpang tindih.
#[cfg(test)]
pub static KUNCI_TES: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
    size: Option<i64>,
    device_id: Option<String>,
    serial_number: Option<String>,
}

/// Nomor seri NVMe yang tercetak di labelnya; `SerialNumber` berisi kode lain (EUI). Kolomnya belum ada di Windows 10
/// yang sangat lama, jadi dibaca terpisah.
#[derive(Deserialize)]
#[serde(rename = "MSFT_PhysicalDisk", rename_all = "PascalCase")]
struct SeriNvme {
    device_id: Option<String>,
    adapter_serial_number: Option<String>,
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
    let nvme: Vec<SeriNvme> = wmi.query().unwrap_or_default();
    let mut disk: Vec<Disk> = fisik
        .into_iter()
        .map(|d| {
            // banyak disk (RAID, USB, VM) memang tidak punya penghitung ini (EC-24)
            let p: Option<Penghitung> = ambil(wmi.associators::<Penghitung, DiskKePenghitung>(&d.path), d.friendly_name.as_deref());
            let nvme = nvme.iter().find(|n| n.device_id == d.device_id).and_then(|n| n.adapter_serial_number.as_deref());
            Disk { nomor_seri: seri_disk(&d, nvme), ..nilai_disk(&d, p) }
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

/// Bus disk eksternal: FireWire 4, USB 7, kartu SD 12.
fn eksternal(bus: i64) -> bool {
    matches!(bus, 4 | 7 | 12)
}

/// Kosong untuk disk eksternal (EC-25), supaya server tidak mencatatnya sebagai komponen PC (FR-21).
/// NVMe: "202974805077        _0001" → "202974805077".
fn seri_disk(d: &DiskFisik, nvme: Option<&str>) -> Option<String> {
    if d.bus_type.is_some_and(eksternal) {
        return None;
    }
    let nvme = nvme.map(|s| s.rsplit_once('_').filter(|(_, n)| n.len() == 4 && n.bytes().all(|c| c.is_ascii_digit())).map_or(s, |(s, _)| s));
    teks(nvme).or_else(|| teks(d.serial_number.as_deref()))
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
        // GB desimal seperti di label disk: SSD "512 GB" = 512.110.190.592 byte
        total_gb: d.size.filter(|s| *s > 0).map(|s| s / 1_000_000_000),
        nomor_seri: None, // diisi `baca_disk`
    }
}

/// Huruf drive yang ada di disk eksternal.
fn baca_eksternal() -> WMIResult<BTreeSet<char>> {
    let wmi = WMIConnection::with_namespace_path(STORAGE)?;
    let bus: HashMap<i64, i64> = wmi.query::<DiskLogis>()?.into_iter().filter_map(|d| Some((d.number?, d.bus_type?))).collect();
    let partisi: Vec<Partisi> = wmi.query()?;
    Ok(partisi
        .into_iter()
        .filter(|p| p.disk_number.and_then(|n| bus.get(&n)).is_some_and(|b| eksternal(*b)))
        .filter_map(|p| p.drive_letter?.chars().next())
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect())
}

// ---------- WMI: spesifikasi (FR-15) ----------

#[derive(Deserialize)]
#[serde(rename = "Win32_ComputerSystemProduct", rename_all = "PascalCase")]
struct Produk {
    vendor: Option<String>,
    name: Option<String>,
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_BaseBoard", rename_all = "PascalCase")]
struct Papan {
    manufacturer: Option<String>,
    product: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_BIOS", rename_all = "PascalCase")]
struct Bios {
    #[serde(rename = "SMBIOSBIOSVersion")]
    versi: Option<String>,
    /// "20230515000000.000000+000"
    release_date: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_Processor", rename_all = "PascalCase")]
struct Prosesor {
    name: Option<String>,
    number_of_cores: Option<i64>,
    number_of_logical_processors: Option<i64>,
}

#[derive(Deserialize)]
#[derive(Clone)]
#[serde(rename = "Win32_PhysicalMemory", rename_all = "PascalCase")]
struct KepingRam {
    capacity: Option<i64>,
    speed: Option<i64>,
    configured_clock_speed: Option<i64>,
    manufacturer: Option<String>,
    part_number: Option<String>,
    serial_number: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_VideoController", rename_all = "PascalCase")]
struct Vga {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "Win32_OperatingSystem", rename_all = "PascalCase")]
struct SistemOperasi {
    #[serde(rename = "OSArchitecture")]
    arsitektur: Option<String>,
    build_number: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_NetAdapter", rename_all = "PascalCase")]
struct KartuJaringan {
    interface_description: Option<String>,
    /// "9C6B00DA5179"
    permanent_address: Option<String>,
    /// false untuk adapter virtual (Hyper-V, VPN, WSL)
    hardware_interface: Option<bool>,
}

/// Bacaan mentah WMI. Satu kelas gagal = bagian itu kosong, sisanya tetap terkirim.
#[derive(Default)]
struct Mentah {
    produk: Vec<Produk>,
    papan: Vec<Papan>,
    bios: Vec<Bios>,
    cpu: Vec<Prosesor>,
    ram: Vec<KepingRam>,
    vga: Vec<Vga>,
    os: Vec<SistemOperasi>,
    nic: Vec<KartuJaringan>,
}

fn baca_spek() -> WMIResult<Spek> {
    let wmi = WMIConnection::new()?;
    let nic = WMIConnection::with_namespace_path(r"ROOT\StandardCimv2").and_then(|w| w.query());
    Ok(susun_spek(Mentah {
        produk: wmi.query().unwrap_or_default(),
        papan: wmi.query().unwrap_or_default(),
        bios: wmi.query().unwrap_or_default(),
        cpu: wmi.query().unwrap_or_default(),
        ram: wmi.query().unwrap_or_default(),
        vga: wmi.query().unwrap_or_default(),
        os: wmi.query().unwrap_or_default(),
        nic: nic.unwrap_or_default(),
    }))
}

/// Teks dari BIOS dirapikan; isian bawaan PC rakitan ("To Be Filled By O.E.M.") dianggap kosong.
fn teks(s: Option<&str>) -> Option<String> {
    const SAMPAH: [&str; 9] =
        ["TO BE FILLED BY O.E.M.", "DEFAULT STRING", "SYSTEM MANUFACTURER", "SYSTEM PRODUCT NAME", "SYSTEM VERSION", "NOT APPLICABLE", "NOT SPECIFIED", "NONE", "O.E.M."];
    let s = potong(&s?.split_whitespace().collect::<Vec<_>>().join(" "), MAKS_TEKS);
    (!s.is_empty() && !SAMPAH.contains(&s.to_uppercase().as_str())).then_some(s)
}

/// "Kingston KF3200C16D4/8GX". Pabrikan yang tidak dikenal BIOS ("Unknown", atau kode seperti "04CD") tidak ditulis.
fn nama_ram(r: &KepingRam) -> Option<String> {
    let kenal = |s: &String| !s.eq_ignore_ascii_case("unknown");
    let kode = |s: &String| s.contains(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_hexdigit() || c == 'x');
    let pabrikan = teks(r.manufacturer.as_deref()).filter(|s| kenal(s) && !kode(s));
    let bagian: Vec<String> = pabrikan.into_iter().chain(teks(r.part_number.as_deref()).filter(kenal)).collect();
    teks(Some(&bagian.join(" ")))
}

/// "9C6B00DA5179" → "9C-6B-00-DA-51-79"
fn mac(s: &str) -> Option<String> {
    let s = s.trim();
    (s.len() == 12 && s.bytes().all(|c| c.is_ascii_hexdigit())).then(|| s.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect::<Vec<_>>().join("-"))
}

fn susun_spek(m: Mentah) -> Spek {
    let produk = m.produk.first();
    let pabrikan = teks(produk.and_then(|p| p.vendor.as_deref()));
    // Lenovo menaruh nama jual ("ThinkCentre M70q") di Version; Name berisi kode mesin ("11DT0012ID")
    let lenovo = pabrikan.as_deref().is_some_and(|p| p.to_uppercase().starts_with("LENOVO"));
    let versi = produk.and_then(|p| teks(p.version.as_deref()));
    let model = if lenovo && versi.is_some() { versi } else { produk.and_then(|p| teks(p.name.as_deref())) };
    // PC rakitan: pabrikan kosong dan Name berisi nama motherboard, bukan model PC
    let model = model.filter(|_| pabrikan.is_some());
    let papan = m.papan.first();
    let motherboard = [papan.and_then(|p| teks(p.manufacturer.as_deref())), papan.and_then(|p| teks(p.product.as_deref()))];
    let motherboard = teks(Some(&motherboard.into_iter().flatten().collect::<Vec<_>>().join(" ")));
    let bios = m.bios.first().and_then(|b| {
        let tanggal = b.release_date.as_deref().filter(|d| d.len() >= 8 && d[..8].bytes().all(|c| c.is_ascii_digit()));
        let tanggal = tanggal.map(|d| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..8]));
        teks(Some(&[teks(b.versi.as_deref()), tanggal].into_iter().flatten().collect::<Vec<_>>().join(", ")))
    });
    let jumlah = |f: fn(&Prosesor) -> Option<i64>| m.cpu.iter().filter_map(f).reduce(|a, b| a + b).filter(|n| (1..=4096).contains(n));
    let ram = m
        .ram
        .iter()
        .filter_map(|r| {
            let mb = r.capacity? / 1_048_576;
            let mhz = r.configured_clock_speed.or(r.speed).filter(|s| (1..=100_000).contains(s));
            (1..=4_194_304).contains(&mb).then(|| Ram { kapasitas_mb: mb, kecepatan_mhz: mhz, nama: nama_ram(r), nomor_seri: teks(r.serial_number.as_deref()) })
        })
        .take(MAKS_RAM)
        .collect();
    let mut gpu: Vec<String> = m.vga.iter().filter_map(|v| teks(v.name.as_deref())).filter(|n| !n.contains("Remote Display")).collect();
    gpu.dedup();
    gpu.truncate(MAKS_GPU);
    let os_build = m.os.first().and_then(|o| {
        let build = teks(o.build_number.as_deref()).map(|b| format!("build {b}"));
        teks(Some(&[teks(o.arsitektur.as_deref()), build].into_iter().flatten().collect::<Vec<_>>().join(", ")))
    });
    let nic = m
        .nic
        .iter()
        .filter(|n| n.hardware_interface == Some(true))
        .filter_map(|n| Some(Nic { nama: teks(n.interface_description.as_deref())?, mac: mac(n.permanent_address.as_deref()?)? }))
        .take(MAKS_NIC)
        .collect();
    Spek {
        pabrikan,
        model,
        motherboard,
        bios,
        cpu: m.cpu.first().and_then(|c| teks(c.name.as_deref())),
        cpu_core: jumlah(|c| c.number_of_cores),
        cpu_thread: jumlah(|c| c.number_of_logical_processors),
        ram,
        gpu,
        os_build,
        nic,
        rustdesk: None, // bukan dari WMI, diisi `laporan`
    }
}

#[cfg(test)]
mod tes {
    use super::*;

    fn fisik(media: i64, sehat: i64, bus: i64) -> DiskFisik {
        DiskFisik {
            path: String::new(),
            friendly_name: Some(" Samsung SSD 870 EVO ".into()),
            media_type: Some(media),
            health_status: Some(sehat),
            bus_type: Some(bus),
            size: Some(512_110_190_592),
            device_id: None,
            serial_number: Some("            W9AJNJFP".into()),
        }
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
        assert_eq!(nilai_disk(&fisik(4, 0, 11), None).total_gb, Some(512));
    }

    #[test]
    fn nomor_seri_disk() {
        let s = |bus, nvme| seri_disk(&fisik(4, 0, bus), nvme);
        assert_eq!((s(11, None).as_deref(), s(11, Some("")).as_deref()), (Some("W9AJNJFP"), Some("W9AJNJFP")));
        assert_eq!(s(17, Some("202974805077        _0001")).as_deref(), Some("202974805077"));
        assert_eq!(s(17, Some("S4EV_NF0M")).as_deref(), Some("S4EV_NF0M"));
        // USB, FireWire, dan kartu SD
        assert_eq!((s(7, None), s(4, None), s(12, None)), (None, None, None));
    }

    #[test]
    fn spesifikasi() {
        let s = |v: &str| Some(v.to_owned());
        let rakitan = susun_spek(Mentah {
            produk: vec![Produk { vendor: s("To Be Filled By O.E.M."), name: s("B450M Pro4"), version: s("To Be Filled By O.E.M.") }],
            papan: vec![Papan { manufacturer: s("ASRock"), product: s("B450M Pro4") }],
            bios: vec![Bios { versi: s("P4.30"), release_date: s("20230515000000.000000+000") }],
            cpu: vec![Prosesor { name: s("AMD Ryzen 5 3600 6-Core Processor   "), number_of_cores: Some(6), number_of_logical_processors: Some(12) }],
            ram: vec![
                KepingRam {
                    capacity: Some(17_179_869_184),
                    speed: Some(3200),
                    configured_clock_speed: Some(2666),
                    manufacturer: s("Kingston"),
                    part_number: s("KF3200C16D4/16GX   "),
                    serial_number: s("BB86B7A5"),
                },
                KepingRam {
                    capacity: Some(17_179_869_184),
                    speed: Some(3200),
                    configured_clock_speed: Some(2666),
                    manufacturer: s("04CD"),
                    part_number: s("Unknown"),
                    serial_number: s(" "),
                },
            ],
            vga: vec![Vga { name: s("NVIDIA GeForce GTX 1650") }, Vga { name: s("Microsoft Remote Display Adapter") }],
            os: vec![SistemOperasi { arsitektur: s("64-bit"), build_number: s("19045") }],
            nic: vec![
                KartuJaringan { interface_description: s("Realtek PCIe GbE Family Controller"), permanent_address: s("aabbccddeeff"), hardware_interface: Some(true) },
                KartuJaringan { interface_description: s("Intel Wi-Fi 6 AX201"), permanent_address: s(""), hardware_interface: Some(true) },
                KartuJaringan { interface_description: s("Hyper-V Virtual Ethernet Adapter"), permanent_address: s("00155D000001"), hardware_interface: Some(false) },
            ],
        });
        assert_eq!((rakitan.pabrikan, rakitan.model), (None, None));
        assert_eq!((rakitan.motherboard.as_deref(), rakitan.bios.as_deref()), (Some("ASRock B450M Pro4"), Some("P4.30, 2023-05-15")));
        assert_eq!((rakitan.cpu.as_deref(), rakitan.cpu_core, rakitan.cpu_thread), (Some("AMD Ryzen 5 3600 6-Core Processor"), Some(6), Some(12)));
        let keping = Ram { kapasitas_mb: 16384, kecepatan_mhz: Some(2666), nama: None, nomor_seri: None };
        assert_eq!(rakitan.ram, [Ram { nama: s("Kingston KF3200C16D4/16GX"), nomor_seri: s("BB86B7A5"), ..keping.clone() }, keping]);
        assert_eq!((rakitan.gpu, rakitan.os_build.as_deref()), (vec!["NVIDIA GeForce GTX 1650".to_owned()], Some("64-bit, build 19045")));
        assert_eq!(rakitan.nic, [Nic { nama: "Realtek PCIe GbE Family Controller".into(), mac: "AA-BB-CC-DD-EE-FF".into() }]);
        // Lenovo: nama jual dari Version
        let lenovo = |versi: Option<String>| {
            susun_spek(Mentah { produk: vec![Produk { vendor: s("LENOVO"), name: s("11DT0012ID"), version: versi }], ..Default::default() }).model
        };
        assert_eq!((lenovo(s("ThinkCentre M70q")), lenovo(None)), (s("ThinkCentre M70q"), s("11DT0012ID")));
        assert_eq!(susun_spek(Mentah::default()), Spek::default());
    }

    #[test]
    fn huruf() {
        let h = |p: &str| huruf_drive(Path::new(p));
        assert_eq!((h(r"C:\"), h(r"d:\"), h(r"C:\mnt\data\"), h("")), (Some('C'), Some('D'), None, None));
    }

    /// Membaca PC sungguhan: apa pun isinya, server harus mau menerimanya.
    #[test]
    fn laporan_diterima_server() {
        let _giliran = KUNCI_TES.lock().unwrap_or_else(|e| e.into_inner());
        let mut k = Kondisi::baru();
        let l = k.laporan();
        assert_eq!(l.periksa(), Ok(()));
        assert!(serde_json::to_vec(&l).unwrap().len() < pantauit_shared::BATAS_BODY);
        assert!(l.drive.iter().any(|d| d.huruf == "C"));
        let spek = l.spek.expect("spesifikasi terbaca di PC developer");
        assert!(spek.cpu.is_some() && spek.cpu_thread.is_some() && !spek.ram.is_empty(), "{spek:?}");
        assert!(spek.ram.iter().any(|r| r.nomor_seri.is_some()) && l.disk.iter().any(|d| d.nomor_seri.is_some()), "{:?}", l.disk);
        // AC-12.7: bacaan disk kedua memakai hasil yang sama
        let t = k.disk_dibaca;
        k.laporan();
        assert_eq!(k.disk_dibaca, t);
        // AC-12.8
        let e = dari_windows(|| WMIConnection::with_namespace_path(r"ROOT\TidakAda").map(|_| ()));
        assert!(e.is_err());
    }
}
