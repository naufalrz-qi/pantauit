//! Tugas penjaga cabang: mengecek perangkat tanpa agent (FR-19), mengukur koneksi ke router dan internet (FR-26),
//! dan mencari perangkat di jaringannya (FR-27).

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use pantauit_shared::{Alat, HasilCek, Internet, MAKS_CEK, MAKS_PUTUS, Pindai, Ping, Putus, boleh_dicek};

use crate::log;

/// Yang jalan bersamaan. Alamat kosong butuh sekitar 3 detik, jadi 100 perangkat mati selesai dicek dalam 6 detik.
const SEKALIGUS: usize = 64;
const COBA: usize = 3;
const BATAS_MS: u32 = 1000;

/// Kerjakan semua isi, sebagian-sebagian. None = thread-nya panic.
fn serentak<T: Sync, H: Send>(isi: &[T], kerja: impl Fn(&T) -> H + Sync) -> Vec<Option<H>> {
    let kerja = &kerja;
    let sebagian = |bagian: &[T]| {
        thread::scope(|s| {
            let jalan: Vec<_> = bagian.iter().map(|x| s.spawn(move || kerja(x))).collect();
            jalan.into_iter().map(|t| t.join().ok()).collect::<Vec<_>>()
        })
    };
    isi.chunks(SEKALIGUS).flat_map(sebagian).collect()
}

/// Ping semua alamat dari server. Selain alamat jaringan lokal dibuang, apa pun yang dikirim server (BR-23).
pub fn cek(alamat: &[Ipv4Addr]) -> HasilCek {
    let sah: Vec<Ipv4Addr> = alamat.iter().copied().filter(|ip| boleh_dicek(*ip)).take(MAKS_CEK).collect();
    let mut hasil = HasilCek::default();
    for (ip, menjawab) in sah.iter().zip(serentak(&sah, |ip| menjawab(*ip))) {
        match menjawab.flatten() {
            Some(true) => hasil.hidup.push(*ip),
            Some(false) => hasil.mati.push(*ip),
            None => {} // Windows tidak bisa mengirim ping: tidak tahu, bukan mati
        }
    }
    hasil
}

// ---------- Ping ----------

/// ICMP_ECHO_REPLY: hanya tiga isian pertama yang dipakai, sisanya ruang untuk Windows (minimal 40 + 8 byte).
#[repr(C, align(8))]
struct Balasan {
    alamat: u32,
    status: u32,
    ms: u32,
    sisa: [u8; 116],
}

/// `ping.exe` tidak dipakai karena menganggap balasan "host unreachable" dari router sebagai berhasil.
struct Icmp(isize);

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn IcmpCreateFile() -> isize;
    fn IcmpSendEcho(h: isize, alamat: u32, isi: *const u8, panjang: u16, opsi: *const u8, balasan: *mut Balasan, ukuran: u32, batas_ms: u32) -> u32;
    fn IcmpCloseHandle(h: isize) -> i32;
    fn GetBestRoute(tujuan: u32, asal: u32, rute: *mut [u32; 14]) -> u32;
    fn SendARP(tujuan: u32, asal: u32, mac: *mut [u32; 2], panjang: *mut u32) -> u32;
}

/// Urutan byte jaringan, seperti yang diminta Windows.
fn angka(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

impl Icmp {
    /// None = Windows tidak menyediakan ICMP.
    fn buka() -> Option<Self> {
        // SAFETY: tanpa argumen; handle-nya ditutup di `drop`.
        let h = unsafe { IcmpCreateFile() };
        (h != -1).then_some(Icmp(h))
    }

    /// Waktu tanggapnya dalam ms. None = tidak dijawab oleh `ip` sendiri.
    fn kirim(&self, ip: Ipv4Addr) -> Option<i64> {
        let mut b = Balasan { alamat: 0, status: u32::MAX, ms: 0, sisa: [0; 116] };
        // SAFETY: handle masih terbuka; `b` hidup selama panggilan dan ukurannya sesuai.
        let n = unsafe { IcmpSendEcho(self.0, angka(ip), std::ptr::null(), 0, std::ptr::null(), &mut b, size_of::<Balasan>() as u32, BATAS_MS) };
        (n > 0 && b.status == 0 && b.alamat == angka(ip)).then_some(b.ms.into())
    }
}

impl Drop for Icmp {
    fn drop(&mut self) {
        // SAFETY: handle dari `buka`, ditutup sekali.
        unsafe { IcmpCloseHandle(self.0) };
    }
}

fn menjawab(ip: Ipv4Addr) -> Option<bool> {
    let icmp = Icmp::buka()?;
    Some((0..COBA).any(|_| icmp.kirim(ip).is_some()))
}

// ---------- FR-26: router dan internet ----------

/// Server DNS umum milik dua perusahaan. 1.0.0.1, bukan 1.1.1.1, karena alamat itu sering dipakai sendiri oleh router lama.
const LUAR: [Ipv4Addr; 2] = [Ipv4Addr::new(8, 8, 8, 8), Ipv4Addr::new(1, 0, 0, 1)];
/// Satu kali mengukur: sekian ping, berjarak satu detik.
const UKUR: i64 = 5;

/// Alamat PC ini di jaringan yang menuju internet, dan router-nya. None = sedang tidak tersambung ke jaringan apa pun.
fn jalur() -> Option<(Ipv4Addr, Option<Ipv4Addr>)> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect((LUAR[0], 53)).ok()?; // UDP: Windows hanya memilih jalurnya, tidak ada yang dikirim
    let IpAddr::V4(sendiri) = s.local_addr().ok()?.ip() else { return None };
    let mut rute = [0; 14]; // MIB_IPFORWARDROW, isian keempat: alamat router
    // SAFETY: `rute` seukuran yang ditulis Windows dan hidup selama panggilan.
    let gagal = unsafe { GetBestRoute(angka(LUAR[0]), angka(sendiri), &mut rute) };
    let router = Ipv4Addr::from(rute[3].to_ne_bytes());
    Some((sendiri, (gagal == 0 && router != sendiri && boleh_dicek(router)).then_some(router)))
}

fn ukur(ip: Ipv4Addr) -> Option<Ping> {
    let icmp = Icmp::buka()?;
    let mut ms = Vec::new();
    for ke in 0..UKUR {
        let mulai = Instant::now();
        ms.extend(icmp.kirim(ip));
        if ke + 1 < UKUR {
            thread::sleep(Duration::from_secs(1).saturating_sub(mulai.elapsed()));
        }
    }
    let terima = ms.len() as i64;
    Some(Ping { kirim: UKUR, terima, ms: (terima > 0).then(|| ms.iter().sum::<i64>() / terima) })
}

/// Jam PC ini. Boleh salah: hanya dipakai untuk menghitung selisih (EC-06).
fn kini() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Koneksi cabang ini dari laporan ke laporan. Saat internet putus tidak ada yang bisa melapor, jadi putusnya diingat di
/// sini dan dikirim setelah tersambung lagi.
#[derive(Default)]
pub struct Koneksi {
    /// putus yang masih berlangsung ditulis ke sini, supaya tidak hilang jika PC-nya direstart
    file: PathBuf,
    /// yang terakhir diketahui: rutenya dihapus Windows begitu kabelnya lepas
    router: Option<Ipv4Addr>,
    /// Yang belum pernah menjawab ping sejak agent menyala dianggap memblokir ping, bukan mati.
    router_pernah: bool,
    luar_pernah: bool,
    /// ukuran barusan tidak dijawab internet: kapan, dan router-nya menjawab atau tidak
    diam: Option<(i64, Option<bool>)>,
    putus: Option<(i64, Option<bool>)>,
    /// mulai, selesai, router: belum diterima server
    selesai: Vec<(i64, i64, Option<bool>)>,
}

impl Koneksi {
    pub fn baru(file: PathBuf) -> Self {
        Koneksi { file, ..Default::default() }
    }

    /// Putus yang belum selesai saat agent terakhir berhenti.
    pub fn lanjutan(file: PathBuf) -> Option<Self> {
        let teks = fs::read_to_string(&file).ok()?;
        let (mulai, router) = teks.trim().split_once(' ')?;
        let router = ["0", "1"].iter().position(|r| *r == router).map(|r| r == 1);
        Some(Koneksi { putus: Some((mulai.parse().ok()?, router)), router_pernah: router.is_some(), luar_pernah: true, ..Self::baru(file) })
    }

    pub fn sedang_putus(&self) -> bool {
        self.putus.is_some()
    }

    pub fn ukur(&mut self) -> Internet {
        if let Some((_, router)) = jalur()
            && router != self.router
        {
            (self.router, self.router_pernah) = (router, false);
        }
        let hasil = serentak(&[self.router, Some(LUAR[0]), Some(LUAR[1])], |ip| ip.and_then(ukur));
        let [router, a, b] = std::array::from_fn(|i| hasil[i].flatten());
        self.catat(kini(), router, [a, b])
    }

    fn catat(&mut self, kini: i64, router: Option<Ping>, luar: [Option<Ping>; 2]) -> Internet {
        self.router_pernah |= router.is_some_and(|p| p.terima > 0);
        let router = router.filter(|_| self.router_pernah);
        // tujuan yang diam sama sekali tidak dihitung sebagai paket hilang: bisa jadi hanya server itu yang bermasalah
        let hidup: Vec<Ping> = luar.into_iter().flatten().filter(|p| p.terima > 0).collect();
        let luar = if hidup.is_empty() {
            luar[0].or(luar[1]).filter(|_| self.luar_pernah)
        } else {
            self.luar_pernah = true;
            self.tutup(kini);
            let jumlah = |f: fn(&Ping) -> i64| hidup.iter().map(f).sum();
            Some(Ping { kirim: jumlah(|p| p.kirim), terima: jumlah(|p| p.terima), ms: hidup.iter().filter_map(|p| p.ms).min() })
        };
        self.diam = luar.filter(|p| p.terima == 0).map(|_| (kini, router.map(|p| p.terima > 0)));
        let lalu = |waktu: i64, maks: i64| (kini - waktu).clamp(0, maks);
        let putus = self.selesai.iter().map(|&(mulai, selesai, router)| {
            let mulai = lalu(mulai, 366 * 86_400);
            Putus { mulai, selesai: lalu(selesai, mulai), router }
        });
        Internet { router, luar, putus: putus.collect() }
    }

    /// Setelah laporan dikirim. `tersambung` = server menjawab, apa pun jawabannya.
    pub fn terkirim(&mut self, diterima: bool, tersambung: bool) {
        if diterima {
            self.selesai.clear();
        }
        if tersambung {
            self.tutup(kini());
        } else if self.putus.is_none()
            && let Some((mulai, router)) = self.diam
        {
            // laporan gagal padahal ping dijawab = server-nya yang bermasalah, bukan internet cabang ini
            log("Internet putus");
            self.putus = self.diam;
            let _ = fs::write(&self.file, format!("{mulai} {}", router.map_or("-", |r| if r { "1" } else { "0" })));
        }
    }

    fn tutup(&mut self, kini: i64) {
        let Some((mulai, router)) = self.putus.take() else { return };
        log("Internet tersambung lagi");
        let _ = fs::remove_file(&self.file);
        self.selesai.push((mulai, kini, router));
        let lebih = self.selesai.len().saturating_sub(MAKS_PUTUS);
        self.selesai.drain(..lebih);
    }
}

// ---------- FR-27: perangkat di jaringan ini ----------

/// Untuk menebak jenisnya: halaman web (80), printer (515, 631, 9100), CCTV (554, 34567, 37777), dan MikroTik (8291).
/// Port berbagi file Windows sengaja tidak ada: mencobanya ke semua PC terlihat seperti worm oleh antivirus.
/// Tidak ada yang dikirim ke port itu, karena printer mencetak apa pun yang masuk ke 9100.
const PORT: [u16; 8] = [80, 515, 554, 631, 8291, 9100, 34567, 37777];
const BATAS_PORT: Duration = Duration::from_millis(700);

/// Perangkat di jaringan PC ini sendiri. Alamat dan port-nya ditentukan di sini, bukan oleh server (BR-23).
/// ponytail: hanya x.y.z.1 sampai .254 di sekitar PC ini; jaringan yang lebih besar atau VLAN lain tidak ikut.
pub fn pindai(http: &ureq::Agent) -> Option<Pindai> {
    let (sendiri, router) = jalur()?;
    let jaringan = u32::from(sendiri) & !0xff;
    if !boleh_dicek(sendiri) {
        return None;
    }
    let alamat: Vec<Ipv4Addr> = (1..=254).map(|n| Ipv4Addr::from(jaringan + n)).filter(|ip| *ip != sendiri).collect();
    let mut alat: Vec<Alat> = Vec::new();
    for (ip, mac) in alamat.iter().zip(serentak(&alamat, |ip| mac(*ip))) {
        alat.extend(mac.flatten().map(|mac| Alat { ip: *ip, mac, port: Vec::new(), nama: None }));
    }
    let rincian = serentak(&alat, |a| {
        let port: Vec<u16> = PORT.into_iter().filter(|p| TcpStream::connect_timeout(&SocketAddr::from((a.ip, *p)), BATAS_PORT).is_ok()).collect();
        let nama = port.contains(&80).then(|| judul(http, a.ip)).flatten();
        (port, nama)
    });
    for (a, r) in alat.iter_mut().zip(rincian) {
        (a.port, a.nama) = r.unwrap_or_default();
    }
    Some(Pindai { jaringan: jaringan.into(), router, alat })
}

/// Lewat ARP, karena dijawab semua perangkat, juga yang mengabaikan ping. None = alamat itu tidak dipakai.
fn mac(ip: Ipv4Addr) -> Option<String> {
    let (mut mac, mut panjang) = ([0; 2], 8);
    // SAFETY: `mac` 8 byte, sesuai `panjang`, dan keduanya hidup selama panggilan.
    let gagal = unsafe { SendARP(angka(ip), 0, &mut mac, &mut panjang) };
    let mac: Vec<u8> = mac.into_iter().flat_map(u32::to_ne_bytes).take(6).collect();
    (gagal == 0 && panjang == 6 && mac.iter().any(|b| *b != 0)).then(|| mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join("-"))
}

/// Judul halaman web perangkat, yang sering berisi merek dan tipenya.
fn judul(http: &ureq::Agent, ip: Ipv4Addr) -> Option<String> {
    let mut r = http.get(format!("http://{ip}/")).config().proxy(None).timeout_global(Some(Duration::from_secs(3))).build().call().ok()?;
    if !r.status().is_success() {
        return None; // judulnya "401 Unauthorized"
    }
    let mut isi = Vec::new();
    let _ = r.body_mut().as_reader().take(16 * 1024).read_to_end(&mut isi); // yang terpotong tetap dibaca
    urai_judul(&String::from_utf8_lossy(&isi))
}

fn urai_judul(html: &str) -> Option<String> {
    let kecil = html.to_ascii_lowercase(); // panjangnya sama, jadi posisinya berlaku di `html`
    let awal = kecil.find("<title")?;
    let awal = awal + kecil[awal..].find('>')? + 1;
    let akhir = awal + kecil[awal..].find("</title")?;
    let teks: String = html[awal..akhir].split(|c: char| c.is_whitespace() || c.is_control()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ").chars().take(80).collect();
    (!teks.is_empty()).then_some(teks)
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn ping() {
        assert_eq!(menjawab(Ipv4Addr::LOCALHOST), Some(true));
        assert_eq!(menjawab(Ipv4Addr::new(192, 0, 2, 1)), Some(false)); // alamat khusus contoh, tidak pernah ada
        let p = ukur(Ipv4Addr::LOCALHOST).unwrap();
        assert!(p.kirim == UKUR && p.terima == UKUR && p.ms.is_some_and(|ms| ms < 100), "{p:?}");
    }

    #[test]
    fn hanya_alamat_lokal() {
        // AC-19.6: internet, loopback, dan link-local tidak pernah di-ping
        let h = cek(&["8.8.8.8", "127.0.0.1", "169.254.1.1", "172.32.0.1", "192.169.0.1"].map(|s| s.parse().unwrap()));
        assert!(h.hidup.is_empty() && h.mati.is_empty());
    }

    const LANCAR: Option<Ping> = Some(Ping { kirim: 5, terima: 5, ms: Some(20) });
    const DIAM: Option<Ping> = Some(Ping { kirim: 5, terima: 0, ms: None });

    #[test]
    fn internet_putus() {
        let file = std::env::temp_dir().join(format!("pantauit-uji-putus-{}", std::process::id()));
        let mut k = Koneksi::baru(file.clone());
        // ping yang belum pernah dijawab berarti diblokir di jaringan ini, bukan putus
        assert_eq!(k.catat(1000, DIAM, [DIAM, DIAM]), Internet::default());
        k.terkirim(false, false);
        assert!(!k.sedang_putus());
        // tujuan yang diam sendirian tidak dihitung sebagai paket hilang
        let i = k.catat(1060, LANCAR, [DIAM, Some(Ping { kirim: 5, terima: 4, ms: Some(31) })]);
        assert_eq!((i.router, i.luar, i.putus.len()), (LANCAR, Some(Ping { kirim: 5, terima: 4, ms: Some(31) }), 0));
        assert_eq!(k.catat(1120, LANCAR, [LANCAR, Some(Ping { kirim: 5, terima: 4, ms: Some(31) })]).luar, Some(Ping { kirim: 10, terima: 9, ms: Some(20) }));
        // server mati tapi ping dijawab: bukan internet yang putus
        k.terkirim(false, false);
        assert!(!k.sedang_putus());
        // ping tidak dijawab tapi laporan sampai: bukan putus, hanya terukur buruk
        assert_eq!(k.catat(1180, LANCAR, [DIAM, DIAM]).luar, DIAM);
        k.terkirim(true, true);
        assert!(!k.sedang_putus());

        // AC-26.1: putus dicatat sejak ukuran pertama yang gagal, dengan keadaan router saat itu
        k.catat(1240, LANCAR, [DIAM, DIAM]);
        k.terkirim(false, false);
        assert!(k.sedang_putus());
        k.catat(1260, DIAM, [DIAM, DIAM]);
        k.terkirim(false, false);
        // AC-26.2: PC direstart di tengah putus
        let mut k = Koneksi::lanjutan(file.clone()).expect("putusnya tersimpan");
        let i = k.catat(1840, LANCAR, [LANCAR, None]);
        assert_eq!(i.putus, [Putus { mulai: 600, selesai: 0, router: Some(true) }]);
        assert!(!file.exists() && Koneksi::lanjutan(file.clone()).is_none());
        // server belum menerima → dikirim lagi, waktunya tetap
        k.terkirim(false, true);
        assert_eq!(k.catat(1900, LANCAR, [LANCAR, None]).putus, [Putus { mulai: 660, selesai: 60, router: Some(true) }]);
        k.terkirim(true, true);
        assert_eq!(k.catat(1960, LANCAR, [LANCAR, None]).putus, []);

        // jam PC mundur di tengah putus: isinya tetap sah, server yang membuangnya
        k.catat(2020, DIAM, [DIAM, DIAM]);
        k.terkirim(false, false);
        let i = k.catat(500, LANCAR, [LANCAR, LANCAR]);
        assert_eq!(i.putus, [Putus { mulai: 0, selesai: 0, router: Some(false) }]);
        // putus berkali-kali selama server mati: yang terlama dibuang
        for n in 0..(MAKS_PUTUS as i64 + 5) {
            k.catat(3000 + n * 100, DIAM, [DIAM, DIAM]);
            k.terkirim(false, false);
            k.catat(3050 + n * 100, DIAM, [LANCAR, LANCAR]);
        }
        assert_eq!((k.selesai.len(), k.selesai[MAKS_PUTUS - 1].0), (MAKS_PUTUS, 3000 + 104 * 100));
    }

    /// Lihat sendiri hasilnya di jaringan ini: cargo test -p pantauit-agent jaringan_ini -- --ignored --nocapture
    #[test]
    #[ignore = "memindai jaringan sungguhan"]
    fn jaringan_ini() {
        let mut k = Koneksi::baru(std::env::temp_dir().join("pantauit-uji-putus"));
        println!("{:?}\n{:?}", jalur(), k.ukur());
        let mulai = Instant::now();
        let p = pindai(&ureq::Agent::new_with_defaults()).expect("tersambung ke jaringan lokal");
        println!("{} perangkat dalam {:?}\n{}", p.alat.len(), mulai.elapsed(), serde_json::to_string_pretty(&p).unwrap());
    }

    #[test]
    fn judul_halaman() {
        let html = "<!DOCTYPE html><HTML><head><Title id=x>\r\n  HP LaserJet\tPro M402n&nbsp;</TITLE></head>";
        assert_eq!(urai_judul(html).as_deref(), Some("HP LaserJet Pro M402n&nbsp;"));
        for kosong in ["<title> </title>", "<title>terpotong", "<html>", ""] {
            assert_eq!(urai_judul(kosong), None, "{kosong}");
        }
        assert_eq!(urai_judul(&format!("<title>{}</title>", "é".repeat(200))).unwrap().chars().count(), 80);
    }
}
