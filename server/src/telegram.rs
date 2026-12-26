//! FR-24: kabar ke Telegram saat ada masalah baru dan saat masalahnya selesai. Mati selama TELEGRAM_TOKEN kosong.
//!
//! Tiap menit keadaan sekarang dibandingkan dengan yang sudah dikabarkan (tabel `notifikasi`). Kuncinya:
//! - `aset:ID`      aset aktif yang Bermasalah, sampai online lagi
//! - `cabang:ID`    semua perangkat cabang mati bersamaan, sampai ada yang online
//! - `pulih:ID`     15 menit setelah itu, selagi perangkat lainnya menyusul
//! - `cek:ID:soal`  alasan Perlu dicek; disimpan minimal 24 jam, karena suhu disk bisa naik turun di sekitar batasnya
//! - `lepas:ID`     komponen yang tidak terbaca lagi dan belum dicatat ke mana
//! - `putus:ID`     internet cabang yang sempat putus, dikabarkan setelah tersambung lagi
//! - `lambat:ID`    internet cabang yang lambat, sampai lancar lagi
//! - `tiket:ID`     laporan orang cabang lewat link, sampai tiketnya ditutup
//! - `backup`       backup otomatis gagal
//! - `aktif:CHAT`   sapaan pertama

use std::collections::{BTreeMap, HashMap};
use std::process::Stdio;
use std::sync::Mutex;

use serde_json::{Value, json};
use sqlx::SqlitePool;
use tokio::io::AsyncWriteExt;

use crate::aset::{self, Baris, hitung_per_cabang, jam_lokal, sekarang};
use crate::{agent, backup, beranda, jaringan, klien, komponen, tiket};

const API: &str = "https://api.telegram.org";
const SAPAAN: &str = "Notifikasi Arunika Netra aktif. Perangkat yang mati, internet cabang yang putus atau lambat, disk yang perlu dicek, komponen yang dilepas, laporan dari orang cabang, dan backup yang gagal dikabarkan ke sini.";
/// Baris per cabang dalam satu pesan
const MAKS_BARIS: usize = 15;
/// Tunggu PC lain di cabang yang sama ikut ditandai offline, supaya internet yang putus jadi satu kabar.
const JEDA_KABAR: i64 = 120;
const JEDA_PULIH: i64 = 900;
/// Agent membaca ulang komponen tiap jam, jadi yang hilang sudah dipastikan dua kali.
const JEDA_LEPAS: i64 = 5_400;

/// Alasan pengiriman terakhir gagal, untuk beranda Superadmin.
static GAGAL: Mutex<Option<String>> = Mutex::new(None);

pub fn gagal() -> Option<String> {
    GAGAL.lock().ok()?.clone()
}

/// Dipanggil setiap 60 detik.
pub async fn periksa(db: &SqlitePool) {
    let ambil = |k| std::env::var(k).map(|v| v.trim().to_owned()).unwrap_or_default();
    let (token, chat) = (ambil("TELEGRAM_TOKEN"), ambil("TELEGRAM_CHAT_ID"));
    if token.is_empty() || chat.is_empty() {
        return;
    }
    let hasil = kabari(db, API, &token, &chat, sekarang(), agent::masa_tenang()).await.err();
    let Ok(mut g) = GAGAL.lock() else { return };
    if let Some(e) = hasil.as_ref().filter(|_| *g != hasil) {
        tracing::error!("Notifikasi Telegram gagal: {e}"); // sekali saja, dicobanya tiap menit
    }
    *g = hasil;
}

/// `tenang`: server baru menyala (BR-14), jadi baru sapaan yang boleh dikirim.
async fn kabari(db: &SqlitePool, api: &str, token: &str, chat: &str, kini: i64, tenang: bool) -> Result<(), String> {
    let salah_db = |e: sqlx::Error| format!("database: {e}");
    let lama: Vec<(String, i64)> =
        sqlx::query_as("SELECT kunci, unixepoch(sejak) FROM notifikasi").fetch_all(db).await.map_err(salah_db)?;
    let lama: HashMap<String, i64> = lama.into_iter().collect();
    let sapaan = format!("aktif:{chat}");
    if !lama.contains_key(&sapaan) {
        kirim(api, token, chat, SAPAAN).await?;
        sqlx::query("INSERT INTO notifikasi (kunci) VALUES (?)").bind(sapaan).execute(db).await.map_err(salah_db)?;
    }
    if tenang {
        return Ok(());
    }
    let (teks, kunci) = susun(db, &lama, kini).await.map_err(salah_db)?;
    if !teks.is_empty() {
        kirim(api, token, chat, &teks).await?;
    }
    // dicatat setelah terkirim, jadi yang gagal dicoba lagi menit berikutnya
    let simpan = async {
        let kunci = json!(kunci).to_string();
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "DELETE FROM notifikasi WHERE kunci NOT IN (SELECT value FROM json_each(?1)) AND kunci NOT LIKE 'aktif:%'
               AND NOT (kunci LIKE 'cek:%' AND unixepoch(sejak) > ?2 - 86400)",
        )
        .bind(&kunci)
        .bind(kini)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT OR IGNORE INTO notifikasi (kunci) SELECT value FROM json_each(?)").bind(&kunci).execute(&mut *tx).await?;
        tx.commit().await
    };
    simpan.await.map_err(salah_db)
}

/// Pesan untuk yang berubah sejak kabar terakhir (kosong = tidak ada), dan semua kunci yang berlaku sekarang.
async fn susun(db: &SqlitePool, lama: &HashMap<String, i64>, kini: i64) -> sqlx::Result<(String, Vec<String>)> {
    let baris = aset::cari_di(db, None, &aset::Filter::default()).await?;
    let hitungan = hitung_per_cabang(&baris);
    let perlu_dicek = agent::semua_alasan(db).await?;
    let lepas = komponen::tidak_terbaca(db, kini - JEDA_LEPAS).await?;
    let mut internet = jaringan::kabar(db, lama, kini).await?;
    let mut cabang: BTreeMap<(&str, &str, i64), Vec<&Baris>> = BTreeMap::new();
    for b in baris.iter().filter(|b| b.status != "dipensiunkan") {
        cabang.entry((&b.klien, &b.cabang, b.cabang_id)).or_default().push(b);
    }

    let (mut teks, mut kunci) = (Vec::new(), Vec::new());
    for t in tiket::dari_link(db).await? {
        let k = format!("tiket:{}", t.id);
        // yang sudah dikerjakan sebelum sempat dikabarkan tidak perlu dikabarkan lagi
        if lama.contains_key(&k) {
            kunci.push(k);
        } else if t.baru {
            teks.push(format!("{}\n🎫 Tiket dari {}: {}\n{}/tiket/{}", t.tempat, t.pelapor, t.ringkas(), klien::url_publik(), t.id));
            kunci.push(k);
        }
    }
    for ((klien, nama_cabang, id), baris) in cabang {
        let (mut kabar, h) = (Vec::new(), &hitungan[&id]);
        let (putus, pulih) = (format!("cabang:{id}"), format!("pulih:{id}"));
        let masalah: Vec<&Baris> = baris.iter().copied().filter(|b| b.pantau == "bermasalah").collect();
        // perangkat di cabang yang sedang putus atau baru pulih tidak dikabarkan satu-satu
        let mut satu_satu = false;
        if lama.contains_key(&putus) {
            if h.online > 0 {
                kabar.push(format!("🟢 Online lagi, {} dari {} perangkat sudah melapor", h.online, h.terpantau()));
                kunci.push(pulih);
            } else {
                kunci.push(putus);
            }
        } else if lama.get(&pulih).is_some_and(|t| kini - t < JEDA_PULIH) {
            kunci.push(pulih);
        } else if let Some((n, jam)) = beranda::cabang_putus(&masalah, h) {
            kabar.push(format!("🔴 {n} perangkat mati bersamaan, terakhir melapor {jam}. Mungkin internet atau listriknya putus."));
            kunci.push(putus);
        } else {
            satu_satu = true;
        }
        let (isi, k) = internet.remove(&id).unwrap_or_default();
        kabar.extend(isi);
        kunci.extend(k);

        for b in baris.iter().filter(|b| b.status == "aktif") {
            let nama = b.alias.as_ref().map_or_else(|| b.nama.clone(), |a| format!("{} ({a})", b.nama));
            let k = format!("aset:{}", b.id);
            if lama.contains_key(&k) {
                if b.pantau == "online" {
                    kabar.push(format!("🟢 {nama} online lagi"));
                } else {
                    kunci.push(k);
                }
            } else if satu_satu && b.pantau == "bermasalah" && b.terakhir_unix.is_none_or(|t| kini - t >= agent::batas_lapor() + JEDA_KABAR) {
                kabar.push(format!("🔴 {nama} tidak melapor{}", sejak(kini, b)));
                kunci.push(k);
            }
            for alasan in perlu_dicek.get(&b.id).into_iter().flatten() {
                let k = format!("cek:{}:{}", b.id, soal(alasan));
                if !lama.contains_key(&k) {
                    kabar.push(format!("🟡 {nama} perlu dicek. {alasan}"));
                }
                kunci.push(k);
            }
            for (_, komponen, judul) in lepas.iter().filter(|l| l.0 == b.id) {
                let k = format!("lepas:{komponen}");
                if !lama.contains_key(&k) {
                    kabar.push(format!("🟡 {nama}: {judul} tidak terpasang lagi. Catat ke mana di menu Sparepart."));
                }
                kunci.push(k);
            }
        }
        if !kabar.is_empty() {
            let sisa = kabar.len().saturating_sub(MAKS_BARIS);
            kabar.truncate(MAKS_BARIS);
            if sisa > 0 {
                kabar.push(format!("…dan {sisa} lainnya"));
            }
            teks.push(format!("{klien}, {nama_cabang}\n{}", kabar.join("\n")));
        }
    }

    match backup::info(db).await?.gagal {
        Some(alasan) => {
            if !lama.contains_key("backup") {
                teks.push(format!("🔴 Backup otomatis gagal: {alasan}"));
            }
            kunci.push("backup".into());
        }
        None if lama.contains_key("backup") => teks.push("🟢 Backup otomatis berhasil lagi".into()),
        None => {}
    }
    Ok((potong(teks.join("\n\n")), kunci))
}

/// " sejak 10:05" di zona cabangnya, atau " sejak 3 hari lalu"
fn sejak(kini: i64, b: &Baris) -> String {
    match b.terakhir_unix {
        Some(t) if kini - t < 86_400 => format!(" sejak {}", jam_lokal(t, b.offset)),
        Some(t) => format!(" sejak {} hari lalu", (kini - t) / 86_400),
        None => String::new(),
    }
}

/// "Drive C: sisa 9%" dan "Drive C: sisa 8%" satu soal. Angkanya selalu di kata terakhir; angka di nama disk ikut membedakan.
fn soal(alasan: &str) -> String {
    let (awal, akhir) = alasan.rsplit_once(' ').unwrap_or(("", alasan));
    format!("{awal} {}", akhir.trim_start_matches(|c: char| c.is_ascii_digit()))
}

/// Batas Telegram 4096 karakter (UTF-16) per pesan.
fn potong(mut teks: String) -> String {
    let mut n = 0;
    let lewat = teks.char_indices().find(|(_, c)| {
        n += c.len_utf16();
        n > 4000
    });
    if let Some((i, _)) = lewat {
        teks.truncate(teks[..i].rfind('\n').unwrap_or(i));
        teks.push_str("\n…dan lainnya, lihat di Arunika Netra");
    }
    teks
}

/// Lewat curl bawaan Windows, supaya server tidak perlu library HTTP sendiri (daftar library di PRD).
/// Alamat dan isinya dikirim lewat stdin, jadi token tidak tampil di daftar proses.
async fn kirim(api: &str, token: &str, chat: &str, teks: &str) -> Result<(), String> {
    let isi = json!({ "chat_id": chat, "text": teks, "link_preview_options": { "is_disabled": true } }).to_string();
    let kutip = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let setelan = format!(
        "url = \"{}\"\nheader = \"Content-Type: application/json\"\ndata-raw = \"{}\"\n",
        kutip(&format!("{api}/bot{token}/sendMessage")),
        kutip(&isi)
    );
    let jalan = async {
        let mut curl = tokio::process::Command::new("curl.exe")
            .args(["-q", "--silent", "--show-error", "--globoff", "--max-time", "20", "--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        if let Some(mut masuk) = curl.stdin.take() {
            masuk.write_all(setelan.as_bytes()).await?;
        }
        curl.wait_with_output().await
    };
    let hasil = jalan.await.map_err(|e| format!("curl.exe tidak bisa dijalankan: {e}"))?;
    let balasan: Value = serde_json::from_slice(&hasil.stdout).unwrap_or_default();
    if balasan["ok"] == true {
        return Ok(());
    }
    Err(match balasan["description"].as_str() {
        Some(d) => d.to_owned(),
        None => String::from_utf8_lossy(&hasil.stderr).trim().to_owned(),
    })
}

#[cfg(test)]
mod tes {
    use std::sync::Arc;

    use axum::{Json, Router, extract::State, routing::post};

    use super::*;
    use crate::aset::tes::{Uji, data, siapkan};
    use crate::aset::waktu_lokal;
    use crate::klien::{DataCabang, simpan_cabang};

    type Kotak = Arc<Mutex<(bool, Vec<Value>)>>;

    /// Telegram tiruan di komputer ini. `.0` = menolak semua pesan.
    async fn tiruan() -> (String, Kotak) {
        let kotak = Kotak::default();
        async fn terima(State(k): State<Kotak>, Json(isi): Json<Value>) -> Json<Value> {
            let mut k = k.lock().unwrap();
            if k.0 {
                return Json(json!({ "ok": false, "error_code": 401, "description": "Unauthorized" }));
            }
            k.1.push(isi);
            Json(json!({ "ok": true, "result": {} }))
        }
        let app = Router::new().route("/bot1:ABC/sendMessage", post(terima)).with_state(kotak.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let alamat = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (alamat, kotak)
    }

    /// Cabang Medan dan Binjai dipantau sekarang, jam berapa pun tes ini dijalankan.
    async fn berjadwal(u: &Uji) {
        let (_, kini) = waktu_lokal(sekarang(), 420);
        let jam = |m: i32| format!("{:02}:{:02}", m.rem_euclid(1440) / 60, m.rem_euclid(1440) % 60);
        for (id, nama) in [(u.medan, "Medan"), (u.binjai, "Binjai")] {
            let d = DataCabang { nama: nama.into(), offset: 420, aktif: true, hari: 127, mulai: jam(kini - 60), selesai: jam(kini + 60), ..Default::default() };
            simpan_cabang(&u.db, &u.admin, 1, Some(id), &d).await.unwrap();
        }
    }

    async fn pc(u: &Uji, nama: &str, cabang: i64) -> i64 {
        let id = aset::simpan(&u.db, &u.admin, None, &data(nama, cabang)).await.unwrap();
        sqlx::query("INSERT INTO agent (aset_id, token_hash, aktif, hostname, os, versi_agent, status_koneksi, terakhir_melapor) VALUES (?1, ?1, 1, 'x', 'x', '1', 'online', strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))")
            .bind(id)
            .execute(&u.db)
            .await
            .unwrap();
        id
    }

    /// `menit` lalu terakhir melapor
    async fn koneksi(u: &Uji, id: i64, status: &str, menit: i64) {
        sqlx::query("UPDATE agent SET status_koneksi = ?2, terakhir_melapor = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', -?3 || ' minutes') WHERE aset_id = ?1")
            .bind(id)
            .bind(status)
            .bind(menit)
            .execute(&u.db)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn kabar_telegram() {
        let u = siapkan().await;
        berjadwal(&u).await;
        let (api, kotak) = tiruan().await;
        // jalan satu menit: pesan yang terkirim, atau alasan gagalnya
        let menit_ke = async |detik: i64| {
            let hasil = kabari(&u.db, &api, "1:ABC", "-100", sekarang() + detik, false).await;
            let pesan: Vec<String> = kotak.lock().unwrap().1.drain(..).map(|p| p["text"].as_str().unwrap().to_owned()).collect();
            hasil.map(|_| pesan.join("\n---\n"))
        };
        let menit = async || menit_ke(0).await.unwrap();
        // aksara, kutip, dan garis miring harus sampai apa adanya
        let kasir = pc(&u, r#"KASIR "2" é\n 🖨"#, u.medan).await;
        let (admin, gudang) = (pc(&u, "PC-ADMIN", u.medan).await, pc(&u, "PC-GUDANG", u.medan).await);
        let binjai = pc(&u, "PC-BINJAI", u.binjai).await;
        assert_eq!((menit().await, menit().await), (SAPAAN.to_owned(), String::new()));

        // AC-24.1: baru ditandai offline → ditunggu dulu, siapa tahu secabang
        koneksi(&u, kasir, "offline", 6).await;
        assert_eq!(menit().await, "");
        koneksi(&u, kasir, "offline", 8).await;
        kabari(&u.db, &api, "1:ABC", "-100", sekarang(), true).await.unwrap(); // server baru menyala: belum ada kabar
        let pesan = menit().await;
        assert_eq!(pesan.matches("KASIR").count(), 1);
        assert!(pesan.starts_with("Klien A, Medan\n🔴 KASIR \"2\" é\\n 🖨 tidak melapor sejak ") && pesan.lines().count() == 2, "{pesan}");
        assert_eq!(menit().await, "");
        koneksi(&u, kasir, "online", 0).await;
        assert_eq!((menit().await, menit().await), ("Klien A, Medan\n🟢 KASIR \"2\" é\\n 🖨 online lagi".to_owned(), String::new()));

        // AC-24.2: satu cabang mati bersamaan → satu kabar, dan satu lagi saat pulih
        for id in [kasir, admin, gudang] {
            koneksi(&u, id, "offline", 6).await;
        }
        let pesan = menit().await;
        assert!(pesan.starts_with("Klien A, Medan\n🔴 3 perangkat mati bersamaan") && pesan.lines().count() == 2, "{pesan}");
        koneksi(&u, gudang, "offline", 20).await;
        assert_eq!(menit().await, "");
        koneksi(&u, kasir, "online", 0).await;
        koneksi(&u, admin, "online", 0).await;
        assert_eq!((menit().await, menit().await), ("Klien A, Medan\n🟢 Online lagi, 2 dari 3 perangkat sudah melapor".to_owned(), String::new()));
        // yang tidak ikut kembali baru dikabarkan 15 menit kemudian; AC-24.3: gagal kirim dicoba lagi
        kotak.lock().unwrap().0 = true;
        assert_eq!(menit_ke(JEDA_PULIH + 5).await, Err("Unauthorized".to_owned()));
        kotak.lock().unwrap().0 = false;
        let pesan = menit_ke(JEDA_PULIH + 5).await.unwrap();
        assert!(pesan.starts_with("Klien A, Medan\n🔴 PC-GUDANG tidak melapor sejak ") && pesan.lines().count() == 2, "{pesan}");
        // status Rusak = sudah ditangani orang
        sqlx::query("UPDATE aset SET status = 'rusak' WHERE id IN (?, ?)").bind(gudang).bind(binjai).execute(&u.db).await.unwrap();
        koneksi(&u, binjai, "offline", 60).await;
        assert_eq!(menit().await, "");

        // AC-24.4: alasan baru dikabarkan, angka yang berubah atau naik turun dalam 24 jam tidak
        let drive = async |sisa: i64, dicek: bool| {
            sqlx::query("UPDATE agent SET perlu_dicek = ?, drive = ? WHERE aset_id = ?")
                .bind(dicek)
                .bind(json!([{ "huruf": "C", "total_gb": 100, "sisa_persen": sisa }]).to_string())
                .bind(admin)
                .execute(&u.db)
                .await
                .unwrap();
        };
        drive(8, true).await;
        assert_eq!(menit().await, "Klien A, Medan\n🟡 PC-ADMIN perlu dicek. Drive C: sisa 8%");
        drive(12, false).await;
        assert_eq!(menit().await, "");
        drive(7, true).await;
        assert_eq!(menit().await, "");
        drive(12, false).await;
        assert_eq!(menit_ke(86_500).await.unwrap(), "");
        drive(7, true).await;
        assert_eq!(menit().await, "Klien A, Medan\n🟡 PC-ADMIN perlu dicek. Drive C: sisa 7%");

        // AC-24.5: komponen yang hilang dari laporan, setelah 90 menit
        sqlx::query("INSERT INTO komponen (aset_id, jenis, nama, kapasitas, otomatis, dilepas_at) VALUES (?, 'ram', 'Kingston KF3200', 8192, 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour'))")
            .bind(admin)
            .execute(&u.db)
            .await
            .unwrap();
        assert_eq!(menit().await, "");
        assert_eq!(menit_ke(1_805).await.unwrap(), "Klien A, Medan\n🟡 PC-ADMIN: Kingston KF3200, 8 GB tidak terpasang lagi. Catat ke mana di menu Sparepart.");
        assert_eq!(menit_ke(1_805).await.unwrap(), "");

        // AC-24.6: laporan orang cabang dikabarkan sekali; yang dicatat IT tidak
        let tiket = async |pelapor: &str, oleh: Option<i64>| {
            sqlx::query("INSERT INTO tiket (cabang_id, kode, pelapor, perangkat, masalah, dibuat_oleh) VALUES (?, ?, ?, 'printer kasir', 'Kertas' || char(10) || 'nyangkut', ?)")
                .bind(u.binjai)
                .bind(crate::klien::kode_baru())
                .bind(pelapor)
                .bind(oleh)
                .execute(&u.db)
                .await
                .unwrap();
        };
        tiket("Rina", None).await;
        tiket("Budi", Some(1)).await;
        let pesan = menit_ke(1_805).await.unwrap();
        assert!(pesan.starts_with("Klien A, Binjai\n🎫 Tiket dari Rina: printer kasir, Kertas nyangkut\nhttp") && pesan.ends_with("/tiket/1"), "{pesan}");
        for status in ["dikerjakan", "baru"] {
            sqlx::query("UPDATE tiket SET status = ?").bind(status).execute(&u.db).await.unwrap();
            assert_eq!(menit_ke(1_805).await.unwrap(), "", "{status}");
        }

        // AC-26.5: internet yang sempat putus ikut di kabar cabangnya
        sqlx::raw_sql(
            "INSERT INTO jaringan_cabang (cabang_id, diukur_at) VALUES (1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));
             INSERT INTO gangguan_internet (cabang_id, jenis, mulai, selesai, router)
             VALUES (1, 'putus', strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-20 minutes'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), 1)",
        )
        .execute(&u.db)
        .await
        .unwrap();
        let pesan = menit_ke(1_805).await.unwrap();
        assert!(pesan.starts_with("Klien A, Medan\n🟢 Internet kembali setelah putus 20 menit (") && pesan.lines().count() == 2, "{pesan}");
        assert_eq!(menit_ke(1_805).await.unwrap(), "");

        for (status, pesan) in [("disk penuh", "🔴 Backup otomatis gagal: disk penuh"), ("berhasil", "🟢 Backup otomatis berhasil lagi")] {
            sqlx::query("INSERT OR REPLACE INTO info_sistem (kunci, nilai) VALUES ('backup_terakhir_status', ?)").bind(status).execute(&u.db).await.unwrap();
            assert_eq!((menit_ke(1_805).await.unwrap(), menit_ke(1_805).await.unwrap()), (pesan.to_owned(), String::new()));
        }
    }

    #[test]
    fn pesan_panjang_dipotong() {
        let panjang = potong("🔴 baris\n".repeat(1000));
        assert!(panjang.encode_utf16().count() <= 4096 && panjang.ends_with("🔴 baris\n…dan lainnya, lihat di Arunika Netra"));
        assert_eq!(potong("pendek".into()), "pendek");
        assert_eq!([soal("Drive C: sisa 9%"), soal("Disk Samsung 980: 61°C"), soal("/data2 sisa 5%")], ["Drive C: sisa %", "Disk Samsung 980: °C", "/data2 sisa %"]);
    }
}
