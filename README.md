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

## Mencatat aset

- **Banyak aset sejenis** (misalnya 20 UPS APC): di form Tambah aset isi **Jumlah unit** 20. Tersimpan UPS-01 sampai UPS-20 dengan data yang sama; nomor seri diisi nanti per aset. Kalau ada yang rusak, centang asetnya di daftar Aset, pilih status Rusak, lalu tekan **Ubah status**. Di daftar Aset unit sejenis tampil satu baris ("UPS APC · 20 unit · 2 Rusak"); klik untuk membuka unitnya.
- **Sejenis tapi beda merek atau model**: tambah satu, lalu tekan **Duplikat** di detail aset. Form terisi data yang sama dengan angka di akhir nama dinaikkan (UPS-01 → UPS-02); nomor seri, pemakai, dan alias dikosongkan. Ganti merek, model, atau status (Aktif/Rusak) yang beda, lalu simpan.
- **Pemakai** = siapa yang memakai perangkat. **Alias** = nama panggilan perangkat, misalnya "PC kasir depan". Keduanya ikut dicari.
- **Ekspor Excel** di halaman Aset mengunduh aset yang cocok dengan pencarian dan filter saat itu. Kolomnya sama dengan template impor, jadi file ini bisa dipakai untuk menambah aset lewat Impor: hapus baris aset lama dan isi baris baru dengan `kode_aset` kosong. Impor tidak mengubah aset yang sudah ada.
- **Ekspor Excel** di halaman Aktivitas mengunduh aktivitas yang cocok dengan filter dan periode (per tahun, bulan, atau tanggal) untuk laporan IT. Tanggal kerja tersimpan sebagai tanggal, jadi bisa difilter per bulan di Excel.

## Peran pengguna

- **Superadmin**: semuanya, termasuk pengguna, klien, dan backup.
- **IT**: mengelola aset dan mencatat aktivitas di semua klien. IP address, MAC, dan hostname bisa disembunyikan per akun.
- **Viewer**: hanya melihat beranda, aset, dan laporan aktivitas (per tahun, bulan, atau tanggal), termasuk ekspor Excel. Pilih "Semua klien dan cabang" untuk owner atau GM, atau centang klien/cabang tertentu. IP address, MAC, hostname, dan harga beli tertutup kecuali dicentang; catatan aset selalu tertutup.

Update dari versi sebelum 1.6.0: pembatasan klien untuk akun IT tidak berlaku lagi. Cek halaman Pengguna, dan ubah ke Viewer jika akun itu memang hanya boleh melihat klien tertentu.

## Pasang di server Windows

1. Di komputer developer, buat paketnya. Hasilnya `target\paket\PantauIT-<versi>.zip`, berisi server, skrip pasang, dan agent:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\paket.ps1
   ```
2. Salin zip ke server, lalu ekstrak. Di folder hasil ekstrak, buka PowerShell sebagai Administrator. Ganti alamatnya dengan domain kamu:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\pasang.ps1 -Url https://it.domainmu.com
   ```
   Server terpasang sebagai service `PantauIT` di `C:\Program Files\PantauIT Server\`, menyala otomatis saat boot, dengan akun khusus tanpa hak Administrator. Untuk folder lain, tambahkan misalnya `-Folder D:\App\PantauIT`. Foldernya harus belum ada, dan akan dikunci dari pengguna biasa.
3. Buat Superadmin pertama, masih di PowerShell sebagai Administrator (sesuaikan foldernya):
   ```powershell
   cd "C:\Program Files\PantauIT Server"; .\pantauit-server.exe buat-superadmin --username admin
   ```
4. Cloudflare Tunnel, di dashboard Cloudflare:
   1. **Networking > Tunnels**. Jika server belum punya tunnel: **Create a tunnel**, pilih Windows, lalu jalankan perintah pasang `cloudflared` yang ditampilkan. Jika `cloudflared` sudah jalan di server itu, pakai tunnel yang ada.
   2. Buka tunnel itu, **Add route > Published application**. Hostname `it.domainmu.com`, Service URL `http://127.0.0.1:8080`.
   3. **Security > Settings**: matikan **Bot Fight Mode** untuk domain itu. Fitur ini bisa memblokir laporan agent, dan di paket Free tidak bisa dikecualikan per alamat.
   4. **SSL/TLS > Edge Certificates**: nyalakan **Always Use HTTPS**.
5. Cek: buka `https://it.domainmu.com`, login, lalu pasang agent di satu PC dari halaman cabang.

### Setelan dan data

Semuanya di folder server, hanya bisa diubah Administrator:

| Isi | Lokasi |
|---|---|
| Setelan | `.env`. Setelah diubah, jalankan lagi `pasang.ps1` |
| Database | `data\pantauit.db` |
| Log, satu file per hari, disimpan 30 hari | `data\logs\` |
| Backup | `data\backup\`, atau folder lain lewat `BACKUP_DIR` |

Backup otomatis jalan setiap hari jam 02:00 WIB, 14 terbaru disimpan. Arahkan `BACKUP_DIR` ke disk lain (misalnya `D:/BackupPantauIT`) supaya data selamat jika disk utama rusak. Unduh dan pulihkan lewat menu Backup, hanya untuk Superadmin.

### Update, masalah, dan hapus

- **Update:** unduh backup dulu dari menu Backup. Lalu ekstrak paket baru dan jalankan `pasang.ps1` tanpa `-Url`. Data dan `.env` tetap. Server mati beberapa detik, dan agent mencoba lagi sendiri.
- **Pindah folder:** jalankan `pasang.ps1 -Folder <folder baru>`. Data dan setelan ikut disalin. Hapus folder lama setelah yang baru terbukti jalan.
- **Server tidak menyala:** lihat log terbaru. Jika log kosong, jalankan `.\pantauit-server.exe` di folder itu sebagai Administrator untuk melihat errornya. Berhenti dengan Ctrl+C.
- **Hapus:** `Stop-Service PantauIT; sc.exe delete PantauIT`, lalu hapus foldernya. Database ikut terhapus, jadi simpan backup dulu.

## Aplikasi Android

Folder `android/`: satu layar WebView yang membuka web PantauIT, jadi tampilan dan fiturnya selalu sama dengan web dan ikut berubah saat server diperbarui. Untuk Android 10 ke atas.

Bangun di komputer yang ada Android Studio-nya (SDK Platform 36, Build-Tools 36.0.0). Hasilnya `target\apk\PantauIT-<versi>.apk`:

```powershell
powershell -ExecutionPolicy Bypass -File .\android\bangun.ps1
```

- Unduh APK dari halaman rilis di HP, buka filenya, lalu izinkan pemasangan dari sumber itu. Saat pertama dibuka, isi alamat server (misalnya `it.domainmu.com`). Alamat tidak ada di dalam APK, jadi berikan langsung ke orang yang berhak.
- Ganti alamat: hapus data aplikasi PantauIT di setelan HP, lalu buka lagi. Tombol "Ganti alamat" juga muncul saat server tidak bisa dihubungi.
- APK baru hanya perlu dibuat jika isi folder `android/` berubah. Naikkan `versionCode` dan `versionName` di `AndroidManifest.xml` dulu.
- Tanda tangannya memakai `%USERPROFILE%\.android\debug.keystore`. Simpan salinannya: tanpa file yang sama, APK baru tidak bisa menimpa yang lama.

## Agent di PC yang dipantau

Build di komputer developer: `cargo build --release -p pantauit-agent`. Hasilnya satu file, `target\release\pantauit-agent.exe`, untuk Windows 10/11 dan Windows Server 2016+ 64-bit. `paket.ps1` menaruhnya di folder `static` paket, jadi server menyajikannya di `/static/pantauit-agent.exe` tanpa login. Saat `cargo run`, salin exe itu ke `server\static\` jika ingin mencoba unduhannya.

Pasang: buka halaman cabang, salin perintahnya, lalu jalankan di PowerShell sebagai Administrator di PC yang mau dipantau. Perintah itu mengunduh agent dari server lalu memasangnya. Cara manual: unduh exe dari tautan di halaman yang sama, salin ke PC itu, lalu di foldernya:

```powershell
.\pantauit-agent.exe install --server https://it.domainmu.com --kode KODECABANG
```

Setelah terpasang, detail aset menampilkan kondisi PC dan spesifikasinya (pabrikan, model, motherboard, BIOS, prosesor, RAM, GPU, disk, Windows, MAC). Merek dan model aset yang masih kosong diisi otomatis dari spesifikasi itu.

Update versi: jalankan perintah `install` yang sama dengan exe baru. PC tetap tertaut ke aset yang sama. PC dengan agent 1.0.0 belum mengirim spesifikasi; pasang ulang dengan perintah di halaman cabang.

PC hasil clone (image Windows yang sudah berisi agent): jalankan `uninstall` dulu di PC hasil clone, baru `install`. Kalau tidak, dua PC memakai satu aset.

Hapus: `.\pantauit-agent.exe uninstall`, lalu cabut tokennya di halaman aset.

Jika PC tidak tampil Online, lihat `C:\ProgramData\PantauIT\agent.log` sebagai Administrator. `pantauit-agent.exe cek` menampilkan data yang akan dikirim; suhu disk hanya terbaca sebagai Administrator.
