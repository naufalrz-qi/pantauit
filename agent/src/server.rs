//! Bicara dengan server: mendaftar (FR-05) dan melapor tiap menit (FR-06).

use std::net::Ipv4Addr;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use pantauit_shared::{BATAS_BODY, Galat, Laporan, Pendaftaran, Terdaftar, Tugas};
use serde::Serialize;
use ureq::{Body, http::Response};

use crate::kondisi::{Identitas, Kondisi};
use crate::{Config, VERSI, jaringan, log};

/// Satu laporan atau pendaftaran.
const BATAS_KIRIM: Duration = Duration::from_secs(30);
const JEDA_TOKEN_MATI: Duration = Duration::from_secs(15 * 60);

/// `batas`: waktu paling lama satu permintaan.
pub fn http(batas: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0) // POST yang dialihkan berubah jadi GET; lebih baik kode 30x-nya masuk log
        .timeout_global(Some(batas))
        .user_agent(format!("pantauit-agent/{VERSI}"))
        .build()
        .new_agent()
}

/// `send_json` bawaan ureq memakai JSON berspasi; ini yang padat, supaya jauh dari batas 8 KB.
fn post(http: &ureq::Agent, url: &str, token: Option<&str>, isi: &impl Serialize) -> Result<Response<Body>, ureq::Error> {
    let mut r = http.post(url).header("Content-Type", "application/json");
    if let Some(t) = token {
        r = r.header("Authorization", format!("Bearer {t}"));
    }
    r.send(serde_json::to_vec(isi).expect("struct laporan selalu bisa jadi JSON"))
}

/// Alamat server tanpa garis miring di ujung. Token tidak boleh lewat jaringan tanpa HTTPS.
pub fn periksa_alamat(alamat: &str) -> Result<String, String> {
    let a = alamat.trim().trim_end_matches('/');
    let host = |skema: &str| a.strip_prefix(skema).map(|s| s.split(['/', ':']).next().unwrap_or_default());
    let sah = match (host("https://"), host("http://")) {
        (Some(h), _) => !h.is_empty(),
        (_, Some(h)) => matches!(h, "localhost" | "127.0.0.1"),
        _ => false,
    };
    if sah && !a.contains(['"', '@', ' ', '?', '#']) { Ok(a.to_owned()) } else { Err(format!("Alamat server \"{alamat}\" tidak valid. Contoh: https://it.domainmu.com")) }
}

/// Daftarkan PC ini, hasilnya token baru. `token_lama` dari pemasangan sebelumnya ke server yang sama.
pub fn daftar(server: &str, kode: &str, token_lama: Option<String>) -> Result<String, String> {
    let i = Identitas::baca();
    let p = Pendaftaran { kode: kode.into(), hostname: i.hostname, nomor_seri: i.nomor_seri, os: i.os, versi_agent: VERSI.into(), token_lama };
    let mut r = post(&http(BATAS_KIRIM), &format!("{server}/api/agent/daftar"), None, &p).map_err(|e| format!("Server {server} tidak bisa dihubungi: {e}"))?;
    let status = r.status().as_u16();
    let isi = r.body_mut().with_config().limit(64 * 1024).read_to_string().unwrap_or_default();
    if status == 201
        && let Ok(t) = serde_json::from_str::<Terdaftar>(&isi)
    {
        return Ok(t.token);
    }
    // balasan bukan dari PantauIT, misalnya halaman tantangan Cloudflare (EC-14)
    let pesan = serde_json::from_str::<Galat>(&isi).map_or_else(|_| "periksa alamat server dan pengaturan Cloudflare".into(), |g| g.error);
    Err(format!("Pendaftaran ditolak (HTTP {status}): {pesan}"))
}

#[derive(Debug, PartialEq)]
enum Hasil {
    /// alamat yang harus dicek sebelum laporan berikutnya; kosong kecuali PC ini penjaga cabang (FR-19)
    Diterima(Vec<Ipv4Addr>),
    TokenMati,
    Gagal(String),
}

fn kirim(http: &ureq::Agent, cfg: &Config, l: &Laporan) -> Hasil {
    match post(http, &format!("{}/api/agent/lapor", cfg.server), Some(&cfg.token), l) {
        Ok(mut r) if r.status().is_success() => {
            let isi = r.body_mut().with_config().limit(BATAS_BODY as u64).read_to_string().unwrap_or_default();
            Hasil::Diterima(serde_json::from_str::<Tugas>(&isi).unwrap_or_default().cek)
        }
        Ok(r) if r.status().as_u16() == 401 => Hasil::TokenMati,
        Ok(r) => Hasil::Gagal(format!("server membalas HTTP {}", r.status().as_u16())),
        Err(e) => Hasil::Gagal(e.to_string()),
    }
}

/// AC-12.2: 60 ± 10 detik acak, supaya ribuan agent tidak melapor bersamaan. AC-12.4: 15 menit jika token mati.
fn jeda(h: &Hasil) -> Duration {
    match h {
        Hasil::TokenMati => JEDA_TOKEN_MATI,
        _ => Duration::from_millis(rand::random_range(50_000..=70_000)),
    }
}

/// Melapor terus sampai ada sinyal berhenti. Laporan yang gagal dibuang, tidak diantrekan (AC-12.3).
pub fn melapor(cfg: &Config, berhenti: &Receiver<()>) {
    log(&format!("Agent {VERSI} mulai, melapor ke {}", cfg.server));
    let http = http(BATAS_KIRIM);
    let mut kondisi = Kondisi::baru();
    let mut lancar = false;
    let mut dijaga: Vec<Ipv4Addr> = Vec::new();
    loop {
        let mut laporan = kondisi.laporan();
        laporan.cek = jaringan::cek(&dijaga);
        let h = kirim(&http, cfg, &laporan);
        match &h {
            Hasil::Diterima(cek) => {
                if !lancar {
                    log("Laporan diterima server");
                }
                if cek.len() != dijaga.len() {
                    log(&format!("Penjaga cabang: mengecek {} alamat", cek.len()));
                }
                dijaga.clone_from(cek);
            }
            Hasil::TokenMati => log("Token tidak berlaku. Daftarkan ulang agent."),
            Hasil::Gagal(e) => log(&format!("Laporan gagal: {e}")),
        }
        lancar = matches!(h, Hasil::Diterima(_));
        if berhenti.recv_timeout(jeda(&h)) != Err(RecvTimeoutError::Timeout) {
            return log("Agent berhenti");
        }
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    /// Server tiruan: membalas satu status, lalu mengembalikan request yang diterima.
    fn tiruan(balasan: &'static str) -> (Config, thread::JoinHandle<String>) {
        let s = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", s.local_addr().unwrap());
        let t = thread::spawn(move || {
            let (mut c, _) = s.accept().unwrap();
            let mut data = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = c.read(&mut buf).unwrap();
                data.extend(&buf[..n]);
                let teks = String::from_utf8_lossy(&data);
                let panjang = teks.to_lowercase().split_once("content-length: ").and_then(|(_, s)| s.lines().next()?.parse::<usize>().ok());
                let selesai = teks.split_once("\r\n\r\n").is_some_and(|(_, b)| panjang.map_or(b.ends_with("0\r\n\r\n"), |p| b.len() >= p));
                if n == 0 || selesai {
                    break;
                }
            }
            c.write_all(balasan.as_bytes()).unwrap();
            String::from_utf8(data).unwrap()
        });
        (Config { server, token: "abc123".into() }, t)
    }

    fn contoh() -> Laporan {
        serde_json::from_str(r#"{"hostname":"PC","os":"Windows","versi_agent":"1"}"#).unwrap()
    }

    #[test]
    fn balasan_server() {
        let (cfg, t) = tiruan("HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n");
        assert_eq!(kirim(&http(BATAS_KIRIM), &cfg, &contoh()), Hasil::Diterima(vec![]));
        let r = t.join().unwrap().to_lowercase();
        assert!(r.starts_with("post /api/agent/lapor http/1.1") && r.contains("authorization: bearer abc123") && r.contains("\"hostname\":\"pc\""), "{r}");
        // FR-19: penjaga cabang dibalas dengan alamat; isi yang bukan alamat IP membuat semuanya diabaikan
        let (cfg, _t) = tiruan("HTTP/1.1 200 OK\r\ncontent-length: 24\r\nconnection: close\r\n\r\n{\"cek\":[\"192.168.1.50\"]}");
        assert_eq!(kirim(&http(BATAS_KIRIM), &cfg, &contoh()), Hasil::Diterima(vec![Ipv4Addr::new(192, 168, 1, 50)]));
        let (cfg, _t) = tiruan("HTTP/1.1 200 OK\r\ncontent-length: 21\r\nconnection: close\r\n\r\n{\"cek\":[\"evil.test\"]}");
        assert_eq!(kirim(&http(BATAS_KIRIM), &cfg, &contoh()), Hasil::Diterima(vec![]));
        let (cfg, _t) = tiruan("HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        assert_eq!(kirim(&http(BATAS_KIRIM), &cfg, &contoh()), Hasil::TokenMati);
        // EC-14: kode HTTP masuk log; pengalihan tidak diikuti
        let (cfg, _t) = tiruan("HTTP/1.1 302 Found\r\nlocation: /login\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        assert_eq!(kirim(&http(BATAS_KIRIM), &cfg, &contoh()), Hasil::Gagal("server membalas HTTP 302".into()));
        let mati = Config { server: "http://127.0.0.1:9".into(), token: "x".into() };
        assert!(matches!(kirim(&http(BATAS_KIRIM), &mati, &contoh()), Hasil::Gagal(_)));
    }

    #[test]
    fn pesan_gagal_daftar() {
        let (cfg, _t) = tiruan("HTTP/1.1 403 Forbidden\r\ncontent-length: 25\r\nconnection: close\r\n\r\n{\"error\":\"Kode salah 12\"}");
        assert_eq!(daftar(&cfg.server, "X", None).unwrap_err(), "Pendaftaran ditolak (HTTP 403): Kode salah 12");
        let (cfg, _t) = tiruan("HTTP/1.1 403 Forbidden\r\ncontent-length: 6\r\nconnection: close\r\n\r\n<html>");
        assert!(daftar(&cfg.server, "X", None).unwrap_err().contains("Cloudflare"));
        let (cfg, t) = tiruan("HTTP/1.1 201 Created\r\ncontent-length: 13\r\nconnection: close\r\n\r\n{\"token\":\"t\"}");
        assert_eq!(daftar(&cfg.server, "KODE", Some("lama".into())).unwrap(), "t");
        let r = t.join().unwrap();
        assert!(r.contains("\"kode\":\"KODE\"") && r.contains("\"token_lama\":\"lama\""));
    }

    #[test]
    fn jarak_laporan() {
        let banyak: Vec<u64> = (0..500).map(|_| jeda(&Hasil::Diterima(vec![])).as_secs()).collect();
        assert!(banyak.iter().all(|d| (50..=70).contains(d)) && banyak.iter().max() != banyak.iter().min());
        assert_eq!(jeda(&Hasil::TokenMati), Duration::from_secs(900));
        assert!(jeda(&Hasil::Gagal(String::new())).as_secs() <= 70);
    }

    #[test]
    fn berhenti_segera() {
        let _giliran = crate::kondisi::KUNCI_TES.lock().unwrap_or_else(|e| e.into_inner());
        let (cfg, _t) = tiruan("HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n");
        let (tx, rx) = mpsc::channel();
        tx.send(()).unwrap();
        melapor(&cfg, &rx); // kembali tanpa menunggu 60 detik
    }

    #[test]
    fn alamat() {
        assert_eq!(periksa_alamat("https://it.domainmu.com/").unwrap(), "https://it.domainmu.com");
        assert!(periksa_alamat("http://localhost:8080").is_ok());
        for salah in ["it.domainmu.com", "http://it.domainmu.com", "http://localhost.jahat.com", "http://localhost@jahat.com", "https://", "ftp://x"] {
            assert!(periksa_alamat(salah).is_err(), "{salah}");
        }
    }
}
