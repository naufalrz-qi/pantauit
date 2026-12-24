//! FR-20: remote desktop. Service menunggu permintaan dari server, bertanya ke orang di depan PC, lalu menjalankan
//! `pantauit-agent.exe remote` di layar orang itu: service sendiri tidak punya layar.
//!
//! Izin diputuskan di sini, bukan di server. Tanpa orang yang menekan Ya, tidak ada gambar yang dikirim.

use std::ffi::c_void;
use std::io;
use std::mem::{size_of, zeroed};
use std::process::{self, Command};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{env, slice, thread};

use jpeg_encoder::{ColorType, Encoder};
use pantauit_shared::{AkhirRemote, Masukan, MintaRemote};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::RemoteDesktop::*;
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{Config, baca_config, log, server};

const KUALITAS: u8 = 65;
/// Paling cepat sekitar 12 gambar per detik; selebihnya mengikuti jaringan, karena server menahan balasan sampai browser siap.
const JEDA_GAMBAR: Duration = Duration::from_millis(80);
/// Layar dibandingkan per pita setinggi ini, jadi dua perubahan yang berjauhan tidak mengirim semua yang di antaranya.
const PITA: usize = 64;
const BATAS_IZIN_DETIK: u32 = 60;
const JUDUL: &str = "PantauIT: komputer ini sedang di-remote";

fn lebar(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// ---------- Di service: menunggu permintaan dan minta izin ----------

/// Berjalan terus di thread sendiri. Gangguan koneksi sudah dicatat `server::melapor`, jadi di sini diam saja.
pub fn tunggu(cfg: &Config) {
    let http = server::http(Duration::from_secs(70)); // server menahan paling lama 50 detik
    loop {
        match minta(&http, cfg) {
            Some(Some(m)) => tangani(&http, cfg, &m),
            Some(None) => {}
            // server mati, belum di-update, atau token dicabut
            None => thread::sleep(Duration::from_secs(rand::random_range(50..=70))),
        }
    }
}

/// None = gagal; Some(None) = belum ada yang meminta.
fn minta(http: &ureq::Agent, cfg: &Config) -> Option<Option<MintaRemote>> {
    let mut r = http.get(format!("{}/api/agent/remote", cfg.server)).header("Authorization", format!("Bearer {}", cfg.token)).call().ok()?;
    match r.status().as_u16() {
        200 => {
            let m: MintaRemote = serde_json::from_str(&r.body_mut().with_config().limit(4096).read_to_string().ok()?).ok()?;
            // keduanya masuk ke baris perintah proses SYSTEM
            let sah = m.sesi.len() == 64 && m.sesi.bytes().all(|c| c.is_ascii_hexdigit());
            sah.then(|| Some(MintaRemote { nama: nama_aman(&m.nama), ..m }))
        }
        204 => Some(None),
        _ => None,
    }
}

/// Tanpa tanda kutip, garis miring terbalik, dan baris baru.
fn nama_aman(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || " .,'-()".contains(*c)).take(60).collect()
}

fn tangani(http: &ureq::Agent, cfg: &Config, m: &MintaRemote) {
    let akhir = match layar_aktif() {
        None => AkhirRemote::TidakAdaOrang,
        Some(sesi) => match minta_izin(sesi, &m.nama) {
            IDYES => {
                log(&format!("Remote oleh {}: diizinkan", m.nama));
                if let Err(e) = luncurkan(sesi, m) {
                    log(&format!("Remote gagal dijalankan: {e}"));
                }
                log("Remote selesai");
                AkhirRemote::Terputus // diabaikan server jika sebabnya sudah dikabarkan
            }
            IDTIMEOUT => AkhirRemote::TidakDijawab,
            _ => AkhirRemote::Ditolak,
        },
    };
    if akhir != AkhirRemote::Terputus {
        log(&format!("Remote oleh {}: {akhir:?}", m.nama));
    }
    kabari(http, &alamat(cfg, &m.sesi), akhir);
}

fn alamat(cfg: &Config, sesi: &str) -> String {
    format!("{}/api/agent/remote/{sesi}", cfg.server)
}

fn kabari(http: &ureq::Agent, alamat: &str, akhir: AkhirRemote) {
    let isi = serde_json::to_vec(&akhir).expect("enum selalu bisa jadi JSON");
    let _ = http.post(format!("{alamat}/akhir")).header("Content-Type", "application/json").send(isi);
}

/// Sesi Windows yang sedang dipakai orang: di depan PC-nya, atau lewat Remote Desktop bawaan Windows.
fn layar_aktif() -> Option<u32> {
    unsafe {
        let (mut daftar, mut n) = (null_mut(), 0);
        if WTSEnumerateSessionsW(null_mut(), 0, 1, &mut daftar, &mut n) == 0 {
            return None;
        }
        let semua: Vec<u32> = slice::from_raw_parts(daftar, n as usize).iter().filter(|s| s.State == WTSActive).map(|s| s.SessionId).collect();
        WTSFreeMemory(daftar.cast());
        semua.into_iter().find(|s| ada_orang(*s))
    }
}

/// Layar login juga sesi "aktif", tapi tanpa nama pengguna.
unsafe fn ada_orang(sesi: u32) -> bool {
    unsafe {
        let (mut nama, mut n) = (null_mut(), 0);
        if WTSQuerySessionInformationW(null_mut(), sesi, WTSUserName, &mut nama, &mut n) == 0 {
            return false;
        }
        let ada = *nama != 0;
        WTSFreeMemory(nama.cast());
        ada
    }
}

fn minta_izin(sesi: u32, nama: &str) -> MESSAGEBOX_RESULT {
    let judul = lebar("PantauIT: permintaan remote");
    let isi = lebar(&format!(
        "{nama} (IT) ingin melihat dan mengendalikan komputer ini.\n\nSimpan dan tutup dulu yang bersifat pribadi. Kamu bisa mengakhirinya kapan saja.\n\nIzinkan?"
    ));
    let mut jawab = 0;
    let bytes = |s: &[u16]| (s.len() as u32 - 1) * 2;
    let ok = unsafe {
        WTSSendMessageW(
            null_mut(),
            sesi,
            judul.as_ptr(),
            bytes(&judul),
            isi.as_ptr(),
            bytes(&isi),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST,
            BATAS_IZIN_DETIK,
            &mut jawab,
            1,
        )
    };
    if ok == 0 { IDNO } else { jawab }
}

/// Jalankan `pantauit-agent.exe remote` di sesi itu dan tunggu sampai selesai. Sebagai SYSTEM, supaya jendela
/// "Jalankan sebagai administrator" dan pertanyaan UAC ikut terlihat dan bisa dikendalikan.
fn luncurkan(sesi: u32, m: &MintaRemote) -> io::Result<()> {
    let exe = env::current_exe()?;
    let mut sendiri = 0;
    unsafe { ProcessIdToSessionId(process::id(), &mut sendiri) };
    if sendiri == sesi {
        // `pantauit-agent.exe jalankan` di jendela biasa
        return Command::new(exe).args(["remote", &m.sesi, &m.nama]).status().map(|_| ());
    }
    let cek = |ok: i32| if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    let mut perintah = lebar(&format!("\"{}\" remote {} \"{}\"", exe.display(), m.sesi, m.nama));
    let exe = lebar(&exe.display().to_string());
    let mut desktop = lebar("winsta0\\default");
    unsafe {
        let mut milik_service = null_mut();
        cek(OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE, &mut milik_service))?;
        let milik_service = Pegangan(milik_service);
        let mut token = null_mut();
        cek(DuplicateTokenEx(milik_service.0, TOKEN_ALL_ACCESS, null(), SecurityIdentification, TokenPrimary, &mut token))?;
        let token = Pegangan(token);
        cek(SetTokenInformation(token.0, TokenSessionId, (&raw const sesi).cast(), size_of::<u32>() as u32))?;

        // service berhenti (uninstall, update) = proses ini ikut mati, supaya exe-nya tidak terkunci
        let job = Pegangan(CreateJobObjectW(null(), null()));
        let mut batas: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        batas.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        cek(SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const batas).cast(), size_of_val(&batas) as u32))?;

        let mut awal: STARTUPINFOW = zeroed();
        awal.cb = size_of::<STARTUPINFOW>() as u32;
        awal.lpDesktop = desktop.as_mut_ptr();
        let mut p: PROCESS_INFORMATION = zeroed();
        cek(CreateProcessAsUserW(token.0, exe.as_ptr(), perintah.as_mut_ptr(), null(), null(), 0, CREATE_NO_WINDOW, null(), null(), &awal, &mut p))?;
        let (proses, _utas) = (Pegangan(p.hProcess), Pegangan(p.hThread));
        cek(AssignProcessToJobObject(job.0, proses.0))?; // gagal = job ditutup; prosesnya berhenti sendiri saat sesinya berakhir
        WaitForSingleObject(proses.0, INFINITE);
    }
    Ok(())
}

struct Pegangan(HANDLE);

impl Drop for Pegangan {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

// ---------- Di layar orang itu: kirim gambar, terima mouse dan keyboard ----------

/// Tombol yang sedang ditekan lewat remote; dilepas saat selesai supaya tidak ada Ctrl atau tombol mouse yang tertahan.
static DITEKAN: Mutex<Vec<Masukan>> = Mutex::new(Vec::new());

pub fn jalankan(sesi: &str, nama: &str) -> Result<(), String> {
    let cfg = baca_config()?;
    let alamat = alamat(&cfg, sesi);
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }; // ukuran layar yang sebenarnya
    let a = alamat.clone();
    thread::spawn(move || {
        kirim_layar(&a);
        keluar();
    });
    let a = alamat.clone();
    thread::spawn(move || {
        terima_masukan(&a);
        keluar();
    });
    thread::spawn(pindahkan_penanda);
    // Penanda ini harus selalu ada: tertutup, atau gagal tampil, berarti remote berakhir.
    let isi = lebar(&format!("{nama} (IT) sedang melihat dan mengendalikan komputer ini.\n\nTekan OK untuk mengakhiri."));
    unsafe { MessageBoxW(null_mut(), isi.as_ptr(), lebar(JUDUL).as_ptr(), MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) };
    kabari(&server::http(Duration::from_secs(10)), &alamat, AkhirRemote::Diakhiri);
    keluar()
}

fn keluar() -> ! {
    let tertahan = std::mem::take(&mut *DITEKAN.lock().unwrap_or_else(|e| e.into_inner()));
    ikuti_desktop();
    for m in tertahan {
        lakukan(match m {
            Masukan::Kunci { vk, .. } => Masukan::Kunci { vk, turun: false },
            Masukan::Tombol { x, y, tombol, .. } => Masukan::Tombol { x, y, tombol, turun: false },
            m => m,
        });
    }
    process::exit(0)
}

/// Kotak pesan muncul di tengah layar; geser ke pojok kanan atas supaya tidak menutupi pekerjaan.
fn pindahkan_penanda() {
    let judul = lebar(JUDUL);
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(50));
        unsafe {
            let jendela = FindWindowW(null(), judul.as_ptr());
            let mut k = zeroed();
            if !jendela.is_null() && GetWindowRect(jendela, &mut k) != 0 {
                let x = GetSystemMetrics(SM_CXSCREEN) - (k.right - k.left);
                SetWindowPos(jendela, HWND_TOPMOST, x, 0, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                return;
            }
        }
    }
}

/// Pindahkan thread ini ke desktop yang sedang tampil: desktop biasa, layar kunci, atau pertanyaan UAC.
/// false = tidak boleh dibuka.
fn ikuti_desktop() -> bool {
    const GENERIC_ALL: u32 = 0x1000_0000;
    unsafe {
        let baru = OpenInputDesktop(0, 0, GENERIC_ALL);
        if baru.is_null() {
            return false;
        }
        let lama = GetThreadDesktop(GetCurrentThreadId());
        let ok = SetThreadDesktop(baru) != 0;
        CloseDesktop(if ok { lama } else { baru });
        ok
    }
}

/// Kembali jika sesinya berakhir atau koneksinya putus.
fn kirim_layar(alamat: &str) {
    let http = server::http(Duration::from_secs(60));
    let url = format!("{alamat}/layar");
    let mut layar: Option<Layar> = None;
    loop {
        let mulai = Instant::now();
        if ikuti_desktop() {
            let ukuran = Ukuran::kini();
            if layar.as_ref().is_none_or(|l| l.ukuran != ukuran) {
                layar = Layar::baru(ukuran);
            }
            if let Some(isi) = layar.as_mut().and_then(Layar::yang_berubah) {
                match http.post(&url).header("Content-Type", "application/octet-stream").send(isi) {
                    Ok(r) if r.status().is_success() => {}
                    _ => return,
                }
            }
        }
        thread::sleep(JEDA_GAMBAR.saturating_sub(mulai.elapsed()));
    }
}

/// Semua monitor sebagai satu bidang.
#[derive(Clone, Copy, PartialEq)]
struct Ukuran {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Ukuran {
    fn kini() -> Self {
        let m = |i| unsafe { GetSystemMetrics(i) };
        Ukuran { x: m(SM_XVIRTUALSCREEN), y: m(SM_YVIRTUALSCREEN), w: m(SM_CXVIRTUALSCREEN), h: m(SM_CYVIRTUALSCREEN) }
    }
}

struct Layar {
    ukuran: Ukuran,
    dc: HDC,
    bitmap: HBITMAP,
    /// piksel BGRA milik `bitmap`, baris teratas dulu
    piksel: *const u8,
    /// yang terakhir dikirim; kosong = belum pernah
    lama: Vec<u8>,
}

impl Layar {
    fn baru(ukuran: Ukuran) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ukuran.w,
                biHeight: -ukuran.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..zeroed()
            };
            let mut piksel: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut piksel, null_mut(), 0);
            let l = Layar { ukuran, dc, bitmap, piksel: piksel.cast(), lama: Vec::new() };
            if bitmap.is_null() {
                return None;
            }
            SelectObject(dc, bitmap);
            Some(l)
        }
    }

    /// Ambil gambar layar sekarang. None = tidak ada yang berubah, atau layarnya sedang tidak bisa diambil.
    fn yang_berubah(&mut self) -> Option<Vec<u8>> {
        let Ukuran { x, y, w, h } = self.ukuran;
        let piksel = unsafe {
            let dc = GetDC(null_mut()); // diambil tiap kali, karena desktop-nya bisa berganti
            let ok = BitBlt(self.dc, 0, 0, w, h, dc, x, y, SRCCOPY);
            ReleaseDC(null_mut(), dc);
            GdiFlush();
            if ok == 0 {
                return None;
            }
            slice::from_raw_parts(self.piksel, w as usize * h as usize * 4)
        };
        let kotak = berubah(&self.lama, piksel, w as usize);
        if kotak.is_empty() {
            return None;
        }
        self.lama.clear();
        self.lama.extend_from_slice(piksel);
        Some(kemas(piksel, w as usize, &kotak))
    }
}

impl Drop for Layar {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

#[derive(Debug, PartialEq)]
struct Kotak {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// Bagian yang beda dari gambar sebelumnya, `w` piksel per baris. Pita yang bersebelahan digabung.
fn berubah(lama: &[u8], baru: &[u8], w: usize) -> Vec<Kotak> {
    let baris = w * 4;
    if lama.len() != baru.len() {
        return vec![Kotak { x: 0, y: 0, w, h: baru.len() / baris }];
    }
    let mut hasil: Vec<Kotak> = Vec::new();
    for (i, (a, b)) in lama.chunks(baris * PITA).zip(baru.chunks(baris * PITA)).enumerate() {
        let (mut kiri, mut kanan) = (w, 0);
        for (a, b) in a.chunks(baris).zip(b.chunks(baris)).filter(|(a, b)| a != b) {
            let beda = |(a, b): (&[u8], &[u8])| a != b;
            kiri = kiri.min(a.chunks(4).zip(b.chunks(4)).position(beda).unwrap_or(w));
            kanan = kanan.max(a.chunks(4).zip(b.chunks(4)).rposition(beda).map_or(0, |p| p + 1));
        }
        if kanan == 0 {
            continue;
        }
        let (y, h) = (i * PITA, b.len() / baris);
        match hasil.last_mut() {
            Some(k) if k.y + k.h == y => {
                kanan = kanan.max(k.x + k.w);
                k.x = k.x.min(kiri);
                k.w = kanan - k.x;
                k.h += h;
            }
            _ => hasil.push(Kotak { x: kiri, y, w: kanan - kiri, h }),
        }
    }
    hasil
}

/// `[lebar u16][tinggi u16]`, lalu per kotak `[x u16][y u16][w u16][h u16][panjang u32][jpeg]`, semuanya little-endian.
/// Dibaca `gambar()` di remote.js.
fn kemas(piksel: &[u8], w: usize, kotak: &[Kotak]) -> Vec<u8> {
    let u16le = |n: usize| (n as u16).to_le_bytes();
    let mut hasil = [u16le(w), u16le(piksel.len() / 4 / w)].concat();
    for k in kotak {
        let isi: Vec<u8> = piksel.chunks(w * 4).skip(k.y).take(k.h).flat_map(|b| &b[k.x * 4..(k.x + k.w) * 4]).copied().collect();
        let mut jpeg = Vec::new();
        if Encoder::new(&mut jpeg, KUALITAS).encode(&isi, k.w as u16, k.h as u16, ColorType::Bgra).is_err() {
            continue; // hanya untuk ukuran 0 atau di atas 65535
        }
        for n in [k.x, k.y, k.w, k.h] {
            hasil.extend(u16le(n));
        }
        hasil.extend((jpeg.len() as u32).to_le_bytes());
        hasil.extend(jpeg);
    }
    hasil
}

/// Kembali jika sesinya berakhir atau koneksinya putus.
fn terima_masukan(alamat: &str) {
    let http = server::http(Duration::from_secs(40)); // server menahan paling lama 20 detik
    let url = format!("{alamat}/masukan");
    loop {
        let Ok(mut r) = http.get(&url).call() else { return };
        match r.status().as_u16() {
            204 => {}
            200 => {
                let Ok(isi) = r.body_mut().with_config().limit(64 * 1024).read_to_string() else { return };
                let Ok(semua) = serde_json::from_str::<Vec<Masukan>>(&isi) else { return };
                ikuti_desktop();
                for m in semua {
                    catat_tekan(&mut DITEKAN.lock().unwrap_or_else(|e| e.into_inner()), m);
                    lakukan(m);
                }
            }
            _ => return,
        }
    }
}

fn catat_tekan(ditekan: &mut Vec<Masukan>, m: Masukan) {
    match m {
        Masukan::Kunci { vk, turun } => {
            ditekan.retain(|d| !matches!(d, Masukan::Kunci { vk: v, .. } if *v == vk));
            if turun {
                ditekan.push(m);
            }
        }
        Masukan::Tombol { tombol, turun, .. } => {
            ditekan.retain(|d| !matches!(d, Masukan::Tombol { tombol: t, .. } if *t == tombol));
            if turun {
                ditekan.push(m);
            }
        }
        Masukan::Geser { .. } | Masukan::Gulir { .. } => {}
    }
}

fn lakukan(m: Masukan) {
    const POSISI: MOUSE_EVENT_FLAGS = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    match m {
        Masukan::Geser { x, y } => mouse(x, y, 0, POSISI),
        Masukan::Tombol { x, y, tombol, turun } => {
            let aksi = match (tombol, turun) {
                (0, true) => MOUSEEVENTF_LEFTDOWN,
                (0, false) => MOUSEEVENTF_LEFTUP,
                (1, true) => MOUSEEVENTF_MIDDLEDOWN,
                (1, false) => MOUSEEVENTF_MIDDLEUP,
                (2, true) => MOUSEEVENTF_RIGHTDOWN,
                (2, false) => MOUSEEVENTF_RIGHTUP,
                _ => return,
            };
            mouse(x, y, 0, POSISI | aksi);
        }
        Masukan::Gulir { x, y } => {
            for (n, aksi) in [(y, MOUSEEVENTF_WHEEL), (x, MOUSEEVENTF_HWHEEL)] {
                if n != 0 {
                    mouse(0, 0, i32::from(n), aksi);
                }
            }
        }
        Masukan::Kunci { vk, turun } => {
            let vk = u16::from(vk);
            let flags = if turun { 0 } else { KEYEVENTF_KEYUP } | if tambahan(vk) { KEYEVENTF_EXTENDEDKEY } else { 0 };
            let ki = KEYBDINPUT { wVk: vk, wScan: unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) } as u16, dwFlags: flags, time: 0, dwExtraInfo: 0 };
            kirim(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
        }
    }
}

/// Tombol yang kode scan-nya sama dengan tombol numpad; tanpa tanda ini panah kanan jadi angka 6 saat Num Lock menyala.
fn tambahan(vk: u16) -> bool {
    matches!(
        vk,
        VK_PRIOR..=VK_DOWN | VK_SNAPSHOT..=VK_DELETE | VK_LWIN..=VK_APPS | VK_DIVIDE | VK_NUMLOCK | VK_RCONTROL | VK_RMENU
    )
}

fn mouse(x: u16, y: u16, data: i32, flags: MOUSE_EVENT_FLAGS) {
    let mi = MOUSEINPUT { dx: x.into(), dy: y.into(), mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    kirim(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
}

fn kirim(i: INPUT) {
    unsafe { SendInput(1, &i, size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn bagian_berubah() {
        let (w, h) = (100, 200);
        let lama = vec![0u8; w * h * 4];
        assert_eq!(berubah(&[], &lama, w), [Kotak { x: 0, y: 0, w, h }]); // gambar pertama
        assert_eq!(berubah(&lama, &lama, w), []);
        let titik = |daftar: &[(usize, usize)]| {
            let mut b = lama.clone();
            for (x, y) in daftar {
                b[(y * w + x) * 4 + 1] = 9;
            }
            berubah(&lama, &b, w)
        };
        assert_eq!(titik(&[(5, 3), (20, 60)]), [Kotak { x: 5, y: 0, w: 16, h: 64 }]);
        // berjauhan = dua kotak; pita terakhir hanya 8 baris
        assert_eq!(titik(&[(0, 0), (99, 199)]), [Kotak { x: 0, y: 0, w: 1, h: 64 }, Kotak { x: 99, y: 192, w: 1, h: 8 }]);
        // pita bersebelahan digabung, selebar keduanya
        assert_eq!(titik(&[(50, 10), (10, 70)]), [Kotak { x: 10, y: 0, w: 41, h: 128 }]);
    }

    #[test]
    fn kemasan() {
        let (w, h) = (32, 16);
        let isi = kemas(&vec![200u8; w * h * 4], w, &[Kotak { x: 8, y: 4, w: 10, h: 6 }]);
        let n = |i: usize| u16::from_le_bytes([isi[i], isi[i + 1]]);
        assert_eq!([n(0), n(2), n(4), n(6), n(8), n(10)], [32, 16, 8, 4, 10, 6]);
        let panjang = u32::from_le_bytes(isi[12..16].try_into().unwrap()) as usize;
        assert_eq!(isi.len(), 16 + panjang);
        assert!(isi[16..].starts_with(&[0xFF, 0xD8]) && isi.ends_with(&[0xFF, 0xD9])); // satu JPEG utuh
    }

    #[test]
    fn tombol_tertahan() {
        let mut d = Vec::new();
        let ctrl = |turun| Masukan::Kunci { vk: 17, turun };
        let kiri = |turun| Masukan::Tombol { x: 1, y: 1, tombol: 0, turun };
        for m in [ctrl(true), ctrl(true), kiri(true), Masukan::Geser { x: 5, y: 5 }] {
            catat_tekan(&mut d, m);
        }
        assert_eq!(d, [ctrl(true), kiri(true)]);
        catat_tekan(&mut d, ctrl(false));
        assert_eq!(d, [kiri(true)]);
        assert!(tambahan(VK_RIGHT) && tambahan(VK_DELETE) && !tambahan(VK_NUMPAD6) && !tambahan(0x41));
    }

    #[test]
    fn nama_di_baris_perintah() {
        assert_eq!(nama_aman("Naufal \"R\" \\\r\n& O'Neil"), "Naufal R  O'Neil");
        assert_eq!(nama_aman(&"a".repeat(200)).len(), 60);
    }
}
