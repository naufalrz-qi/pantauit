//! Install, uninstall, dan Windows service (FR-12).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};

use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode,
    ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

use crate::{Config, baca_config, file_config, file_log, file_putus, folder_data, log, server, system32, tulis_config};

const NAMA: &str = "PantauITAgent";
type Hasil<T = ()> = Result<T, String>;

const TIDAK_ADA: i32 = 1060; // ERROR_SERVICE_DOES_NOT_EXIST
const DITOLAK: i32 = 5; // ERROR_ACCESS_DENIED

fn pesan(e: windows_service::Error) -> String {
    match kode(&e) {
        Some(DITOLAK) => "Buka PowerShell sebagai Administrator, lalu jalankan lagi perintah ini.".into(),
        _ => match e {
            windows_service::Error::Winapi(e) => e.to_string(),
            e => e.to_string(),
        },
    }
}

fn kode(e: &windows_service::Error) -> Option<i32> {
    match e {
        windows_service::Error::Winapi(e) => e.raw_os_error(),
        _ => None,
    }
}

/// Exe disalin ke Program Files: service berjalan sebagai SYSTEM, jadi file-nya tidak boleh bisa ditimpa pengguna biasa.
fn folder_program() -> PathBuf {
    PathBuf::from(env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into())).join("PantauIT")
}

fn manajer() -> Hasil<ServiceManager> {
    ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE).map_err(pesan)
}

fn buka(m: &ServiceManager) -> Hasil<Option<Service>> {
    match m.open_service(NAMA, ServiceAccess::ALL_ACCESS) {
        Ok(s) => Ok(Some(s)),
        Err(e) if kode(&e) == Some(TIDAK_ADA) => Ok(None),
        Err(e) => Err(pesan(e)),
    }
}

fn hentikan(s: &Service) -> Hasil {
    let status = || s.query_status().map(|s| s.current_state).map_err(pesan);
    if status()? == ServiceState::Stopped {
        return Ok(());
    }
    let _ = s.stop(); // bisa gagal jika sedang dalam proses berhenti; yang dilihat statusnya
    let mulai = Instant::now();
    while status()? != ServiceState::Stopped {
        // satu laporan yang macet paling lama 30 detik
        if mulai.elapsed() > Duration::from_secs(60) {
            return Err("Service agent tidak mau berhenti. Restart PC, lalu coba lagi.".into());
        }
        thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}

/// Folder data yang hanya bisa dibuka Administrators dan SYSTEM (AC-12.1).
/// Pengguna biasa boleh membuat folder di ProgramData, jadi isi dan izin yang sudah ada tidak dipercaya.
fn siapkan_folder(dir: &Path) -> Hasil {
    let gagal = |e: io::Error| format!("Folder {} tidak bisa disiapkan: {e}", dir.display());
    match fs::symlink_metadata(dir) {
        Ok(m) if !m.is_dir() || m.is_symlink() => return Err(format!("{} bukan folder biasa. Hapus dulu, lalu coba lagi.", dir.display())),
        Ok(_) => {}
        Err(_) => fs::create_dir_all(dir).map_err(gagal)?,
    }
    const ADMIN: &str = "*S-1-5-32-544";
    // pemilik → buang izin tambahan → putus izin warisan
    let langkah: [&[&str]; 3] = [
        &["/setowner", ADMIN],
        &["/reset"],
        &["/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F"],
    ];
    for argumen in langkah {
        let o = system32("icacls.exe").arg(dir).args(argumen).output().map_err(gagal)?;
        if !o.status.success() {
            return Err(format!("Izin folder {} tidak bisa diatur: {}", dir.display(), String::from_utf8_lossy(&o.stderr).trim()));
        }
    }
    hapus_data().map_err(gagal)
}

fn hapus_data() -> io::Result<()> {
    for f in [file_config(), file_putus(), file_log(), file_log().with_extension("lama.log")] {
        match fs::remove_file(f) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

pub fn install(alamat: &str, kode: &str) -> Hasil {
    let alamat = server::periksa_alamat(alamat)?;
    let m = manajer()?; // gagal paling awal jika bukan Administrator
    let lama = buka(&m)?;

    let exe = folder_program().join("pantauit-agent.exe");
    let baru = exe.with_extension("baru");
    let ini = env::current_exe().map_err(|e| e.to_string())?;
    let perlu_salin = fs::canonicalize(&ini).ok() != fs::canonicalize(&exe).ok();
    if perlu_salin {
        fs::create_dir_all(folder_program()).and_then(|_| fs::copy(&ini, &baru)).map_err(|e| format!("Gagal menyalin ke {}: {e}", exe.display()))?;
    }

    println!("Mendaftarkan PC ini ke {alamat} ...");
    // token tidak dikirim ke server lain
    let token_lama = baca_config().ok().filter(|c| c.server == alamat).map(|c| c.token);
    let token = match server::daftar(&alamat, kode, token_lama) {
        Ok(t) => t,
        Err(e) => {
            let _ = fs::remove_file(&baru);
            return Err(e); // agent lama, jika ada, tetap berjalan seperti semula
        }
    };
    if let Some(s) = &lama {
        hentikan(s)?;
    }
    siapkan_folder(&folder_data())?;
    tulis_config(&Config { server: alamat, token }).map_err(|e| format!("Gagal menulis {}: {e}", file_config().display()))?;
    if perlu_salin {
        fs::rename(&baru, &exe).map_err(|e| format!("Gagal menyalin ke {}: {e}", exe.display()))?;
    }

    let info = ServiceInfo {
        name: NAMA.into(),
        display_name: "Arunika Netra Agent".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec!["service".into()],
        dependencies: vec![],
        account_name: None, // LocalSystem: kesehatan disk hanya bisa dibaca administrator
        account_password: None,
    };
    let s = match lama {
        Some(s) => s.change_config(&info).map(|_| s),
        None => m.create_service(&info, ServiceAccess::ALL_ACCESS),
    }
    .map_err(pesan)?;
    let ulang = ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(60) };
    s.set_description("Melaporkan status dan kondisi PC ini ke Arunika Netra.").map_err(pesan)?;
    s.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86_400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![ulang; 3]),
    })
    .map_err(pesan)?;
    s.set_failure_actions_on_non_crash_failures(true).map_err(pesan)?;
    s.start::<&str>(&[]).map_err(pesan)?;
    println!("Agent terpasang dan berjalan. Dalam 2 menit PC ini tampil Online di Arunika Netra.");
    Ok(())
}

pub fn uninstall() -> Hasil {
    let m = manajer()?;
    if let Some(s) = buka(&m)? {
        hentikan(&s)?;
        s.delete().map_err(pesan)?;
    }
    hapus_data().map_err(|e| format!("Gagal menghapus isi {}: {e}", folder_data().display()))?;
    let _ = fs::remove_dir(folder_data());
    let exe = folder_program().join("pantauit-agent.exe");
    if exe.exists() && fs::remove_file(&exe).is_err() {
        println!("{} sedang dipakai. Hapus file itu setelah perintah ini selesai.", exe.display());
    }
    let _ = fs::remove_dir(folder_program());
    println!("Agent dihapus dari PC ini. Cabut juga tokennya di halaman aset Arunika Netra.");
    Ok(())
}

// ---------- Windows service ----------

define_windows_service!(ffi_main, service_main);

pub fn jalankan_service() -> Hasil {
    service_dispatcher::start(NAMA, ffi_main).map_err(pesan)
}

fn service_main(_: Vec<OsString>) {
    let (tx, rx) = mpsc::channel();
    let handler = move |k| match k {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = tx.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(status) = service_control_handler::register(NAMA, handler) else { return };
    let lapor = |current_state, controls_accepted, exit_code| {
        let _ = status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state,
            controls_accepted,
            exit_code,
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        });
    };
    lapor(ServiceState::Running, ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN, ServiceExitCode::Win32(0));
    let kode = match baca_config() {
        Ok(cfg) => {
            server::melapor(&cfg, &rx);
            ServiceExitCode::Win32(0)
        }
        Err(e) => {
            log(&e);
            ServiceExitCode::ServiceSpecific(1)
        }
    };
    lapor(ServiceState::Stopped, ServiceControlAccept::empty(), kode);
}
