# Arunika Netra

Dulu bernama PantauIT. Nama service, folder instalasi, file `pantauit-*`, dan hasil build tetap memakai nama lama, supaya server dan agent yang sudah terpasang bisa di-update seperti biasa.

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
- **Ekspor Excel** di halaman Aset mengunduh aset yang cocok dengan pencarian dan filter saat itu. Kolomnya sama dengan template impor ditambah `sistem_operasi` dari agent, jadi file ini bisa dipakai untuk menambah aset lewat Impor: hapus baris aset lama dan isi baris baru dengan `kode_aset` kosong. Impor tidak mengubah aset yang sudah ada.
- **Ekspor Excel** di halaman Aktivitas mengunduh aktivitas yang cocok dengan filter dan periode (per tahun, bulan, atau tanggal) untuk laporan IT. Tanggal kerja tersimpan sebagai tanggal, jadi bisa difilter per bulan di Excel.

## Komponen dan sparepart

- **PC ber-agent:** motherboard, prosesor, RAM, disk, dan VGA tercatat sendiri di detail aset. Kalau RAM ditambah atau diganti, yang baru tercatat tanggal pasangnya dan yang lama masuk menu **Sparepart**, paling lama satu jam setelah PC menyala lagi.
- **Mencatat ke mana perginya:** buka barangnya di menu Sparepart, lalu pilih disimpan, dipasang di aset lain, rusak, dibuang atau dijual, atau hilang. Kalau dipasang di PC ber-agent lain milik klien yang sama, pindahnya tercatat sendiri lewat nomor seri.
- **Power supply, casing, dan perangkat tanpa agent:** tekan **Tambah komponen** di detail aset. Saat dilepas, buka komponennya dan ganti keadaannya.
- Nomor seri RAM dan disk butuh agent Windows 1.4.2, Linux/macOS/BSD 1.2.0, atau Windows 7 1.1.0. Agent yang lebih lama tetap jalan, tapi RAM hanya dikenali dari ukurannya dan disk tidak dicatat. Pasang ulang dengan perintah di halaman cabang.

## Tiket

Tiket = masalah yang belum beres, supaya laporan dari cabang tidak tenggelam di WA.

- **Dicatat IT:** begitu ada laporan lewat WA atau telepon, tekan **Catat tiket** di menu Tiket, detail aset, atau halaman cabang. Kalau masalahnya sudah beres saat itu juga, langsung catat aktivitas saja.
- **Dilaporkan orang cabang sendiri (opsional):** di halaman cabang, Superadmin menekan **Buat link laporan**, lalu link-nya dikirim ke grup WA cabang itu. Mereka mengisi nama dan masalahnya tanpa login, dan bisa mengecek statusnya lewat link tiket. Maksimal 10 laporan per jam per cabang. Kalau link-nya disalahgunakan, tekan **Ganti link**.
- **Menangani:** buka tiketnya, pilih asetnya, lalu simpan sebagai **Dikerjakan** atau **Selesai**. Saat selesai, tulis apa yang dikerjakan; itu langsung tercatat di Aktivitas, jadi tidak perlu dicatat dua kali. Pelapor bisa membaca keterangannya.
- **Paling sering dilaporkan** di menu Tiket menunjukkan perangkat yang bermasalah lebih dari sekali dalam 90 hari. **Ekspor Excel** berisi waktu lapor, waktu selesai, dan lamanya, untuk laporan ke klien.

## Jadwal pantau dan hari libur

Aset yang mati hanya tampil merah, dan hanya dikabarkan ke Telegram, selama jadwal pantaunya berlaku.

- Isi jadwal sekali di **Ubah cabang** (Superadmin). Semua aset yang memilih **Ikuti jadwal cabang** memakainya; aset baru otomatis begitu, kecuali HP. Untuk yang jamnya beda pilih **Jadwal sendiri**, dan untuk yang boleh mati kapan saja **Tanpa jadwal**.
- Menu **Hari libur**: selama tanggal itu jadwal tidak berlaku, untuk semua klien, satu klien, atau satu cabang.

Update dari versi sebelum 1.12.0: aset yang belum punya jadwal, kecuali HP, jadi mengikuti jadwal cabangnya. Belum ada yang berubah sampai jadwal cabang diisi. Sebelum mengisinya, ubah aset yang memang tidak perlu dipantau jadi **Tanpa jadwal**.

## Peran pengguna

- **Superadmin**: semuanya, termasuk pengguna, klien, dan backup.
- **IT**: mengelola aset, menangani tiket, dan mencatat aktivitas di semua klien. IP address, MAC, dan hostname bisa disembunyikan per akun.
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

Semuanya di folder server, hanya bisa diubah Administrator. `.env` dan folder `data` juga hanya bisa dibaca Administrator:

| Isi | Lokasi |
|---|---|
| Setelan | `.env`. Setelah diubah, jalankan lagi `pasang.ps1` |
| Database | `data\pantauit.db` |
| Log, satu file per hari, disimpan 30 hari | `data\logs\` |
| Backup | `data\backup\`, atau folder lain lewat `BACKUP_DIR` |

Backup otomatis jalan setiap hari jam 02:00 WIB, 14 terbaru disimpan. Arahkan `BACKUP_DIR` ke disk lain (misalnya `D:/BackupPantauIT`) supaya data selamat jika disk utama rusak. Unduh dan pulihkan lewat menu Backup, hanya untuk Superadmin.

### Notifikasi Telegram

Server mengirim kabar ke satu grup Telegram saat ada masalah baru dan saat masalahnya selesai: perangkat yang mati di dalam jadwalnya, satu cabang yang putus, disk yang perlu dicek, komponen yang hilang dari PC, laporan orang cabang lewat link, internet cabang yang putus 5 menit atau lambat 15 menit, dan backup yang gagal.

1. Di Telegram, buka [@BotFather](https://t.me/BotFather), kirim `/newbot`, lalu ikuti petunjuknya sampai mendapat token. Token itu seperti password: siapa pun yang memegangnya bisa memakai bot-nya. Kalau bocor, minta token baru dengan `/token`.
2. Buat grup, lalu masukkan bot itu.
3. Buka `https://api.telegram.org/botTOKEN/getUpdates` di browser, dengan `TOKEN` diganti token tadi. ID grup adalah angka di `"chat":{"id":-100…`, termasuk tanda minusnya. Kalau `result` kosong, keluarkan bot dari grup, masukkan lagi, lalu muat ulang.
4. Isi keduanya di `.env` di folder server (tambahkan barisnya jika belum ada), lalu jalankan lagi `pasang.ps1`:
   ```
   TELEGRAM_TOKEN=123456789:AAxxxx
   TELEGRAM_CHAT_ID=-1001234567890
   ```

Pesan "Notifikasi Arunika Netra aktif" masuk ke grup dalam satu menit. Kalau tidak, alasannya tampil di beranda Superadmin.

- Isi pesannya nama klien, cabang, dan aset beserta aliasnya, dan lewat server Telegram. IP address dan pemakai tidak dikirim. Untuk laporan orang cabang, nama pelapor dan masalahnya ikut.
- Yang mengirim adalah server ini. Kalau server atau internetnya sendiri yang mati, tidak ada kabar.
- Windows Server 2016 tidak membawa `curl.exe`; taruh [curl](https://curl.se/windows/) di folder yang terdaftar di PATH sistem.

### Update, masalah, dan hapus

- **Update:** unduh backup dulu dari menu Backup. Lalu ekstrak paket baru dan jalankan `pasang.ps1` tanpa `-Url`. Data dan `.env` tetap. Server mati beberapa detik, dan agent mencoba lagi sendiri.
- **Pindah folder:** jalankan `pasang.ps1 -Folder <folder baru>`. Data dan setelan ikut disalin. Hapus folder lama setelah yang baru terbukti jalan.
- **Server tidak menyala:** lihat log terbaru. Jika log kosong, jalankan `.\pantauit-server.exe` di folder itu sebagai Administrator untuk melihat errornya. Berhenti dengan Ctrl+C.
- **Hapus:** `Stop-Service PantauIT; sc.exe delete PantauIT`, lalu hapus foldernya. Database ikut terhapus, jadi simpan backup dulu.

## Aplikasi Android

Folder `android/`: satu layar WebView yang membuka web Arunika Netra, jadi tampilan dan fiturnya selalu sama dengan web dan ikut berubah saat server diperbarui. Untuk Android 10 ke atas.

Bangun di komputer yang ada Android Studio-nya (SDK Platform 36, Build-Tools 36.0.0). Hasilnya `target\apk\PantauIT-<versi>.apk`:

```powershell
powershell -ExecutionPolicy Bypass -File .\android\bangun.ps1
```

- Unduh APK dari halaman rilis di HP, buka filenya, lalu izinkan pemasangan dari sumber itu. Saat pertama dibuka, isi alamat server (misalnya `it.domainmu.com`). Alamat tidak ada di dalam APK, jadi berikan langsung ke orang yang berhak.
- Ganti alamat: hapus data aplikasi Arunika Netra di setelan HP, lalu buka lagi. Tombol "Ganti alamat" juga muncul saat server tidak bisa dihubungi.
- APK baru hanya perlu dibuat jika isi folder `android/` berubah. Naikkan `versionCode` dan `versionName` di `AndroidManifest.xml` dulu.
- Tanda tangannya memakai `%USERPROFILE%\.android\debug.keystore`. Simpan salinannya: tanpa file yang sama, APK baru tidak bisa menimpa yang lama.

## Agent di perangkat yang dipantau

Cara memasang tiap jenis perangkat ada di halaman cabang, lengkap dengan perintah dan kode pendaftarannya. Buka halaman itu di perangkat yang mau dipasangi: bagian yang cocok dengan OS-nya langsung terbuka dan berlabel **Cocok untuk perangkat ini**. Pilihan lain tetap ada di bawahnya, misalnya untuk server tanpa layar.

| Perangkat | Agent | Sumber |
|---|---|---|
| Windows 10/11, Server 2016+ (64-bit) | `pantauit-agent.exe`, Windows service | `agent/` |
| Windows 7, 8, Server 2008 R2/2012, dan Windows 32-bit | `pantauit-agent.cmd`, Task Scheduler | `agent-win7/` |
| Linux, macOS, dan BSD, termasuk Raspberry Pi, Proxmox, TrueNAS, NAS lain, dan router OpenWrt | `pantauit-agent.sh`, dijaga systemd, launchd, atau cron | `agent-unix/` |
| HP, tablet, dan TV Android 6+ | APK "Agent Arunika Netra" | `android-agent/` |
| Printer, CCTV, router | Tanpa agent, dicek lewat ping oleh [penjaga cabang](#penjaga-cabang-printer-cctv-router) | |

iPhone tidak bisa dipantau.

### Windows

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

### Windows 7, 8, dan 32-bit

Satu file cmd yang hanya memakai bawaan Windows (JScript, WMI, Task Scheduler), jadi tidak ada yang di-compile atau dipasang dulu.

- Pasang dan update: perintah di halaman cabang, dijalankan di Command Prompt sebagai Administrator. File dan tokennya ada di `C:\Program Files\PantauIT`; Task Scheduler menjalankannya tiap menit lewat tugas "PantauIT Agent". Perintahnya mengunduh lewat WinHTTP, jalur yang sama dengan laporannya, bukan bitsadmin yang gagal di Windows 7.
- Windows 7 butuh SP1 dan update [KB3140245](https://support.microsoft.com/kb/3140245) supaya bisa HTTPS TLS 1.2. Jika mendaftar gagal dengan pesan sertifikat, periksa juga tanggal PC-nya.
- Hapus: `"%ProgramFiles%\PantauIT\pantauit-agent.cmd" uninstall`, lalu cabut tokennya di halaman aset. Lakukan ini sebelum mengganti ke `pantauit-agent.exe` setelah Windows di-upgrade.
- Tidak tampil Online: `"%ProgramFiles%\PantauIT\pantauit-agent.cmd" lapor` mengirim satu laporan sekarang dan menampilkan hasilnya; `cek` menampilkan datanya. Log ada di `C:\Program Files\PantauIT\data\agent.log`.
- Windows 7 tidak tahu disknya SSD atau HDD, jadi SSD ditebak dari nama modelnya. Agent ini tidak bisa menjadi penjaga cabang.
- Tes setelah mengubah file: `cscript //Nologo //E:JScript agent-win7\tes.js`. Jika isi laporannya memang berubah, tambahkan `--tulis`, lalu jalankan `cargo test -p pantauit-server`.

### Linux, macOS, dan BSD

Satu skrip `sh`, tanpa compile, jadi sama untuk Intel/AMD dan ARM. Butuh `curl`. Program tambahan yang dipakai jika terpasang: `smartmontools` (kesehatan dan suhu disk), `dmidecode` (keping RAM), `lspci` (GPU). Sistem tanpa systemd dan launchd dijaga lewat cron; pastikan layanan cron menyala saat boot.

- Pasang dan update: perintah di halaman cabang. Skripnya disalin ke `/usr/local/bin/pantauit-agent`, token disimpan di `/etc/pantauit/agent.conf` yang hanya bisa dibaca root.
- Jika belum masuk sebagai root, skripnya memanggil `sudo` atau `doas` sendiri. NAS dan router biasanya tidak punya keduanya; masuk sebagai root.
- Synology, QNAP, TrueNAS, dan pfSense bisa menghapus agent saat sistemnya di-update, dan QNAP mengosongkan cron saat restart. Jika tampak mati sesudahnya, jalankan lagi perintah pasangnya; asetnya tetap sama.
- BSD: disk fisik hanya terbaca jika `smartmontools` terpasang (TrueNAS, pfSense, dan OPNsense sudah membawanya).
- Hapus: `sudo pantauit-agent uninstall`, lalu cabut tokennya di halaman aset.
- Tidak tampil Online: `sudo pantauit-agent cek` menampilkan data yang akan dikirim. Log ada di `journalctl -u pantauit-agent` (systemd) atau `/var/log/pantauit-agent.log` (macOS dan cron).
- Tes setelah mengubah skrip: `sh agent-unix/tes.sh` (di Windows lewat Git Bash). Jika isi laporannya memang berubah, tambahkan `--tulis` untuk memperbarui `contoh.json`, lalu jalankan `cargo test -p pantauit-server`.

### Android

Aplikasi ini terpisah dari aplikasi Arunika Netra di atas: yang ini untuk perangkat yang dipantau, bukan untuk membuka web. Yang dikirim hanya nama, model, versi Android, IP address, RAM, dan sisa penyimpanan. CPU tidak ada karena Android menutupnya untuk aplikasi biasa.

- Bangun: `powershell -ExecutionPolicy Bypass -File .\android\bangun.ps1 -Agent`. Hasilnya `target\apk\PantauIT-Agent-<versi>.apk`; `paket.ps1` sudah menjalankannya dan menaruhnya di `/static/pantauit-agent.apk`.
- Melapor tiap 5 menit supaya hemat baterai, dan baru dianggap mati setelah 20 menit diam.
- Izinkan berjalan di latar belakang. Xiaomi, Oppo, Vivo, dan Realme juga perlu "Mulai otomatis". "Paksa berhenti" di setelan HP menghentikan laporan sampai aplikasinya dibuka lagi.
- TV dan box Android: browser biasanya tidak ada, jadi pasang APK-nya lewat flashdisk atau aplikasi pengunduh. Setelah terdaftar, ubah jenis asetnya dari HP jika perlu.
- Android 6 sampai 7.0 bisa menolak sertifikat HTTPS yang diterbitkan Let's Encrypt. Jika mendaftar selalu gagal padahal internetnya jalan, itu penyebabnya.
- Nomor seri pabrik tidak bisa dibaca aplikasi. Jika HP itu sudah tercatat sebagai aset, isi nomor serinya saat mendaftar supaya ditautkan.

### Penjaga cabang (printer, CCTV, router)

Satu komputer ber-agent per cabang mem-ping perangkat yang tidak bisa dipasangi agent, tiap menit, lalu melaporkannya. Komputer yang sama mengukur internet cabang itu dan mencari perangkat di jaringannya.

1. Pilih komputer yang selalu menyala dan tidak dibawa keluar. Buka asetnya, tekan **Ubah**, lalu centang **Penjaga cabang**. Butuh agent Windows 1.3.0 atau Linux/macOS 1.1.0 ke atas, dan untuk internet serta pencarian Windows 1.4.3 atau Linux/macOS/BSD 1.3.0; pasang ulang agent yang lebih lama dengan perintah di halaman cabang.
2. Buka halaman cabang, lalu **Perangkat di jaringan ini**. Tekan **Jadikan aset** di printer, CCTV, atau router yang mau dipantau; nama, jenis, dan alamatnya sudah terisi. Kalau asetnya sudah ada, tekan **Ubah** di aset itu dan pilih **Alamat IP**-nya. Pakai IP statis, atau reservasi DHCP di router. Untuk perangkat 24 jam, centang semua hari dan isi 00:00 sampai 23:59.

Hasil pertama muncul dalam sekitar 3 menit. Perangkat dianggap mati setelah 3 cek berturut-turut tidak dijawab. Jika penjaganya sendiri mati, perangkat yang dijaganya tampil **Tidak dipantau**, bukan merah.

Perangkat selalu tampak mati padahal menyala: jalankan `ping <alamat IP>` di komputer penjaga. Jika tidak dijawab, periksa alamatnya, atau nyalakan izin ping (ICMP) di perangkat itu. Penjaga hanya bisa mengecek alamat jaringan lokal di cabangnya sendiri, maksimal 100 per cabang.

**Pencarian perangkat** diulang sehari sekali, tiap jam selama ada perangkat yang tidak menjawab, atau saat **Cari sekarang** ditekan. Kalau IP perangkat berubah, asetnya ikut diperbarui lewat MAC-nya. Yang dicari hanya jaringan komputer itu sendiri, 254 alamat; VLAN lain tidak ikut. Jadi pilih penjaga yang satu jaringan dengan printer dan CCTV-nya. Halaman itu menyebut jaringan lain di cabang yang tidak ikut dicari. Antivirus atau firewall kantor bisa menyebutnya pemindaian jaringan, dan itu memang benar.

### Internet cabang

Halaman cabang menampilkan internet yang lancar, lambat, atau putus, grafik 24 jam, dan daftar gangguan beserta durasinya. Perkiraan sebabnya dilihat dari router: kalau router tetap menjawab selama putus, kemungkinan dari ISP; kalau router juga diam, kemungkinan router atau kabelnya. Putus baru tampil setelah internetnya tersambung lagi, karena selama putus tidak ada laporan yang bisa dikirim.

- Yang diukur waktu tanggap dan paket yang hilang ke 8.8.8.8 dan 1.0.0.1, bukan kecepatan Mbps.
- Lambat berarti di atas 150 ms atau 10% paket hilang selama sekitar 5 menit. Batasnya bisa diubah di `.env`: `BATAS_INTERNET_MS` dan `BATAS_INTERNET_HILANG_PERSEN`.
- Penjaga yang memakai WiFi ikut mengukur WiFi-nya. Pakai komputer yang tersambung kabel supaya hasilnya bisa dijadikan bukti ke ISP.
- Jaringan yang memblokir ping tidak bisa diukur.

## Remote desktop

Arunika Netra memakai [RustDesk](https://rustdesk.com), bukan remote buatan sendiri: tidak ada jalur kendali lewat server Arunika Netra, jadi server yang dibobol tidak membuka semua komputer klien.

1. Pasang RustDesk di komputer kamu dan di perangkat yang mau di-remote (Windows, Linux, macOS, Android). Atur password permanennya di perangkat itu jika perlu diakses tanpa orang.
2. ID-nya terisi sendiri di komputer yang ada agent-nya (Windows mulai agent 1.2.0), paling lama satu jam setelah RustDesk dipasang. Untuk Android atau perangkat tanpa agent, isi **ID RustDesk** lewat Ubah aset.
3. Buka detail aset, tekan **Buka RustDesk**, lalu isi password RustDesk perangkat itu. Password tidak disimpan di Arunika Netra. Viewer tidak melihat tombol ini.
