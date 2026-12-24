//! Agent PantauIT untuk Windows (FR-12): melaporkan status dan kondisi PC ke server tiap menit.

mod jaringan;
mod kondisi;
mod pasang;
mod remote;
mod server;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::mpsc;
use std::{env, fs, io, thread};

pub const VERSI: &str = env!("CARGO_PKG_VERSION");
const CARA_PAKAI: &str = "Pakai (PowerShell sebagai Administrator):
  pantauit-agent.exe install --server https://it.domainmu.com --kode KODECABANG
  pantauit-agent.exe uninstall
Untuk memeriksa masalah:
  pantauit-agent.exe cek        tampilkan kondisi PC ini tanpa mengirimnya
  pantauit-agent.exe jalankan   melapor di jendela ini, berhenti dengan Ctrl+C";

const BATAS_LOG: u64 = 5 * 1024 * 1024; // AC-12.3

fn main() -> ExitCode {
    let arg: Vec<String> = env::args().skip(1).collect();
    let nilai = |nama: &str| arg.iter().position(|a| a == nama).and_then(|i| arg.get(i + 1)).map(String::as_str);
    let hasil = match arg.first().map(String::as_str) {
        Some("install") => match (nilai("--server"), nilai("--kode")) {
            (Some(s), Some(k)) => pasang::install(s, k),
            _ => Err(CARA_PAKAI.into()),
        },
        Some("uninstall") => pasang::uninstall(),
        Some("service") => pasang::jalankan_service(),
        Some("jalankan") => baca_config().map(|cfg| bekerja(cfg, &mpsc::channel().1)),
        // dijalankan agent sendiri setelah orang di PC ini memberi izin (FR-20)
        Some("remote") if arg.len() == 3 => remote::jalankan(&arg[1], &arg[2]),
        Some("cek") => serde_json::to_string_pretty(&kondisi::Kondisi::baru().laporan()).map(|s| println!("{s}")).map_err(|e| e.to_string()),
        _ => Err(CARA_PAKAI.into()),
    };
    match hasil {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Melapor sampai ada sinyal berhenti, sambil menunggu permintaan remote di thread lain yang ikut mati bersama prosesnya.
pub fn bekerja(cfg: Config, berhenti: &mpsc::Receiver<()>) {
    let c = cfg.clone();
    thread::spawn(move || remote::tunggu(&c));
    server::melapor(&cfg, berhenti);
}

/// Program bawaan Windows, dengan path lengkap supaya tidak tertukar program lain bernama sama.
pub fn system32(nama: &str) -> Command {
    Command::new(PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(nama))
}

// ---------- Config dan log ----------

pub fn folder_data() -> PathBuf {
    PathBuf::from(env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into())).join("PantauIT")
}

pub fn file_config() -> PathBuf {
    folder_data().join("agent.toml")
}

pub fn file_log() -> PathBuf {
    folder_data().join("agent.log")
}

#[derive(Clone)]
pub struct Config {
    pub server: String,
    pub token: String,
}

pub fn tulis_config(c: &Config) -> io::Result<()> {
    fs::write(file_config(), format!("server = \"{}\"\ntoken = \"{}\"\n", c.server, c.token))
}

pub fn baca_config() -> Result<Config, String> {
    let teks = fs::read_to_string(file_config()).map_err(|e| format!("{} tidak bisa dibaca: {e}", file_config().display()))?;
    urai_config(&teks).ok_or_else(|| format!("Isi {} tidak lengkap. Jalankan install lagi.", file_config().display()))
}

/// ponytail: hanya baris `kunci = "nilai"`, bukan TOML penuh. File ini selalu ditulis oleh `tulis_config`.
fn urai_config(teks: &str) -> Option<Config> {
    let ambil = |kunci: &str| {
        let baris = teks.lines().filter_map(|b| b.split_once('=')).find(|(k, _)| k.trim() == kunci)?;
        Some(baris.1.trim().trim_matches('"').to_owned()).filter(|v| !v.is_empty())
    };
    Some(Config { server: ambil("server")?, token: ambil("token")? })
}

/// Waktu lokal PC, "2026-12-19 08:24:17".
fn waktu() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(t: *mut [u16; 8]); // SYSTEMTIME: tahun, bulan, hari ke-, tanggal, jam, menit, detik, milidetik
    }
    let mut t = [0u16; 8];
    unsafe { GetLocalTime(&mut t) };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t[0], t[1], t[3], t[4], t[5], t[6])
}

/// Tulis ke agent.log (dan konsol, jika ada). Gagal menulis log tidak boleh menghentikan agent.
pub fn log(pesan: &str) {
    let baris = format!("{} {pesan}", waktu());
    let _ = writeln!(io::stdout(), "{baris}");
    let f = file_log();
    if fs::metadata(&f).is_ok_and(|m| m.len() >= BATAS_LOG) {
        let _ = fs::rename(&f, f.with_extension("lama.log"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(f) {
        let _ = writeln!(f, "{baris}");
    }
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn config() {
        let c = urai_config("server = \"https://it.domainmu.com\"\r\ntoken = \"ab=c1\"\r\n").unwrap();
        assert_eq!((c.server.as_str(), c.token.as_str()), ("https://it.domainmu.com", "ab=c1"));
        assert!(urai_config("server = \"https://x\"\ntoken = \"\"").is_none());
        assert!(urai_config("").is_none());
    }
}
