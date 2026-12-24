//! FR-19: penjaga cabang. Mengecek apakah perangkat tanpa agent (printer, CCTV, router) menjawab ping.

use std::net::Ipv4Addr;
use std::thread;

use pantauit_shared::{HasilCek, MAKS_CEK, boleh_dicek};

/// Ping yang jalan bersamaan. 100 perangkat mati selesai dalam sekitar 12 detik.
const SEKALIGUS: usize = 32;
const COBA: usize = 3;
const BATAS_MS: u32 = 1000;

/// Ping semua alamat dari server. Selain alamat jaringan lokal dibuang, apa pun yang dikirim server (BR-23).
pub fn cek(alamat: &[Ipv4Addr]) -> HasilCek {
    let sah: Vec<Ipv4Addr> = alamat.iter().copied().filter(|ip| boleh_dicek(*ip)).take(MAKS_CEK).collect();
    let mut hasil = HasilCek::default();
    for bagian in sah.chunks(SEKALIGUS) {
        thread::scope(|s| {
            let jalan: Vec<_> = bagian.iter().map(|&ip| (ip, s.spawn(move || menjawab(ip)))).collect();
            for (ip, t) in jalan {
                match t.join() {
                    Ok(Some(true)) => hasil.hidup.push(ip),
                    Ok(Some(false)) => hasil.mati.push(ip),
                    _ => {} // Windows tidak bisa mengirim ping: tidak tahu, bukan mati
                }
            }
        });
    }
    hasil
}

/// ICMP_ECHO_REPLY: hanya dua isian pertama yang dipakai, sisanya ruang untuk Windows (minimal 40 + 8 byte).
#[repr(C, align(8))]
struct Balasan {
    alamat: u32,
    status: u32,
    sisa: [u8; 120],
}

/// None = Windows tidak menyediakan ICMP. `ping.exe` tidak dipakai karena menganggap balasan
/// "host unreachable" dari router sebagai berhasil.
fn menjawab(ip: Ipv4Addr) -> Option<bool> {
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn IcmpCreateFile() -> isize;
        fn IcmpSendEcho(h: isize, alamat: u32, isi: *const u8, panjang: u16, opsi: *const u8, balasan: *mut Balasan, ukuran: u32, batas_ms: u32) -> u32;
        fn IcmpCloseHandle(h: isize) -> i32;
    }
    let tujuan = u32::from_ne_bytes(ip.octets()); // urutan byte jaringan
    // SAFETY: handle dibuat, dipakai, dan ditutup di sini saja; `balasan` hidup selama panggilan dan ukurannya sesuai.
    unsafe {
        let h = IcmpCreateFile();
        if h == -1 {
            return None;
        }
        let hidup = (0..COBA).any(|_| {
            let mut b = Balasan { alamat: 0, status: u32::MAX, sisa: [0; 120] };
            let n = IcmpSendEcho(h, tujuan, std::ptr::null(), 0, std::ptr::null(), &mut b, size_of::<Balasan>() as u32, BATAS_MS);
            n > 0 && b.status == 0 && b.alamat == tujuan
        });
        IcmpCloseHandle(h);
        Some(hidup)
    }
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn ping() {
        assert_eq!(menjawab(Ipv4Addr::LOCALHOST), Some(true));
        assert_eq!(menjawab(Ipv4Addr::new(192, 0, 2, 1)), Some(false)); // alamat khusus contoh, tidak pernah ada
    }

    #[test]
    fn hanya_alamat_lokal() {
        // AC-19.6: internet, loopback, dan link-local tidak pernah di-ping
        let h = cek(&["8.8.8.8", "127.0.0.1", "169.254.1.1", "172.32.0.1", "192.169.0.1"].map(|s| s.parse().unwrap()));
        assert!(h.hidup.is_empty() && h.mati.is_empty());
    }
}
