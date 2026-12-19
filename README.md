# PantauIT

Spesifikasi: [PRD.md](PRD.md). Desain tampilan: [design.md](design.md). Prototipe statis: `prototype/`.

## Jalankan di komputer sendiri

```powershell
cd server
cargo run
```

Buka http://127.0.0.1:8080. Database `pantauit.db` dan folder `logs` dibuat otomatis di folder `server`.

Buat akun Superadmin pertama:

```powershell
cargo run -- buat-superadmin --username admin
```

Tes: `cargo test --workspace` dari folder paling atas (server memakai database di memori).

## Pasang di server Windows

Semua perintah di PowerShell sebagai Administrator.

1. Build di komputer developer: `cargo build --release`.
2. Salin ke server, misalnya ke `C:\PantauIT\`:
   - `target\release\pantauit-server.exe`
   - folder `server\static`
   - `server\.env.example`, ganti nama jadi `.env`
3. Buat Superadmin pertama:
   ```powershell
   cd C:\PantauIT; .\pantauit-server.exe buat-superadmin --username admin
   ```
4. Daftarkan sebagai Windows service yang menyala otomatis, dan restart sendiri jika mati:
   ```powershell
   New-Service -Name PantauIT -DisplayName "PantauIT" -BinaryPathName '"C:\PantauIT\pantauit-server.exe" service' -StartupType Automatic
   sc.exe failure PantauIT reset= 86400 actions= restart/5000/restart/5000/restart/60000
   Start-Service PantauIT
   ```
   Log ada di `C:\PantauIT\logs\`, satu file per hari, disimpan 30 hari.
5. Cloudflare Tunnel:
   1. Di dashboard Cloudflare: **Networking > Tunnels > Create a tunnel**, beri nama `pantauit`, pilih Windows.
   2. Pasang `cloudflared` di server, lalu jalankan perintah instal yang diberikan dashboard (`cloudflared.exe service install <TOKEN>`).
   3. Di tunnel itu: **Add route > Published application**, hostname `it.<domain>`, service URL `http://localhost:8080`.

Update versi: `Stop-Service PantauIT`, timpa `pantauit-server.exe` dan folder `static`, lalu `Start-Service PantauIT`. Migration database berjalan otomatis saat start.

Backup otomatis setiap hari jam 02:00 WIB ke folder `backup` (ubah di `.env`: `BACKUP_DIR`, `JAM_BACKUP`). Unduh dan pulihkan lewat menu Backup, hanya untuk Superadmin.

## Agent di PC yang dipantau

Build di komputer developer: `cargo build --release -p pantauit-agent`. Hasilnya satu file, `target\release\pantauit-agent.exe`, untuk Windows 10/11 dan Windows Server 2016+ 64-bit.

Pasang di PowerShell sebagai Administrator. Perintah lengkap dengan kodenya ada di halaman cabang:

```powershell
.\pantauit-agent.exe install --server https://it.domainmu.com --kode KODECABANG
```

Update versi: jalankan perintah `install` yang sama dengan exe baru. PC tetap tertaut ke aset yang sama.

PC hasil clone (image Windows yang sudah berisi agent): jalankan `uninstall` dulu di PC hasil clone, baru `install`. Kalau tidak, dua PC memakai satu aset.

Hapus: `.\pantauit-agent.exe uninstall`, lalu cabut tokennya di halaman aset.

Jika PC tidak tampil Online, lihat `C:\ProgramData\PantauIT\agent.log` sebagai Administrator. `pantauit-agent.exe cek` menampilkan data yang akan dikirim; suhu disk hanya terbaca sebagai Administrator.
