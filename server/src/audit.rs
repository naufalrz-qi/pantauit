//! Pencatat audit (NFR-06) dan halaman log audit (FR-09).

use askama::Template;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{SqliteExecutor, SqlitePool};

use crate::aset::{Opsi, PER_HALAMAN, label, opsi, tanggal_jam};
use crate::auth::Sesi;
use crate::web::{angka, gagal_server, halaman, isi, query};

/// Catat kolom yang berubah sebagai `"kolom": [lama, baru]`.
pub fn beda<T: PartialEq + Serialize>(detail: &mut Map<String, Value>, kolom: &str, lama: T, baru: T) {
    if lama != baru {
        detail.insert(kolom.to_owned(), json!([lama, baru]));
    }
}

/// Satu baris audit_log. Isi yang perlu saja, sisanya `..Default::default()`.
/// `detail` hanya berisi kolom yang berubah, tidak pernah password, hash, atau token (AC-09.4).
#[derive(Default)]
pub struct Audit<'a> {
    pub pengguna_id: Option<i64>,
    pub aksi: &'a str,
    pub objek_tipe: Option<&'a str>,
    pub objek_id: Option<i64>,
    pub klien_id: Option<i64>,
    pub detail: Option<Value>,
    pub ip: Option<&'a str>,
}

/// Bisa dipanggil dengan `&pool` atau `&mut *tx` supaya ikut transaction yang sama (NFR-04).
pub async fn catat<'e>(db: impl SqliteExecutor<'e>, a: Audit<'_>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO audit_log (pengguna_id, aksi, objek_tipe, objek_id, klien_id, detail, ip) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(a.pengguna_id)
    .bind(a.aksi)
    .bind(a.objek_tipe)
    .bind(a.objek_id)
    .bind(a.klien_id)
    .bind(a.detail.map(|d| d.to_string()))
    .bind(a.ip)
    .execute(db)
    .await?;
    Ok(())
}

// ---------- Halaman log audit (FR-09), hanya Superadmin ----------

/// Semua aksi yang dicatat (NFR-06) dan namanya di layar.
const AKSI: [(&str, &str); 37] = [
    ("login.sukses", "Login"),
    ("login.gagal", "Login gagal"),
    ("logout", "Keluar"),
    ("pengguna.buat", "Tambah pengguna"),
    ("pengguna.ubah", "Ubah pengguna"),
    ("pengguna.ganti_password", "Ganti password"),
    ("klien.buat", "Tambah klien"),
    ("klien.ubah", "Ubah klien"),
    ("cabang.buat", "Tambah cabang"),
    ("cabang.ubah", "Ubah cabang"),
    ("cabang.buat_ulang_kode", "Buat ulang kode"),
    ("cabang.link_laporan", "Buat link laporan"),
    ("cabang.matikan_link", "Matikan link laporan"),
    ("cabang.cari_perangkat", "Cari perangkat"),
    ("libur.buat", "Tambah hari libur"),
    ("libur.hapus", "Hapus hari libur"),
    ("aset.buat", "Tambah aset"),
    ("aset.ubah", "Ubah aset"),
    ("aset.hapus", "Hapus aset"),
    ("aset.import", "Impor aset"),
    ("tiket.buat", "Catat tiket"),
    ("tiket.ubah", "Ubah tiket"),
    ("tiket.hapus", "Hapus tiket"),
    ("aktivitas.buat", "Catat aktivitas"),
    ("aktivitas.ubah", "Ubah aktivitas"),
    ("aktivitas.hapus", "Hapus aktivitas"),
    ("agent.daftar", "Daftar agent"),
    ("agent.cabut", "Cabut token"),
    ("agent.isi_aset", "Agent mengisi aset"),
    ("agent.komponen", "Komponen berubah"),
    ("agent.ubah_ip", "Alamat IP pindah"),
    ("komponen.buat", "Tambah komponen"),
    ("komponen.ubah", "Ubah komponen"),
    ("komponen.hapus", "Hapus komponen"),
    ("backup.unduh", "Unduh backup"),
    ("backup.gagal", "Backup otomatis gagal"),
    ("restore", "Restore"),
];

#[derive(sqlx::FromRow)]
struct Baris {
    aksi: String,
    pengguna: Option<String>,
    objek: Option<String>,
    detail: Option<String>,
    ip: Option<String>,
    /// "2026-12-18T09:41" WIB (NFR-05)
    waktu: String,
    total: i64,
}

/// Satu nilai JSON untuk dibaca manusia.
fn nilai(v: &Value) -> String {
    let s = match v {
        Value::Null => "kosong".into(),
        Value::Array(a) if a.is_empty() => "kosong".into(),
        Value::Bool(b) => if *b { "ya" } else { "tidak" }.into(),
        Value::String(s) => s.replace('\n', " "),
        Value::Array(a) => a.iter().map(nilai).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    };
    if s.chars().count() > 80 { s.chars().take(80).chain(['…']).collect() } else { s }
}

/// `{"status":["aktif","rusak"]}` → "status: aktif → rusak"; nilai tunggal → "file: x.csv".
fn ringkas(detail: &str) -> Option<String> {
    let Ok(Value::Object(m)) = serde_json::from_str(detail) else { return None };
    let bagian: Vec<String> = m
        .iter()
        .map(|(k, v)| {
            let k = k.replace('_', " ");
            match v {
                Value::Array(a) if a.len() == 2 => format!("{k}: {} → {}", nilai(&a[0]), nilai(&a[1])),
                v => format!("{k}: {}", nilai(v)),
            }
        })
        .collect();
    (!bagian.is_empty()).then(|| bagian.join("; "))
}

/// Satu baris "Riwayat perubahan" di detail aset.
pub struct Perubahan {
    pub siapa: String,
    pub isi: String,
    /// di zona cabang, tanpa nama zona
    pub waktu: String,
}

/// Perubahan data satu aset (FR-21), 20 terakhir. Hanya kolom yang boleh dilihat semua orang yang bisa membuka asetnya:
/// harga beli, catatan, alamat IP, dan ID RustDesk tidak ikut (BR-22).
pub async fn riwayat_aset(db: &SqlitePool, aset_id: i64, offset: i64) -> sqlx::Result<Vec<Perubahan>> {
    const TAMPIL: [&str; 9] = ["nama", "alias", "jenis", "status", "cabang_id", "pemakai", "merek", "model", "nomor_seri"];
    let rows: Vec<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT p.username, l.detail, strftime('%Y-%m-%dT%H:%M', l.waktu, ?2 || ' minutes')
         FROM audit_log l LEFT JOIN pengguna p ON p.id = l.pengguna_id
         WHERE l.objek_tipe = 'aset' AND l.objek_id = ?1 AND l.aksi IN ('aset.ubah', 'agent.isi_aset') AND l.detail IS NOT NULL
         ORDER BY l.id DESC LIMIT 100",
    )
    .bind(aset_id)
    .bind(offset)
    .fetch_all(db)
    .await?;
    let cabang: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, nama FROM cabang WHERE klien_id = (SELECT klien_id FROM aset WHERE id = ?)").bind(aset_id).fetch_all(db).await?;
    let nama_cabang = |v: &Value| cabang.iter().find(|c| Some(c.0) == v.as_i64()).map_or(Value::Null, |c| json!(c.1));
    let hasil = rows.into_iter().filter_map(|(siapa, detail, waktu)| {
        let Ok(Value::Object(mut m)) = serde_json::from_str(&detail) else { return None };
        m.retain(|k, _| TAMPIL.contains(&k.as_str()));
        if let Some(Value::Array(a)) = m.remove("cabang_id") {
            m.insert("cabang".into(), a.iter().map(nama_cabang).collect());
        }
        Some(Perubahan { siapa: siapa.unwrap_or("Agent".into()), isi: ringkas(&Value::Object(m).to_string())?, waktu: tanggal_jam(&waktu) })
    });
    Ok(hasil.take(20).collect())
}

impl Baris {
    fn aksi(&self) -> String {
        let label = label(&AKSI, &self.aksi);
        let label = if label.is_empty() { self.aksi.as_str() } else { label };
        self.objek.as_ref().map_or_else(|| label.to_owned(), |o| format!("{label} {o}"))
    }
    fn siapa(&self) -> &str {
        match &self.pengguna {
            Some(p) => p,
            None if self.aksi.starts_with("agent.") => "Agent",
            None if self.aksi == "tiket.buat" => "Link laporan",
            None if self.aksi.starts_with("login.") => "–",
            None => "Sistem",
        }
    }
    fn perubahan(&self) -> Option<String> {
        self.detail.as_deref().and_then(ringkas)
    }
    fn waktu(&self) -> String {
        tanggal_jam(&self.waktu)
    }
}

#[derive(Deserialize, Default)]
pub struct Filter {
    /// id pengguna, atau "sistem" = tanpa pengguna
    pengguna: Option<String>,
    aksi: Option<String>,
    dari: Option<String>,
    sampai: Option<String>,
    hal: Option<String>,
}

async fn cari(db: &SqlitePool, f: &Filter, lewati: i64) -> sqlx::Result<Vec<Baris>> {
    // tanggal filter dalam WIB
    sqlx::query_as(
        "SELECT l.aksi, p.username AS pengguna, l.detail, l.ip, strftime('%Y-%m-%dT%H:%M', l.waktu, '+7 hours') AS waktu,
                CASE l.objek_tipe
                  WHEN 'aset' THEN CASE l.aksi WHEN 'aset.hapus' THEN l.detail ->> 'nama' ELSE (SELECT nama FROM aset WHERE id = l.objek_id) END
                  WHEN 'klien' THEN (SELECT nama FROM klien WHERE id = l.objek_id)
                  WHEN 'cabang' THEN (SELECT nama FROM cabang WHERE id = l.objek_id)
                  WHEN 'pengguna' THEN (SELECT username FROM pengguna WHERE id = l.objek_id)
                  WHEN 'tiket' THEN '#' || l.objek_id
                END AS objek,
                count(*) OVER () AS total
         FROM audit_log l LEFT JOIN pengguna p ON p.id = l.pengguna_id
         WHERE (?1 IS NULL OR l.pengguna_id = ?1)
           AND (?2 = 0 OR l.pengguna_id IS NULL)
           AND (?3 IS NULL OR l.aksi = ?3)
           AND (?4 IS NULL OR l.waktu >= strftime('%Y-%m-%dT%H:%M:%SZ', ?4, '-7 hours'))
           AND (?5 IS NULL OR l.waktu < strftime('%Y-%m-%dT%H:%M:%SZ', ?5, '+1 day', '-7 hours'))
         ORDER BY l.waktu DESC, l.id DESC
         LIMIT ?6 OFFSET ?7",
    )
    .bind(angka(&f.pengguna))
    .bind(isi(&f.pengguna) == Some("sistem"))
    .bind(isi(&f.aksi))
    .bind(isi(&f.dari))
    .bind(isi(&f.sampai))
    .bind(PER_HALAMAN as i64)
    .bind(lewati)
    .fetch_all(db)
    .await
}

#[derive(Template)]
#[template(path = "audit.html")]
struct Halaman {
    menu: &'static str,
    sesi: Sesi,
    /// (id, username, terpilih)
    pengguna: Vec<(i64, String, bool)>,
    sistem: bool,
    aksi: Vec<Opsi>,
    dari_tgl: String,
    sampai_tgl: String,
    jumlah_filter: usize,
    baris: Vec<Baris>,
    total: i64,
    dari: i64,
    sampai: i64,
    hal: i64,
    query: String,
}

/// GET /audit
pub async fn daftar(State(db): State<SqlitePool>, sesi: Sesi, Query(f): Query<Filter>) -> Response {
    if let Err(r) = sesi.wajib_superadmin() {
        return r; // AC-09.2
    }
    let hal = angka(&f.hal).unwrap_or(1).clamp(1, 100_000);
    let dari = (hal - 1) * PER_HALAMAN as i64;
    let pengguna = sqlx::query_as("SELECT id, username, id IS ? FROM pengguna ORDER BY username").bind(angka(&f.pengguna)).fetch_all(&db);
    let (baris, pengguna) = match tokio::try_join!(cari(&db, &f, dari), pengguna) {
        Ok(x) => x,
        Err(e) => return gagal_server(e),
    };
    let h = Halaman {
        menu: "audit",
        sesi,
        pengguna,
        sistem: isi(&f.pengguna) == Some("sistem"),
        aksi: opsi(&AKSI, isi(&f.aksi).unwrap_or_default()),
        dari_tgl: isi(&f.dari).unwrap_or_default().to_owned(),
        sampai_tgl: isi(&f.sampai).unwrap_or_default().to_owned(),
        jumlah_filter: [&f.pengguna, &f.aksi, &f.dari, &f.sampai].iter().filter(|v| isi(v).is_some()).count(),
        total: baris.first().map_or(0, |b| b.total),
        dari,
        sampai: dari + baris.len() as i64,
        baris,
        hal,
        query: query(&[("pengguna", &f.pengguna), ("aksi", &f.aksi), ("dari", &f.dari), ("sampai", &f.sampai)]),
    };
    halaman(StatusCode::OK, h)
}

#[cfg(test)]
mod tes {
    use super::*;
    use crate::aset::tes::{data, siapkan};

    #[test]
    fn detail_mudah_dibaca() {
        assert_eq!(ringkas(r#"{"status":["aktif","rusak"],"harga_beli":[null,12500000]}"#).unwrap(), "harga beli: kosong → 12500000; status: aktif → rusak");
        assert_eq!(ringkas(r#"{"file":"aset.csv","jumlah":5}"#).unwrap(), "file: aset.csv; jumlah: 5");
        assert_eq!(ringkas(r#"{"klien":[[1],[1,2]]}"#).unwrap(), "klien: 1 → 1, 2");
        assert_eq!(ringkas(r#"{"cabang":[[],[3]]}"#).unwrap(), "cabang: kosong → 3");
        assert_eq!(ringkas(r#"{"aktif":[true,false]}"#).unwrap(), "aktif: ya → tidak");
        assert_eq!(ringkas("{}"), None);
        assert!(ringkas(&json!({ "keterangan": "é".repeat(500) }).to_string()).unwrap().chars().count() < 100);
    }

    #[tokio::test]
    async fn filter_log() {
        let u = siapkan().await;
        let id = crate::aset::simpan(&u.db, &u.admin, None, &data("PC-01", u.medan)).await.unwrap();
        // AC-09.1
        let d = crate::aset::Data { status: "rusak".into(), versi: 1, ..data("PC-01", u.medan) };
        crate::aset::simpan(&u.db, &u.admin, Some(id), &d).await.unwrap();
        catat(&u.db, Audit { aksi: "backup.gagal", ..Default::default() }).await.unwrap();
        // 17 Des 2026 23:30 UTC = 18 Des 06:30 WIB
        sqlx::query("UPDATE audit_log SET waktu = CASE aksi WHEN 'aset.ubah' THEN '2026-12-17T23:30:00Z' ELSE '2026-12-17T10:00:00Z' END").execute(&u.db).await.unwrap();

        let f = |pengguna: &str, aksi: &str, dari: &str, sampai: &str| Filter {
            pengguna: Some(pengguna.into()),
            aksi: Some(aksi.into()),
            dari: Some(dari.into()),
            sampai: Some(sampai.into()),
            hal: None,
        };
        let b = cari(&u.db, &f("1", "", "2026-12-18", "2026-12-18"), 0).await.unwrap();
        assert_eq!((b.len(), b[0].aksi().as_str(), b[0].siapa()), (1, "Ubah aset PC-01", "admin"));
        assert_eq!((b[0].perubahan().unwrap().as_str(), b[0].waktu().as_str()), ("status: aktif → rusak", "18 Des 2026, 06:30"));
        assert!(cari(&u.db, &f("", "aset.ubah", "", "2026-12-17"), 0).await.unwrap().is_empty());
        let b = cari(&u.db, &f("sistem", "", "", ""), 0).await.unwrap();
        assert_eq!(b.iter().map(|b| (b.aksi(), b.siapa())).collect::<Vec<_>>(), [("Backup otomatis gagal".to_owned(), "Sistem")]);
        // aset yang sudah dihapus tetap bernama di log
        crate::aset::hapus_aset(&u.db, &u.admin, id).await.unwrap();
        assert_eq!(cari(&u.db, &f("", "aset.hapus", "", ""), 0).await.unwrap()[0].aksi(), "Hapus aset PC-01");
    }
}
