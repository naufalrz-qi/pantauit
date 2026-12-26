mod agent;
mod aktivitas;
mod aset;
mod audit;
mod auth;
mod backup;
mod beranda;
mod impor;
mod jaringan;
mod klien;
mod komponen;
mod libur;
mod pengguna;
mod telegram;
mod tiket;
mod web;

/// Versi server. Juga ditempel di alamat CSS/JS/ikon (`?v=`) supaya browser mengambil yang baru setelah update,
/// walau proxy seperti Cloudflare mengganti header cache-nya.
pub const VERSI: &str = env!("CARGO_PKG_VERSION");

use std::{env, error::Error, future::IntoFuture, str::FromStr, time::Duration};

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use tokio::sync::oneshot;
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::fmt::writer::MakeWriterExt;

type Hasil<T = ()> = Result<T, Box<dyn Error>>;

/// Skema database; dipakai saat membuka database dan memeriksa file restore.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

const NAMA_SERVICE: &str = "PantauIT";
const BATAS_BERHENTI: Duration = Duration::from_secs(10);
const CARA_PAKAI: &str = "Pakai: pantauit-server [service | buat-superadmin --username NAMA]";

struct Config {
    database_url: String,
    bind_addr: String,
    log_dir: String,
}

impl Config {
    fn baca() -> Hasil<Self> {
        if let Err(e) = dotenvy::dotenv()
            && !e.not_found()
        {
            return Err(format!("File .env tidak bisa dibaca: {e}").into());
        }
        let ambil = |k: &str, bawaan: &str| env::var(k).unwrap_or_else(|_| bawaan.into());
        Ok(Config {
            database_url: ambil("DATABASE_URL", "sqlite:pantauit.db"),
            bind_addr: ambil("BIND_ADDR", "127.0.0.1:8080"),
            log_dir: ambil("LOG_DIR", "logs"),
        })
    }
}

/// Batas angka dari `.env`; nilai bawaan dipakai jika kosong atau bukan angka.
pub fn env_angka(kunci: &str, bawaan: i64) -> i64 {
    env::var(kunci).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(bawaan)
}

fn main() -> std::process::ExitCode {
    match perintah() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn perintah() -> Hasil {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => jalankan(None),
        Some("service") => {
            // Service mulai di C:\Windows\System32; pindah ke folder exe supaya .env, static\, dan database ketemu.
            env::set_current_dir(env::current_exe()?.parent().ok_or("folder exe tidak ditemukan")?)?;
            service::mulai()
        }
        Some("buat-superadmin") => buat_superadmin(&args[1..]),
        Some(x) => Err(format!("Perintah tidak dikenal: {x}\n{CARA_PAKAI}").into()),
    }
}

/// Menjalankan web server sampai Ctrl+C (konsol) atau sinyal stop dari Windows service.
fn jalankan(stop: Option<oneshot::Receiver<()>>) -> Hasil {
    let cfg = Config::baca()?;
    let _log = mulai_log(&cfg.log_dir, stop.is_none())?;
    let hasil = tokio::runtime::Runtime::new()?.block_on(async {
        let db = buka_db(&cfg.database_url).await?;
        let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await.map_err(|e| format!("BIND_ADDR={} tidak bisa dipakai: {e}", cfg.bind_addr))?;
        if !listener.local_addr()?.ip().is_loopback() {
            // NFR-02: dari luar, header CF-Connecting-IP bisa dipalsukan untuk melewati batas percobaan login
            return Err(format!("BIND_ADDR={} ditolak, harus 127.0.0.1. Akses dari luar lewat Cloudflare Tunnel.", cfg.bind_addr).into());
        }
        agent::mulai_masa_tenang(); // BR-14
        let tugas = tokio::spawn(tugas_berkala(db.clone()));
        tracing::info!("Arunika Netra {} jalan di http://{}", VERSI, cfg.bind_addr);
        let (tx, diminta_stop) = oneshot::channel();
        let layani = axum::serve(listener, web::router(db)).with_graceful_shutdown(async move {
            match stop {
                Some(rx) => drop(rx.await),
                None => drop(tokio::signal::ctrl_c().await),
            }
            let _ = tx.send(());
        });
        tokio::select! {
            r = layani.into_future() => r?,
            // satu koneksi yang menggantung tidak boleh menahan service berhenti
            _ = async { let _ = diminta_stop.await; tokio::time::sleep(BATAS_BERHENTI).await } => tracing::warn!("Masih ada koneksi terbuka saat berhenti, diputus"),
            // tanpa tugas ini PC mati tidak ketahuan dan backup tidak jalan; lebih baik service dinyalakan ulang
            r = tugas => return Err(format!("Tugas berkala berhenti: {r:?}").into()),
        }
        tracing::info!("Arunika Netra berhenti");
        Hasil::Ok(())
    });
    if let Err(e) = &hasil {
        tracing::error!("Server berhenti karena error: {e}");
    }
    hasil
}

/// Setiap 60 detik: tandai agent offline, backup otomatis jika sudah waktunya, lalu kabari Telegram.
async fn tugas_berkala(db: SqlitePool) {
    let mut tik = tokio::time::interval(Duration::from_secs(60));
    tik.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tik.tick().await;
        if backup::sedang_pemeliharaan() {
            continue;
        }
        if let Err(e) = agent::periksa_status(&db).await {
            tracing::error!("Pemeriksaan status agent gagal: {e}");
        }
        if let Err(e) = backup::otomatis_jika_perlu(&db).await {
            tracing::error!("Tugas backup otomatis gagal: {e}");
        }
        telegram::periksa(&db).await;
    }
}

/// Log harian di LOG_DIR, disimpan 30 hari (NFR-11).
fn mulai_log(dir: &str, ke_layar: bool) -> Hasil<WorkerGuard> {
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("server")
        .filename_suffix("log")
        .max_log_files(31) // kata dokumentasinya: simpan m file → isi m + 1
        .build(dir)?;
    let (file, guard) = tracing_appender::non_blocking(file);
    let log = tracing_subscriber::fmt().with_ansi(false).with_max_level(tracing::Level::INFO);
    if ke_layar {
        log.with_writer(file.and(std::io::stdout)).init();
    } else {
        log.with_writer(file).init();
    }
    std::panic::set_hook(Box::new(|p| tracing::error!("{p}"))); // service tidak punya stderr
    Ok(guard)
}

async fn buka_db(url: &str) -> Hasil<SqlitePool> {
    let opsi = SqliteConnectOptions::from_str(url)?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5));
    let db = SqlitePoolOptions::new().connect_with(opsi).await?;
    MIGRATOR.run(&db).await?;
    Ok(db)
}

/// AC-01.7: `pantauit-server buat-superadmin --username admin`, password diminta dua kali.
fn buat_superadmin(args: &[String]) -> Hasil {
    let [flag, username] = args else { return Err(CARA_PAKAI.into()) };
    if flag != "--username" {
        return Err(CARA_PAKAI.into());
    }
    let username = username.trim();
    if !pengguna::username_valid(username) {
        return Err("Username 3–30 karakter: huruf kecil, angka, titik, atau garis bawah".into());
    }

    // dibuka sebelum meminta password, supaya masalah izin langsung ketahuan
    let cfg = Config::baca()?;
    let rt = tokio::runtime::Runtime::new()?;
    let db = rt.block_on(buka_db(&cfg.database_url)).map_err(|e| {
        format!("Database tidak bisa dibuka: {e}\nJika server terpasang sebagai service, jalankan perintah ini di PowerShell sebagai Administrator.")
    })?;

    let password = rpassword::prompt_password("Password (minimal 10 karakter): ")?;
    if password.chars().count() < 10 {
        return Err("Password minimal 10 karakter".into());
    }
    if rpassword::prompt_password("Ulangi password: ")? != password {
        return Err("Password tidak sama".into());
    }
    let hash = auth::hash_password(&password);

    rt.block_on(simpan_superadmin(&db, username, &hash))?;
    println!("Superadmin \"{username}\" dibuat. Login lewat browser, lalu ganti nama di halaman Akun.");
    Ok(())
}

/// Pengguna + audit dalam satu transaction (NFR-04).
async fn simpan_superadmin(db: &SqlitePool, username: &str, hash: &str) -> Hasil {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO pengguna (username, nama, password_hash, peran) VALUES (?, ?, ?, 'superadmin') RETURNING id",
    )
    .bind(username)
    .bind(username)
    .bind(hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match e.as_database_error() {
        Some(d) if d.is_unique_violation() => format!("Username \"{username}\" sudah dipakai").into(),
        _ => Box::<dyn Error>::from(e),
    })?;
    audit::catat(
        &mut *tx,
        audit::Audit {
            aksi: "pengguna.buat",
            objek_tipe: Some("pengguna"),
            objek_id: Some(id),
            detail: Some(serde_json::json!({"peran": "superadmin", "lewat": "buat-superadmin"})),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tes {
    #[tokio::test]
    async fn skema_menolak_data_salah() {
        let db = super::buka_db("sqlite::memory:").await.unwrap();
        let jalan = |sql: &'static str| sqlx::query(sql).execute(&db);
        jalan("INSERT INTO klien (id, nama) VALUES (1, 'Klien A'), (2, 'Klien B')").await.unwrap();
        jalan("INSERT INTO cabang (id, klien_id, nama, kode_pendaftaran) VALUES (10, 1, 'Medan', 'ABCDEFGH2345')").await.unwrap();
        jalan("INSERT INTO aset (klien_id, cabang_id, nama, jenis) VALUES (1, 10, 'PC-01', 'pc')").await.unwrap();
        let kode: String = sqlx::query_scalar("SELECT kode_aset FROM aset").fetch_one(&db).await.unwrap();
        assert_eq!(kode, "AST-000001");

        let ditolak = [
            "INSERT INTO aset (klien_id, cabang_id, nama, jenis) VALUES (2, 10, 'PC-02', 'pc')", // cabang milik klien lain
            "INSERT INTO cabang (klien_id, nama, kode_pendaftaran) VALUES (1, 'medan', 'ABCDEFGH2346')", // nama kembar (NOCASE)
            "INSERT INTO cabang (klien_id, nama, kode_pendaftaran) VALUES (1, 'Binjai', 'ABCDEFGH2340')", // ada angka 0
            "INSERT INTO cabang (klien_id, nama, kode_pendaftaran) VALUES (1, ' Binjai', 'ABCDEFGH2347')", // spasi di awal
            "INSERT INTO aset (klien_id, cabang_id, nama, jenis, jadwal_hari) VALUES (1, 10, 'PC-03', 'pc', 3)", // jadwal tanpa jam
            "INSERT INTO aset (klien_id, cabang_id, nama, jenis, tgl_beli) VALUES (1, 10, 'PC-04', 'pc', '2026-13-01')",
            "INSERT INTO aset (klien_id, cabang_id, nama, jenis, harga_beli) VALUES (1, 10, 'PC-05', 'pc', 12.5)", // STRICT: bukan bilangan bulat
            "INSERT INTO pengguna (username, nama, password_hash, peran) VALUES ('Admin', 'x', 'x', 'superadmin')", // huruf besar
        ];
        for sql in ditolak {
            assert!(sqlx::query(sql).execute(&db).await.is_err(), "harusnya ditolak: {sql}");
        }
    }

    #[tokio::test]
    async fn superadmin_tidak_boleh_kembar() {
        let db = super::buka_db("sqlite::memory:").await.unwrap();
        super::simpan_superadmin(&db, "admin", "hash").await.unwrap();
        let e = super::simpan_superadmin(&db, "admin", "hash").await.unwrap_err();
        assert_eq!(e.to_string(), "Username \"admin\" sudah dipakai");
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE aksi = 'pengguna.buat'").fetch_one(&db).await.unwrap();
        assert_eq!(audit, 1);
    }
}

mod service {
    use std::{ffi::OsString, sync::OnceLock, time::Duration};
    use windows_service::{
        define_windows_service,
        service::{ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType},
        service_control_handler::{self, ServiceControlHandlerResult, ServiceStatusHandle},
        service_dispatcher,
    };

    define_windows_service!(ffi_main, service_main);

    pub fn mulai() -> super::Hasil {
        service_dispatcher::start(super::NAMA_SERVICE, ffi_main)?;
        Ok(())
    }

    static STATUS: OnceLock<ServiceStatusHandle> = OnceLock::new();

    fn lapor(current_state: ServiceState, exit_code: ServiceExitCode) {
        let Some(status) = STATUS.get() else { return };
        let jalan = current_state == ServiceState::Running;
        let _ = status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state,
            controls_accepted: if jalan { ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN } else { ServiceControlAccept::empty() },
            exit_code,
            checkpoint: 0,
            wait_hint: if current_state == ServiceState::StopPending { super::BATAS_BERHENTI * 2 } else { Duration::ZERO },
            process_id: None,
        });
    }

    fn service_main(_: Vec<OsString>) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut tx = Some(tx);
        let handler = move |kontrol| match kontrol {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                // tanpa StopPending, Stop-Service menyerah setelah 2 detik
                if let Some(tx) = tx.take() {
                    lapor(ServiceState::StopPending, ServiceExitCode::NO_ERROR);
                    let _ = tx.send(());
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        };
        let Ok(status) = service_control_handler::register(super::NAMA_SERVICE, handler) else { return };
        let _ = STATUS.set(status);
        lapor(ServiceState::Running, ServiceExitCode::NO_ERROR);
        let kode = match super::jalankan(Some(rx)) {
            Ok(()) => ServiceExitCode::NO_ERROR,
            Err(_) => ServiceExitCode::ServiceSpecific(1),
        };
        lapor(ServiceState::Stopped, kode);
    }
}
