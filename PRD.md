# PRD: Arunika Netra

## 0. Info Dokumen
- Versi: 1.25
- Status: Draft
- Pemilik: Naufal Rifqi Z
- Terakhir diubah: 2026-12-26

| Versi | Tanggal | Perubahan |
|---|---|---|
| 1.0 | 2026-12-18 | Draft awal dari hasil diskusi Fase 0–2 |
| 1.1 | 2026-12-18 | Tambah harga beli aset (Q-02, BR-18). FR-13 Import aset dari CSV masuk Wajib (BR-19, EC-19–EC-23). Pembatasan klien per IT dikonfirmasi Wajib. Daftar library disetujui, ditambah `csv`. Masalah saat ini dilengkapi (Q-01). |
| 1.2 | 2026-12-18 | FR-14 Kondisi PC masuk Wajib: pemakaian CPU, RAM, dan drive, serta kesehatan, suhu, dan keausan disk. Hanya nilai terakhir yang disimpan. Peringatan "Perlu dicek" di beranda (G-06, BR-20, BR-21, EC-24–EC-26). Suhu CPU tidak dikerjakan. Tanpa library baru. |
| 1.3 | 2026-12-18 | FR-13 menerima file Excel (.xlsx) selain CSV; template tersedia dalam .xlsx (semua kolom Text) dan CSV. Library `calamine` dan `rust_xlsxwriter` disetujui. |
| 1.4 | 2026-12-19 | FR-11: restore mengganti isi tabel dalam satu transaction, bukan mengganti file database. FR-05: pendaftaran ke aset yang dipensiunkan ditolak (EC-27). |
| 1.5 | 2026-12-19 | FR-12 dikerjakan: exe agent disalin ke Program Files, alamat server wajib HTTPS, ada perintah `cek` dan `jalankan`. Kesehatan disk RAID, USB, dan mesin virtual tidak dipercaya kecuali suhunya terbaca (EC-24). Nomor seri dibaca lewat `sysinfo`, bukan `wmi`. |
| 1.6 | 2026-12-19 | Agent mengirim token lamanya saat dipasang ulang, supaya PC tanpa nomor seri tidak menjadi aset dobel (BR-08, AC-05.5, EC-03). |
| 1.7 | 2026-12-19 | Persiapan production: `paket.ps1` dan `pasang.ps1`, service server memakai akun `NT SERVICE\PantauIT` (bukan SYSTEM), lokasi di Program Files atau folder pilihan (`-Folder`), dan `BIND_ADDR` selain loopback ditolak (NFR-01, NFR-02, NFR-09). |
| 1.8 | 2026-12-21 | FR-04: kolom `alias` (migration `0002`), tombol "Duplikat" untuk mencatat aset sejenis, dan ekspor daftar aset ke Excel sesuai filter (AC-04.9–04.11). FR-13: kolom `alias` di template; baris berisi `kode_aset` (dari file ekspor) ditolak supaya aset tidak dobel (EC-28, AC-13.11). Siapa pemakai perangkat tetap memakai kolom `pemakai`; aset rusak tetap memakai status Rusak. |
| 1.9 | 2026-12-21 | FR-03: perintah pasang agent di halaman cabang mengunduh exe dari server (`/static/pantauit-agent.exe`, ikut di paket, tanpa login) lalu memasangnya; ada tautan unduh untuk pasang manual (AC-03.5). |
| 1.10 | 2026-12-21 | FR-15 Spesifikasi PC: agent 1.1.0 mengirim pabrikan, model, motherboard, BIOS, prosesor, keping RAM, GPU, kapasitas disk, build Windows, dan MAC (dibaca maks 1 kali per 60 menit). Panel "Spesifikasi" di detail aset. Merek dan model aset yang kosong diisi otomatis, tercatat di audit (`agent.isi_aset`). Kolom `agent.spek`, `disk[].total_gb`, EC-29. Tanpa library baru. |
| 1.11 | 2026-12-21 | FR-08: ekspor daftar aktivitas ke Excel sesuai filter, untuk laporan IT (AC-08.5). Tanpa migration dan library baru. |
| 1.12 | 2026-12-21 | FR-04: "Jumlah unit" di form tambah aset (banyak aset sejenis sekaligus, nama bernomor urut) ubah status beberapa aset sekaligus lewat centang di daftar aset, dan unit sejenis di daftar aset digabung jadi satu baris yang bisa dibuka (AC-04.12–04.14). Tanpa migration dan library baru. |
| 1.13 | 2026-12-21 | Alamat CSS, JS, dan ikon diberi versi server (`?v=`), karena proxy seperti Cloudflare memaksa browser menyimpan file lama sampai 4 jam setelah update (EC-30). |
| 1.14 | 2026-12-22 | FR-16 Peran Viewer: hanya melihat beranda, aset, dan laporan aktivitas, untuk semua klien (owner, GM) atau klien/cabang tertentu. Pembatasan klien untuk IT dihapus (BR-04). Data sensitif bisa disembunyikan per akun (BR-22). FR-08: laporan aktivitas per tahun, bulan, atau tanggal dengan ringkasan jumlah (AC-08.6–08.7). Migration `0004`, tanpa library baru. |
| 1.15 | 2026-12-22 | FR-07: beranda jadi ringkasan saja. Daftar per perangkat dan aktivitas terbaru diganti angka yang bertautan ke daftarnya, ditambah kesehatan per cabang, aset per jenis, dan grafik aktivitas IT 14 hari (AC-07.7–AC-07.10). Filter status aset "Selain dipensiunkan". |
| 1.16 | 2026-12-24 | FR-17 Agent untuk Linux, macOS, dan BSD (skrip `sh`), Windows 7, 8, dan 32-bit (file `cmd`), dan Android 6+ (APK). FR-18 Remote desktop lewat RustDesk: tautan di detail aset, tanpa jalur kendali lewat server PantauIT. Keduanya tadinya "Nanti" atau "Tidak dikerjakan". `drive[].huruf` boleh berisi tempat pasang seperti "/home". Migration `0005`, tanpa library baru. |
| 1.17 | 2026-12-24 | FR-19 Penjaga cabang: satu komputer ber-agent per cabang mengecek printer, CCTV, dan router lewat ping, tadinya "Nanti". Agent Windows 1.3.0 dan Linux/macOS 1.1.0. BR-02 diperluas, BR-23, EC-31 sampai EC-33. Migration `0006`, tanpa library baru. |
| 1.19 | 2026-12-24 | FR-20 Remote desktop lewat PantauIT (PRD 1.18, server 1.10.0, agent 1.4.0) dikeluarkan dari `master` dan dikembangkan di branch `remote-desktop`. Agent 1.4.0 yang sudah terpasang tetap melapor seperti biasa. Nomor FR-20, BR-24, EC-34, dan EC-35 tidak dipakai ulang. |
| 1.21 | 2026-12-25 | FR-21 Komponen, sparepart, dan riwayat perubahan aset. FR-22 Windows yang tidak didukung lagi. FR-23 Jadwal cabang dan hari libur. FR-24 Notifikasi Telegram, tadinya "Nanti". BR-25 sampai BR-27, EC-36 sampai EC-39. Agent Windows 1.4.2, Linux/macOS/BSD 1.2.0, dan Windows 7 1.1.0 mengirim nomor seri RAM dan disk; agent lama tetap diterima. Batas laporan 16 KB. Server 1.12.0, migration `0007` sampai `0009`, tanpa library baru. PRD 1.20 dan agent 1.5.0 dipakai branch `remote-desktop`. |
| 1.22 | 2026-12-25 | FR-25 Tiket: masalah yang belum beres dicatat IT, atau dilaporkan orang cabang lewat link tanpa login. "Bukan helpdesk/tiket" jadi "Bukan helpdesk penuh". UF-08, BR-28, BR-29, EC-40. Laporan baru dikabarkan ke Telegram (AC-24.6). Aset yang ada di tiket tidak bisa dihapus permanen (BR-05). Masih di server 1.12.0, migration `0010`, tanpa library baru. |
| 1.23 | 2026-12-25 | FR-26 Internet cabang dan FR-27 Cari perangkat otomatis, keduanya lewat penjaga cabang. BR-23 diperluas: penjaga juga mengukur internet dan mencari perangkat di jaringannya sendiri. BR-30, BR-31, EC-41 sampai EC-45; EC-32 diubah. Batas laporan 64 KB. Server 1.13.0, agent Windows 1.4.3, Linux/macOS/BSD 1.3.0, migration `0011`, tanpa library baru. |
| 1.24 | 2026-12-25 | FR-27: PC penjaga tidak ikut terhitung di hasil pencariannya sendiri, dan halamannya menyebut jaringan lain di cabang itu yang tidak ikut dicari (AC-27.6, AC-27.7). EC-45 diubah. Server 1.13.1, agent tetap. |
| 1.25 | 2026-12-26 | Nama aplikasi berubah dari PantauIT menjadi Arunika Netra, dengan logo baru (design.md 2.4) dan favicon. Nama service, folder, dan file `pantauit-*` tetap. Server 1.14.0, APK 1.2.0 (menerima server dengan nama lama dan baru), APK agent 1.0.1, agent lain tetap. |

## 1. Ringkasan
Arunika Netra adalah aplikasi web untuk tim IT yang menangani beberapa klien dengan banyak cabang yang tidak berada di satu jaringan. Aplikasi ini mencatat aset (PC, laptop, server, printer, router, CCTV, HP), memantau komputer Windows lewat agent kecil yang melapor ke server setiap 60 detik (termasuk pemakaian CPU, RAM, dan disk serta kesehatan dan suhu disk), menampung laporan masalah dari cabang, dan mencatat pekerjaan IT. Aplikasi berjalan di server Windows milik sendiri, diakses lewat Cloudflare Tunnel, dan nyaman dibuka dari HP. Data disimpan di SQLite dengan backup otomatis harian serta menu backup dan restore.

## 2. Masalah & Tujuan
### 2.1 Masalah saat ini
- Perangkat tersebar di 11+ cabang dan beberapa klien yang tidak satu jaringan, sehingga tidak bisa dipantau dari satu tempat dengan cara ping biasa.
- Data aset dan pekerjaan IT saat ini dicatat di Excel; belum ada pemantauan perangkat yang terpusat.

### 2.2 Tujuan terukur
| ID | Tujuan | Ukuran berhasil |
|---|---|---|
| G-01 | Perangkat Windows terpantau | ≥ 95% PC/laptop/server Windows berstatus aktif sudah terpasang agent dalam 1 bulan setelah rilis |
| G-02 | Gangguan cepat ketahuan | Perangkat yang mati di tengah jadwalnya tampil merah ≤ 7 menit setelah laporan terakhirnya |
| G-03 | Pencatatan aktivitas cepat | Mencatat 1 aktivitas dari HP ≤ 60 detik |
| G-04 | Data aman | Backup otomatis setiap hari; restore dari daftar backup di server selesai ≤ 5 menit |
| G-05 | Pindah dari Excel cepat | Seluruh data aset dari Excel masuk ke aplikasi lewat import ≤ 1 hari kerja |
| G-06 | Disk bermasalah ketahuan sebelum mati | Disk yang dinilai Windows tidak sehat tampil di "Perlu dicek" ≤ 2 jam setelah Windows mendeteksinya |

### 2.3 Bukan tujuan
- Bukan RMM penuh: tidak ada perintah jarak jauh atau patch. Remote desktop diserahkan ke RustDesk (FR-18).
- Bukan MDM: HP hanya dicatat sebagai aset.
- Bukan helpdesk penuh: tiket (FR-25) hanya menjaga supaya laporan masalah tidak terlewat, tanpa SLA, prioritas, percakapan, atau email.
- Tidak memantau aktivitas karyawan.

## 3. Pengguna & Peran
| Peran | Siapa | Kebutuhan utama |
|---|---|---|
| Superadmin | Pemilik / kepala IT | Kelola pengguna, klien, cabang; backup dan restore; lihat log audit |
| IT | Teknisi IT | Kelola aset, pasang agent, pantau perangkat, catat aktivitas, untuk semua klien |
| Viewer | Owner, GM, atau orang cabang | Melihat kondisi perangkat, daftar aset, dan laporan kerja IT; tidak bisa mengubah apa pun (FR-16) |
| Pelapor | Orang cabang, tanpa akun | Melaporkan masalah lewat link cabangnya dan mengecek statusnya (FR-25) |

Orang dari pihak klien bisa diberi akun Viewer yang dibatasi ke klien atau cabangnya.

## 4. Alur Utama
### UF-01: Menyiapkan klien baru
1. Superadmin membuat klien dan cabang-cabangnya, termasuk zona waktu dan jadwal pantau tiap cabang (FR-23).
2. Sistem membuat kode pendaftaran untuk setiap cabang.
3. Superadmin membuat akun IT dan, jika perlu, akun Viewer beserta klien atau cabang yang boleh dilihat (BR-04).
- Hasil akhir: klien siap diisi aset dan dipasangi agent.

### UF-02: Memasang agent di PC
1. IT membuka halaman cabang dan menyalin perintah pemasangan yang sudah berisi kode pendaftaran.
2. IT menjalankan perintah itu di PC sebagai Administrator; perintah itu mengunduh agent dari server lalu memasangnya.
3. Agent mendaftar; sistem menautkannya ke aset dengan nomor seri yang cocok atau membuat aset baru berlabel "perlu dilengkapi" (BR-08).
4. Agent terpasang sebagai Windows service dan mulai melapor setiap 60 detik.
- Hasil akhir: aset tampil "Online" ≤ 2 menit setelah pemasangan.

### UF-03: Memantau dan menangani gangguan
1. IT mendapat kabar di Telegram (FR-24), atau membuka dashboard di HP; halaman memuat ulang otomatis setiap 60 detik.
2. Aset yang tidak melapor di dalam jadwalnya tampil merah, dikelompokkan per klien dan cabang (BR-02). Aset dengan disk tidak sehat, hampir penuh, atau terlalu panas tampil kuning di "Perlu dicek" (BR-21).
3. IT membuka detail aset: info terakhir dari agent, kondisi PC (CPU, RAM, drive, disk), dan riwayat status.
4. Setelah menangani, IT mencatat aktivitas (UF-04).

### UF-04: Mencatat aktivitas
1. IT membuka aset atau cabang, lalu menekan "Catat aktivitas".
2. IT mengisi jenis, tanggal kerja, dan keterangan, lalu menyimpan.
- Hasil akhir: aktivitas muncul di riwayat aset (jika ada) dan di daftar aktivitas cabang.

### UF-05: Backup dan restore
1. Sistem membuat backup otomatis setiap hari jam 02:00 WIB.
2. Superadmin bisa mengunduh backup kapan saja.
3. Untuk restore, Superadmin memilih backup dari daftar di server atau mengunggah file, lalu mengetik `PULIHKAN` sebagai konfirmasi.
4. Sistem membuat backup data saat ini dulu, lalu mengganti database.
- Hasil akhir: data kembali ke kondisi backup; semua pengguna harus login ulang.

### UF-06: Memindahkan data aset dari Excel
1. Superadmin membuat klien dan cabang (UF-01).
2. Pengguna mengunduh template Excel (.xlsx) atau CSV dari aplikasi, lalu menyalin data dari Excel lama ke template itu.
3. File disimpan sebagai .xlsx, atau sebagai "CSV UTF-8".
4. Pengguna mengunggah file dan menekan "Periksa saja"; sistem menampilkan daftar error per baris jika ada.
5. Setelah semua baris benar, pengguna menekan "Impor".
- Hasil akhir: semua aset dari file tersimpan sekaligus, atau tidak ada sama sekali jika ada error (BR-19).

### UF-07: Mengganti atau memindah komponen
1. IT mengganti RAM di PC-01. Setelah PC menyala lagi, paling lama satu jam, agent membaca isinya: yang baru tercatat dipasang, yang lama tercatat dilepas dan masuk daftar Sparepart.
2. IT membuka Sparepart dan mencatat ke mana RAM lama itu: disimpan, dipasang di aset lain, rusak, dibuang atau dijual, atau hilang.
3. Jika RAM itu dipasang di PC lain milik klien yang sama dan nomor serinya terbaca, pindahnya tercatat sendiri; langkah 2 tidak perlu.
- Hasil akhir: tiap barang yang pernah terpasang diketahui asalnya, kapan dilepas, dan keberadaannya sekarang.

### UF-08: Menangani laporan masalah
1. Orang cabang mengirim WA, lalu IT menekan "Catat tiket" dan mengisi pelapor serta masalahnya. Atau orang cabang membuka link laporan cabangnya dan mengisinya sendiri; IT mendapat kabar di Telegram.
2. IT membuka tiketnya, memilih asetnya, lalu menyimpannya sebagai Dikerjakan. Keterangan seperti "Menunggu toner" terbaca pelapor di halaman statusnya.
3. Setelah beres, IT memilih Selesai dan menulis apa yang dikerjakan.
- Hasil akhir: tiket ditutup, pekerjaannya tercatat di Aktivitas (BR-28), dan lama penanganannya diketahui.
- Kalau gagal: laporan iseng atau dobel ditutup sebagai Batal dengan alasan, tanpa aktivitas.

## 5. Scope
### Wajib (versi 1)
- FR-01 Login, sesi, dan ganti password sendiri
- FR-02 Kelola pengguna
- FR-03 Kelola klien dan cabang
- FR-04 Kelola aset (termasuk jadwal pantau)
- FR-05 Pendaftaran agent
- FR-06 Laporan agent dan status koneksi
- FR-07 Dashboard monitoring
- FR-08 Catatan aktivitas
- FR-09 Log audit
- FR-10 Backup
- FR-11 Restore
- FR-12 Program agent Windows
- FR-13 Import aset dari CSV
- FR-14 Kondisi PC (pemakaian dan kesehatan disk)
- FR-15 Spesifikasi PC
- FR-16 Peran Viewer
- FR-17 Agent untuk Linux, macOS, BSD, Windows lama, dan Android
- FR-18 Remote desktop lewat RustDesk
- FR-19 Penjaga cabang (printer, CCTV, router)
- FR-21 Komponen, sparepart, dan riwayat perubahan aset
- FR-22 Windows yang tidak didukung lagi
- FR-23 Jadwal cabang dan hari libur
- FR-24 Notifikasi Telegram
- FR-25 Tiket
- FR-26 Internet cabang
- FR-27 Cari perangkat otomatis
- Tampilan responsive untuk HP dan desktop

### Nanti
- Notifikasi lewat email
- Riwayat dan grafik CPU/RAM/disk (versi 1 hanya nilai terakhir)
- Salinan backup otomatis ke NAS/cloud; kompresi file backup
- Ekspor laporan selain daftar aset, aktivitas, dan tiket (ketiganya sudah bisa diekspor ke Excel: FR-04, FR-08, FR-25)
- Label QR aset, pengingat garansi habis
- Kondisi disk DVR dan lalu lintas router lewat SNMP (menunggu daftar merek perangkatnya)
- Update agent otomatis; pemasangan agent massal (GPO)
- Code signing untuk file agent
- Halaman pengaturan (versi 1 memakai file `.env`)
- FR-20 Remote desktop lewat Arunika Netra, dengan izin orang di perangkat itu (branch `remote-desktop`)

### Tidak dikerjakan
- Perintah jarak jauh, instal software jarak jauh, patch management (alasan: rumit dan berisiko tinggi jika aplikasi dibobol)
- Mengatur HP (kunci, hapus data, pasang aplikasi) dan memantau iPhone (alasan: butuh MDM, produk yang berbeda)
- Pemantauan aktivitas karyawan (alasan: privasi)
- Helpdesk penuh: SLA, prioritas, percakapan, lampiran, dan email masuk (alasan: di luar kebutuhan; tiket ringannya di FR-25)
- Suhu CPU (alasan: Windows tidak menyediakannya secara andal; butuh driver kernel yang sering ditandai antivirus dan punya celah keamanan)

## 6. Kebutuhan Fungsional
Catatan: "Viewer (lihat)" berarti hanya melihat, sebatas klien dan cabang yang dipilih untuk akun itu (BR-04), tanpa data sensitif (BR-22).

### FR-01: Login, sesi, dan ganti password sendiri
- Peran: Superadmin, IT, Viewer
- Prioritas: Wajib
- Terkait: BR-13, NFR-01, NFR-02, NFR-06
- Deskripsi: Pengguna login dengan username dan password. Sesi berakhir setelah 8 jam tidak aktif. Pengguna bisa mengganti password sendiri; setelah diganti, sesi di perangkat lain diakhiri. Superadmin pertama dibuat lewat perintah di server, bukan lewat web.
- Kriteria penerimaan:
  - AC-01.1 Given pengguna "budi" aktif, When login dengan password benar, Then masuk ke dashboard dan audit `login.sukses` tercatat dengan IP dari header `CF-Connecting-IP`.
  - AC-01.2 Given password salah atau username tidak ada, When login, Then ditolak dengan pesan yang sama "Username atau password salah" dan audit `login.gagal` tercatat.
  - AC-01.3 Given "budi" gagal login 5 kali dalam 15 menit, When mencoba ke-6 kali dengan password benar, Then ditolak dengan pesan "Akun dikunci sementara. Coba lagi dalam 15 menit."
  - AC-01.4 Given sesi terakhir aktif 8 jam 1 menit lalu, When membuka halaman apa pun, Then diarahkan ke halaman login.
  - AC-01.5 Given akun "budi" dinonaktifkan Superadmin saat budi sedang login, When budi membuka halaman berikutnya, Then sesinya diakhiri dan diarahkan ke login.
  - AC-01.6 Given budi mengganti password menjadi "abc123" (6 karakter), When disimpan, Then ditolak dengan pesan "Password minimal 10 karakter".
  - AC-01.7 Given server baru dipasang, When menjalankan `pantauit-server.exe buat-superadmin --username admin`, Then sistem meminta password dua kali dan membuat akun Superadmin.

### FR-02: Kelola pengguna
- Peran: Superadmin
- Prioritas: Wajib
- Terkait: BR-04, BR-07, EC-13
- Deskripsi: Superadmin membuat, mengubah, mereset password, dan menonaktifkan pengguna, serta memilih peran dan apa saja yang boleh dilihat (FR-16). Username tidak bisa diubah setelah dibuat. Reset password atau menonaktifkan akun langsung mengakhiri sesi pengguna itu.
- Kriteria penerimaan:
  - AC-02.1 (diganti AC-16.2)
  - AC-02.2 Given pengguna IT, When membuka daftar aset, Then aset semua klien tampil, walau di versi server sebelum 1.6.0 ia dibatasi ke satu klien.
  - AC-02.3 Given pengguna IT, When membuka `/pengguna`, Then ditolak 403 dengan pesan "Kamu tidak punya akses ke halaman ini."
  - AC-02.4 Given hanya ada 1 Superadmin aktif, When ia menonaktifkan dirinya atau mengubah perannya menjadi IT atau Viewer, Then ditolak dengan pesan "Minimal harus ada 1 Superadmin aktif."
  - AC-02.5 Given username "Sari" dibuat saat "sari" sudah ada, When disimpan, Then ditolak dengan pesan "Username sudah dipakai".

### FR-03: Kelola klien dan cabang
- Peran: Superadmin (ubah), IT (lihat)
- Prioritas: Wajib
- Terkait: FR-25, BR-07, BR-16, BR-29
- Deskripsi: Superadmin mengelola klien dan cabang. Setiap cabang punya zona waktu, kode pendaftaran agent, jadwal pantau bawaan yang boleh kosong (FR-23), dan link laporan yang boleh mati (BR-29). IT bisa melihat halaman cabang beserta perintah pemasangan agent: satu baris PowerShell yang mengunduh `pantauit-agent.exe` dari server ini lalu menjalankan `install`, plus tautan unduh exe untuk pasang manual. Exe disajikan dari folder `static` tanpa login, karena PC yang dipasang belum punya akun; isinya tidak rahasia (kode cabang ada di perintah, bukan di exe).
- Kriteria penerimaan:
  - AC-03.1 Given Klien A punya cabang "Medan", When Superadmin menambah cabang " medan" di Klien A, Then ditolak dengan pesan "Nama cabang sudah ada di klien ini"; di Klien B nama itu boleh.
  - AC-03.2 Given cabang baru dibuat tanpa memilih zona waktu, When disimpan, Then zona waktu = WIB (offset 420) dan kode pendaftaran 12 karakter dibuat otomatis.
  - AC-03.3 Given kode cabang Medan dibuat ulang, When agent baru mendaftar dengan kode lama, Then ditolak; agent yang sudah terdaftar tetap bisa melapor.
  - AC-03.4 Given cabang Medan punya 3 aset, When dinonaktifkan, Then cabang hilang dari pilihan di form, 3 aset tetap ada, dan pendaftaran agent dengan kodenya ditolak.
  - AC-03.5 Given `URL_PUBLIK=https://it.domainmu.com` dan kode cabang ABCD2345EFGH, When halaman cabang dibuka, Then perintahnya mengunduh `https://it.domainmu.com/static/pantauit-agent.exe` ke `%TEMP%` (TLS 1.2, jalan di PowerShell 5.1) lalu menjalankan `install --server https://it.domainmu.com --kode ABCD2345EFGH`; tautan "Unduh pantauit-agent.exe" mengunduh exe yang sama tanpa login.

### FR-04: Kelola aset
- Peran: Superadmin, IT; Viewer (lihat)
- Prioritas: Wajib
- Terkait: FR-21, FR-22, FR-23, BR-03, BR-05, BR-10, BR-15, BR-16, BR-18, EC-12, EC-15, EC-18, NFR-03, NFR-13
- Deskripsi: Tambah, ubah, cari, filter, pensiunkan, dan hapus aset, termasuk harga beli (opsional). Pemakai = orang atau bagian yang memakai perangkat; alias = nama panggilan perangkat (keduanya opsional). Jadwal pantau aset mengikuti jadwal cabangnya, diisi sendiri, atau tanpa jadwal (FR-23). Filter: klien, cabang, jenis, status, status pantau, perlu dilengkapi, perlu dicek, Windows tidak didukung. Pencarian: nama, alias, kode aset, nomor seri, pemakai. 50 baris per halaman. Detail aset menampilkan info agent, kondisi PC (FR-14), spesifikasi PC (FR-15), komponen dan riwayat perubahan (FR-21), 30 riwayat status terakhir, dan aktivitas. Tombol "Duplikat" di detail aset membuka form tambah yang sudah terisi data aset itu, untuk mencatat banyak aset sejenis yang merek, model, atau statusnya berbeda (contoh: banyak UPS, sebagian rusak). Form tambah punya "Jumlah unit" (1–100): lebih dari 1 berarti disimpan sebagai beberapa aset dengan data sama dan nama bernomor urut (UPS-01 jadi UPS-01 sampai UPS-04; nama tanpa angka di akhir diberi -01, -02, dan seterusnya), nomor seri harus kosong. Di daftar aset, aset bisa dicentang lalu diubah statusnya sekaligus (misalnya 2 dari 4 UPS jadi Rusak), maksimal 500 per kali. Unit sejenis (nama dasar tanpa nomor urut, cabang, dan jenis sama) tampil sebagai satu baris, misalnya "UPS APC · 4 unit · 2 Rusak", yang dibuka untuk melihat dan mencentang unitnya; 50 baris per halaman dihitung dari baris ini. Tombol "Ekspor Excel" di daftar aset mengunduh semua aset yang cocok dengan pencarian dan filter saat itu (tanpa batas halaman) sebagai .xlsx berkolom `kode_aset`, kolom template FR-13, dan `sistem_operasi` dari agent (diabaikan saat diimpor).
- Kriteria penerimaan:
  - AC-04.1 Given Klien A punya aset dengan nomor seri "5CG1234XYZ", When IT menambah aset lain di Klien A dengan nomor seri "5cg1234xyz ", Then ditolak dengan pesan "Nomor seri sudah dipakai aset LAPTOP-FIN-03"; di Klien B nomor seri itu boleh.
  - AC-04.2 Given jadwal Sen–Sab 08:00–16:00, When disimpan, Then tersimpan; jadwal 08:00–08:00 ditolak dengan pesan "Jam mulai dan jam selesai tidak boleh sama".
  - AC-04.3 Given aset tanpa aktivitas, When Superadmin menghapusnya, Then aset terhapus; Given aset punya 2 aktivitas, When dihapus, Then ditolak dengan pesan "Aset punya riwayat aktivitas. Pensiunkan saja."
  - AC-04.4 Given pengguna IT, When mengirim request hapus aset, Then ditolak 403 dan aset tetap ada.
  - AC-04.5 Given 1.000 aset, When mencari "FIN", Then hasil tampil < 1 detik dengan 50 baris per halaman.
  - AC-04.6 Given IT1 dan IT2 membuka form aset yang sama dan IT1 menyimpan duluan, When IT2 menyimpan, Then ditolak dengan pesan "Data sudah diubah orang lain. Muat ulang halaman." dan perubahan IT1 tetap.
  - AC-04.7 Given aset punya agent aktif, When status diubah menjadi "dipensiunkan", Then token agent itu otomatis dicabut (BR-15).
  - AC-04.8 Given harga beli diisi "12.500.000", When disimpan, Then tersimpan 12500000 dan tampil "Rp12.500.000"; Given "-5000", Then ditolak dengan pesan "Harga beli tidak boleh negatif"; Given "1.250,50", Then ditolak dengan pesan "Harga beli harus bilangan bulat Rupiah".
  - AC-04.9 Given aset UPS-09 beralias "UPS kasir depan", When mencari "kasir dep", Then UPS-09 tampil dengan aliasnya di daftar dan di detail; alias lebih dari 100 karakter ditolak dengan pesan "Alias maksimal 100 karakter".
  - AC-04.10 Given aset UPS-09 (merek APC, nomor seri AS1, pemakai Kasir), When menekan "Duplikat", Then form tambah terisi nama "UPS-10", merek APC, dan data lainnya, dengan nomor seri, pemakai, dan alias kosong; menyimpannya membuat aset baru. Given aset klien lain, When membuka `/aset/baru?dari=<id>`, Then 404.
  - AC-04.11 Given Viewer dibatasi ke Klien A dan filter status Rusak, When menekan "Ekspor Excel", Then file .xlsx berisi aset rusak di Klien A saja; harga tersimpan sebagai angka; tanpa login dialihkan ke halaman login.
  - AC-04.12 Given form tambah aset berisi nama "UPS APC" dan jumlah unit 4, When disimpan, Then tersimpan 4 aset "UPS APC-01" sampai "UPS APC-04" dengan data yang sama, masing-masing tercatat di audit, lalu daftar aset menampilkan keempatnya; Given jumlah unit 2 dan nomor seri terisi, Then ditolak dan tidak ada yang tersimpan.
  - AC-04.13 Given IT "sari" mencentang UPS APC-02 dan UPS APC-03 lalu memilih status Rusak, When menekan "Ubah status", Then kedua aset jadi Rusak, audit mencatat status lama dan baru per aset, dan daftar kembali dengan pencarian yang sama; Given salah satu aset yang dicentang milik klien lain, Then semuanya batal (404); dipensiunkan sekaligus juga mencabut token agent (BR-15).
  - AC-04.14 Given UPS APC-01 sampai UPS APC-04 di Medan (2 rusak) dan UPS-05 di Binjai, When daftar aset dibuka, Then UPS APC tampil satu baris "4 unit · 2 Rusak" dengan status pantau terburuk unitnya dan bisa dibuka untuk melihat keempat unit; UPS-05 tetap baris sendiri karena cabangnya beda; aset satu-satunya tampil seperti biasa.

### FR-05: Pendaftaran agent
- Peran: sistem (dipicu agent)
- Prioritas: Wajib
- Terkait: BR-08, BR-09, BR-17, EC-03, EC-04, EC-17, EC-27
- Deskripsi: `POST /api/agent/daftar` dengan body `{kode, hostname, nomor_seri, os, versi_agent, token_lama}`. `token_lama` hanya ada jika agent pernah dipasang di PC itu ke server yang sama. Jika berhasil, server membalas 201 berisi token baru (hanya dikirim sekali; server menyimpan hash-nya).
- Kriteria penerimaan:
  - AC-05.1 Given kode cabang Medan valid dan nomor seri "5CG1234XYZ" cocok dengan aset LAPTOP-FIN-03 di klien yang sama, When agent mendaftar, Then agent tertaut ke aset itu, token dikembalikan, dan audit `agent.daftar` tercatat.
  - AC-05.2 Given nomor seri "To be filled by O.E.M.", When agent dengan hostname "KASIR-01" mendaftar, Then aset baru dibuat: nama "KASIR-01", jenis "pc", cabang Medan, label "perlu dilengkapi".
  - AC-05.3 Given aset sudah punya agent aktif, When agent dengan nomor seri yang sama mendaftar ulang, Then token lama dicabut, token baru aktif, dan aset tetap punya tepat 1 agent aktif.
  - AC-05.4 Given 10 percobaan dengan kode salah dari IP yang sama dalam 1 jam, When percobaan ke-11 memakai kode benar, Then ditolak 429.
  - AC-05.5 Given PC tanpa nomor seri sudah terdaftar sebagai aset "KASIR-01", When `install` dijalankan lagi di PC itu, Then agent tertaut ke aset yang sama lewat `token_lama` (walau token itu sudah dicabut), dan tidak ada aset baru.

### FR-06: Laporan agent dan status koneksi
- Peran: sistem
- Prioritas: Wajib
- Terkait: BR-01, BR-14, BR-20, NFR-08, EC-01, EC-05, EC-06
- Deskripsi: `POST /api/agent/lapor` dengan header `Authorization: Bearer <token>` dan body `{hostname, nomor_seri, os, ip_lokal[], uptime_detik, versi_agent, cpu_persen, ram_persen, ram_total_mb, drive[], disk[], cek, internet, pindai}`, maksimal 64 KB; dua yang terakhir hanya dari penjaga cabang (FR-26, FR-27). Balasannya 204, atau 200 berisi `{cek[], pindai}` untuk penjaga cabang (FR-19), walau belum ada alamat yang harus dicek. Isi `drive[]` dan `disk[]` mengikuti BR-20. Laporan tidak disimpan satu per satu; server hanya memperbarui data agent dan menghitung ulang `perlu_dicek` (BR-21). Tugas latar belakang memeriksa setiap 60 detik dan mencatat perubahan status.
- Kriteria penerimaan:
  - AC-06.1 Given status agent "offline", When laporan valid diterima jam 10:00:00 (jam server), Then status menjadi "online", `terakhir_melapor` = 10:00:00, dan riwayat "online 10:00:00" tercatat.
  - AC-06.2 Given laporan terakhir jam 10:00:00 dan status "online", When pemeriksaan berjalan jam 10:05:30, Then status menjadi "offline" dan riwayat "offline" dicatat dengan waktu 10:00:00.
  - AC-06.3 Given token sudah dicabut, When laporan masuk, Then dibalas 401 dan tidak ada data yang berubah.
  - AC-06.4 Given server baru menyala jam 10:00 dan agent X terakhir melapor jam 09:30 dengan status "online", When pemeriksaan jam 10:05, Then X belum ditandai offline; jika X tetap tidak melapor, ditandai offline pada pemeriksaan pertama setelah jam 10:10.
  - AC-06.5 Given laporan berisi `cpu_persen` = 250, atau `drive[]` berisi 27 item, When dikirim, Then dibalas 400 dan tidak ada data yang berubah.

### FR-07: Dashboard monitoring
- Peran: Superadmin, IT; Viewer (lihat)
- Prioritas: Wajib
- Terkait: FR-21, FR-22, FR-24, FR-25, BR-02, BR-03, BR-21, EC-02, EC-07, NFR-05, NFR-07, NFR-12
- Deskripsi: Ringkasan saja, tanpa daftar per perangkat; setiap angka bertautan ke daftar yang sudah difilter. Aset dipensiunkan tidak dihitung. Isinya: (1) jumlah aset Bermasalah dan di berapa cabang, persentase online, strip dan jumlah per status pantau (Online, Bermasalah, Tidak melapor, Tidak dipantau), lalu total aset, Perlu dicek (BR-21), Rusak, Belum lengkap, serta Tiket belum selesai (FR-25), Windows tidak didukung (FR-22), dan Sparepart belum dicatat (FR-21) jika ada; (2) kesehatan per cabang, yang paling bermasalah di atas, paling banyak 6 baris; (3) jumlah aset per jenis beserta yang rusak; (4) aktivitas IT bulan ini, bulan lalu, dan per hari selama 14 hari terakhir (WIB). Bisa difilter per klien. Memuat ulang otomatis setiap 60 detik. Superadmin melihat banner jika backup otomatis terakhir gagal atau kabar Telegram tidak terkirim.
- Kriteria penerimaan (semua contoh: cabang WIB kecuali disebut lain, status agent "offline"):
  - AC-07.1 Given aset dengan jadwal Sen–Sab 08:00–16:00, terakhir melapor Senin 09:00, When dashboard dibuka Senin 09:30, Then aset dihitung Bermasalah (merah) dan di daftar aset tampil "Bermasalah, terakhir melapor 30 menit lalu".
  - AC-07.2 Given aset yang sama, When dibuka Senin 17:00, Then tampil abu-abu "Tidak melapor".
  - AC-07.3 Given aset jadwal Sen–Sab 08:00–16:00 yang mati sejak Minggu, When dibuka Senin 08:10, Then abu-abu "Tidak melapor"; When dibuka Senin 08:16, Then merah "Bermasalah".
  - AC-07.4 Given aset jadwal Senin 06:00–02:00, When dibuka Selasa 01:30, Then merah; When dibuka Selasa 02:30, Then abu-abu.
  - AC-07.5 Given aset di cabang WITA (offset 480) dengan jadwal Senin 08:00–16:00, When dibuka Senin 07:30 WIB (08:30 WITA), Then merah.
  - AC-07.6 Given Viewer dibatasi ke Klien A, When membuka dashboard, Then semua angka hanya menghitung aset dan aktivitas Klien A.
  - AC-07.7 Given aset SRV-MDN-01 berstatus Bermasalah dan disknya dinilai Windows "peringatan", When dashboard dibuka, Then aset dihitung di Bermasalah (merah) dan juga di Perlu dicek (kuning); alasannya tampil di detail aset.
  - AC-07.8 Given 79 aset dipakai dan 7 dipensiunkan, When dashboard dibuka, Then Total aset 79, dan menekan angka mana pun membuka daftar dengan jumlah aset yang sama.
  - AC-07.9 Given 9 cabang, When dashboard dibuka, Then tampil 5 cabang paling bermasalah dan satu baris "4 cabang lainnya" berisi jumlah sisanya.
  - AC-07.10 Given hari ini 2 Jan 2027, When dashboard dibuka, Then "Bulan lalu" menghitung aktivitas Desember 2026.

### FR-08: Catatan aktivitas
- Peran: Superadmin, IT; Viewer (lihat)
- Prioritas: Wajib
- Terkait: FR-25, BR-06, BR-11, BR-28
- Deskripsi: Mencatat pekerjaan IT. Pekerjaan dari tiket tercatat sendiri saat tiketnya selesai (BR-28). Cabang wajib diisi, aset boleh kosong (A-07). Jenis: perbaikan, instalasi, maintenance, lainnya. Teknisi = pengguna yang mencatat. Tombol "Ekspor Excel" di daftar aktivitas mengunduh semua aktivitas yang cocok dengan filter saat itu (tanpa batas halaman) sebagai .xlsx untuk laporan, berkolom Tanggal kerja, Jenis, Klien, Cabang, Aset, Kode aset, Teknisi, dan Keterangan lengkap. Tanggal kerja berupa tanggal Excel dan baris judul punya filter, jadi bisa dipilah per bulan di Excel. Daftar dan ekspor bisa dibatasi per periode: per tahun, per bulan, atau per tanggal (dari–sampai), dengan tautan cepat Hari ini, Bulan ini, dan Tahun ini (WIB). Panel ringkasan di atas daftar menghitung aktivitas pada periode dan filter itu per jenis, cabang, dan teknisi, ditambah per bulan untuk periode tahun.
- Kriteria penerimaan:
  - AC-08.1 Given IT "sari" mencatat "Ganti toner" berjenis perbaikan untuk aset Printer Lt.2, When disimpan, Then aktivitas muncul di riwayat aset dan daftar aktivitas cabang dengan teknisi "sari".
  - AC-08.2 Given keterangan kosong, When disimpan, Then ditolak dengan pesan "Keterangan wajib diisi"; Given tanggal kerja besok (zona cabang), Then ditolak dengan pesan "Tanggal kerja tidak boleh di masa depan".
  - AC-08.3 Given aktivitas buatan "sari", When IT "doni" mencoba mengubahnya, Then ditolak 403; When Superadmin mengubahnya, Then tersimpan dan audit mencatat nilai lama dan baru.
  - AC-08.4 Given aktivitas "Tarik kabel LAN lantai 2" tanpa aset di cabang Medan, When disimpan, Then tersimpan dan muncul di daftar aktivitas cabang Medan.
  - AC-08.5 Given Viewer dibatasi ke Klien A dan ada aktivitas di Klien A dan Klien B, When menekan "Ekspor Excel", Then file .xlsx berisi aktivitas Klien A saja sesuai filter, aktivitas tanpa aset tertulis "Tanpa aset"; tanpa login dialihkan ke halaman login.
  - AC-08.6 Given aktivitas bertanggal 31 Des 2025, 1 Jan 2026, dan 28 Feb 2026, When memilih periode tahun 2026, Then hanya 2 aktivitas yang tampil dan ikut diekspor; When memilih Februari 2026, Then hanya 1.
  - AC-08.7 Given periode tahun 2026, When ringkasan tampil, Then jumlahnya sama dengan jumlah baris daftar, dan menekan "Februari" membuka laporan bulan itu dengan filter lain tetap sama.

### FR-09: Log audit
- Peran: Superadmin (lihat); sistem (catat)
- Prioritas: Wajib
- Terkait: NFR-06, BR-11
- Deskripsi: Sistem mencatat aksi penting (daftar di NFR-06). Superadmin bisa memfilter log per pengguna, aksi, dan rentang tanggal.
- Kriteria penerimaan:
  - AC-09.1 Given IT mengubah status aset dari aktif menjadi rusak, When disimpan, Then audit tercatat: pengguna, waktu, aksi `aset.ubah`, detail `{"status":["aktif","rusak"]}`, dan IP.
  - AC-09.2 Given pengguna IT, When membuka `/audit`, Then ditolak 403.
  - AC-09.3 Given audit berumur 366 hari dan 364 hari, When pembersihan harian berjalan, Then yang 366 hari terhapus dan yang 364 hari tetap ada.
  - AC-09.4 Given pengguna mengganti password, When audit dicatat, Then detail tidak berisi password atau hash-nya.

### FR-10: Backup
- Peran: Superadmin; sistem
- Prioritas: Wajib
- Terkait: BR-11, BR-12, EC-10, EC-11
- Deskripsi: Backup dibuat dengan `VACUUM INTO` sehingga hasilnya konsisten walau aplikasi sedang dipakai. Backup otomatis disimpan di folder `BACKUP_DIR`. Superadmin bisa membuat dan langsung mengunduh backup, atau mengunduh backup dari daftar.
- Kriteria penerimaan:
  - AC-10.1 Given Superadmin menekan "Unduh backup sekarang" jam 09:30 WIB tanggal 18 Des 2026, When selesai, Then file `pantauit-20261218-0930-manual.db` terunduh, lolos `PRAGMA integrity_check`, dan audit `backup.unduh` tercatat.
  - AC-10.2 Given sudah ada 14 backup otomatis, When backup otomatis jam 02:00 WIB berjalan, Then backup baru tersimpan dan yang paling lama terhapus, sehingga tetap 14.
  - AC-10.3 Given server mati saat jam 02:00 dan menyala jam 07:00, When backup otomatis terakhir berumur 29 jam, Then backup otomatis langsung dibuat ≤ 5 menit setelah server menyala.
  - AC-10.4 Given disk penuh saat backup, When backup gagal, Then tidak ada file setengah jadi yang tertinggal, error tercatat di log, dan Superadmin melihat banner "Backup otomatis gagal: disk penuh".
  - AC-10.5 Given pengguna IT, When membuka halaman backup, Then ditolak 403.

### FR-11: Restore
- Peran: Superadmin
- Prioritas: Wajib
- Terkait: BR-12, NFR-04, EC-08, EC-09, EC-16
- Deskripsi: Sumber restore: pilih dari daftar backup di server, atau unggah file (maksimal 100 MB karena batas Cloudflare Free). Langkah: validasi file dan jalankan migration di salinannya jika dari versi lebih lama → mode pemeliharaan (semua request lain dibalas 503) → backup data saat ini (`...-sebelum-restore.db`) → ganti isi semua tabel dengan isi backup dalam satu transaction → hapus semua sesi → catat audit `restore` → keluar mode pemeliharaan. Jika satu langkah gagal, transaction dibatalkan dan data lama utuh. File database sendiri tidak diganti. Status backup otomatis (`info_sistem`) dan catatan percobaan login tetap milik server ini. Backup tanpa Superadmin aktif ditolak sebagai tidak valid.
- Kriteria penerimaan:
  - AC-11.1 Given Superadmin memilih backup 17 Des dan mengetik `PULIHKAN`, When restore selesai, Then file `pantauit-...-sebelum-restore.db` ada di folder backup, data sama dengan 17 Des, semua pengguna harus login ulang, dan audit `restore` tercatat.
  - AC-11.2 Given file JPG yang diganti namanya menjadi `.db`, When diunggah, Then ditolak dengan pesan "File bukan backup Arunika Netra yang valid" dan data sekarang tidak berubah.
  - AC-11.3 Given backup dengan versi skema lebih baru dari aplikasi, When diunggah, Then ditolak dengan pesan "Backup ini dari versi aplikasi yang lebih baru"; Given backup dengan versi skema lebih lama, Then diterima dan migration dijalankan.
  - AC-11.4 Given restore sedang berjalan, When agent mengirim laporan, Then dibalas 503; setelah restore selesai, laporan diterima lagi.
  - AC-11.5 Given konfirmasi diketik "pulihkan" (huruf kecil), When dikirim, Then ditolak dengan pesan "Ketik PULIHKAN untuk melanjutkan".

### FR-12: Program agent Windows
- Peran: IT (memasang)
- Prioritas: Wajib
- Terkait: FR-05, FR-06, FR-14, BR-20, NFR-10, EC-05, EC-14, EC-24
- Deskripsi: Satu file `pantauit-agent.exe` untuk Windows 10/11 dan Windows Server 2016+ (64-bit). Agent berjalan sebagai Windows service `PantauITAgent` (akun SYSTEM) yang menyala otomatis saat boot, dan menyala lagi 60 detik setelah mati tidak wajar. `install` menyalin exe ke `C:\Program Files\PantauIT\` supaya tidak bisa ditimpa pengguna biasa. Alamat server harus `https://`, kecuali `localhost`. Perintah lain: `cek` menampilkan kondisi dan spesifikasi PC tanpa mengirimnya, `jalankan` melapor dari jendela konsol. Log ada di `C:\ProgramData\PantauIT\agent.log`.
- Kriteria penerimaan:
  - AC-12.1 Given dijalankan sebagai Administrator: `pantauit-agent.exe install --server https://it.domainmu.com --kode ABCD2345EFGH`, When berhasil, Then agent mendaftar, token disimpan di `C:\ProgramData\PantauIT\agent.toml` yang hanya bisa dibaca Administrators dan SYSTEM, dan service terpasang serta berjalan.
  - AC-12.2 Given agent berjalan, When diamati 10 menit, Then laporan terkirim setiap 60 detik ± 10 detik acak (jitter, supaya ribuan agent tidak melapor bersamaan).
  - AC-12.3 Given server tidak terjangkau, When siklus lapor tiba, Then agent mencoba lagi di siklus berikutnya tanpa menumpuk antrian, dan menulis log ke file maksimal 5 MB (file lama diganti).
  - AC-12.4 Given server membalas 401, When siklus berikutnya, Then agent hanya mencoba setiap 15 menit dan menulis log "Token tidak berlaku. Daftarkan ulang agent."
  - AC-12.5 Given agent berjalan 24 jam, When diukur, Then RAM < 20 MB dan CPU rata-rata < 1%.
  - AC-12.6 Given `pantauit-agent.exe uninstall` dijalankan sebagai Administrator, When selesai, Then service dan file konfigurasi terhapus.
  - AC-12.7 Given agent berjalan 3 jam, When diamati, Then kesehatan disk dan spesifikasi (FR-15) dibaca dari Windows maksimal 1 kali per 60 menit; laporan di antaranya memakai hasil bacaan terakhir.
  - AC-12.8 Given pembacaan kesehatan disk gagal (layanan WMI error), When siklus lapor tiba, Then laporan tetap terkirim dengan `disk[]` kosong dan error ditulis di log agent.

### FR-13: Import aset dari Excel (.xlsx) atau CSV
- Peran: Superadmin, IT
- Prioritas: Wajib
- Terkait: UF-06, BR-10, BR-18, BR-19, EC-19, EC-20, EC-21, EC-22, EC-23, NFR-04
- Deskripsi: Pengguna mengunduh template .xlsx (semua kolom berformat Text) atau CSV (baris judul saja), mengisinya di Excel, lalu mengunggahnya sebagai .xlsx atau CSV. Untuk .xlsx hanya lembar pertama yang dibaca; sel angka dan tanggal dibaca dari nilainya, jadi nomor seri angka tidak berubah jadi notasi ilmiah. Kolom template: `klien`, `cabang`, `nama`, `jenis`, `merek`, `model`, `nomor_seri`, `pemakai`, `alias`, `tgl_beli`, `garansi_sampai`, `harga_beli`, `status`, `catatan`. Kolom dicocokkan berdasarkan judul, jadi template lama tanpa `alias` tetap bisa dipakai. File hasil ekspor (FR-04) juga bisa dipakai sebagai template; kolom `kode_aset` yang terisi berarti aset sudah ada (EC-28). Wajib diisi: `klien`, `cabang`, `nama`, `jenis`. Nilai `jenis`: PC, Laptop, Server, Printer, Router, CCTV, HP, Lainnya (huruf besar/kecil bebas). `status` kosong = aktif. Tanggal boleh `DD/MM/YYYY` atau `YYYY-MM-DD`. Ada dua tombol: "Periksa saja" (hanya validasi) dan "Impor" (validasi lalu simpan).
- Kriteria penerimaan:
  - AC-13.1 Given file 152 baris valid dengan pemisah `;` (Excel Indonesia), When menekan "Impor", Then 152 aset baru tersimpan dengan kode aset berurutan dan audit `aset.import` tercatat dengan jumlah 152.
  - AC-13.2 Given file 152 baris dan baris 15 memakai nomor seri yang sudah dipakai aset LAPTOP-FIN-03 di klien yang sama, When menekan "Impor", Then tidak ada aset yang tersimpan dan tampil "Baris 15: nomor seri 5CG1234XYZ sudah dipakai aset LAPTOP-FIN-03".
  - AC-13.3 Given baris 20 berharga "12.500.000" dan baris 21 "Rp 7.250.000,00", When diimpor, Then tersimpan 12500000 dan 7250000; Given baris 22 berharga "1.250,50", Then muncul error "Baris 22: harga beli harus bilangan bulat Rupiah".
  - AC-13.4 Given baris 30 bertanggal beli "31/12/2025", When diimpor, Then tersimpan 2025-12-31; Given "31/13/2025", Then muncul error "Baris 30: tanggal beli tidak valid".
  - AC-13.5 Given baris 8 berisi Klien B yang belum terdaftar, When diperiksa, Then muncul error "Baris 8: klien 'Klien B' tidak ditemukan" dan tidak ada yang tersimpan.
  - AC-13.6 Given baris 40 bernomor seri "1.23457E+11", When diperiksa, Then muncul error "Baris 40: nomor seri rusak karena format angka Excel. Ubah format kolom menjadi Text, lalu simpan ulang."
  - AC-13.7 Given file berisi 2.001 baris data, When diunggah, Then ditolak dengan pesan "Maksimal 2.000 baris per file".
  - AC-13.8 Given file valid, When menekan "Periksa saja", Then tampil ringkasan "152 aset siap diimpor ke 2 klien, 12 cabang" dan tidak ada yang tersimpan.
  - AC-13.9 Given file disimpan sebagai CSV biasa (bukan UTF-8) dan berisi huruf "é", When diunggah, Then ditolak dengan pesan "Simpan ulang file sebagai CSV UTF-8".
  - AC-13.10 Given file 2.000 baris valid, When diimpor, Then selesai < 10 detik.
  - AC-13.11 Given file hasil ekspor yang baris 2-nya berkode AST-000001, When diperiksa, Then muncul error "Baris 2: Aset AST-000001 sudah ada. Impor hanya untuk aset baru: hapus baris ini, atau kosongkan kode_aset jika memang aset lain." dan tidak ada yang tersimpan; baris dengan `kode_aset` kosong diimpor sebagai aset baru, termasuk aliasnya.

### FR-14: Kondisi PC
- Peran: sistem (dikirim agent); Superadmin, IT, Viewer (lihat)
- Prioritas: Wajib
- Terkait: FR-06, FR-07, FR-12, BR-20, BR-21, EC-24, EC-25, EC-26, NFR-08, NFR-10
- Deskripsi: Agent mengirim pemakaian CPU dan RAM, sisa ruang tiap drive, serta kesehatan, suhu, dan keausan tiap disk fisik di setiap laporan. Server hanya menyimpan nilai terakhir. Detail aset menampilkan panel "Kondisi PC" beserta waktu laporannya; nilai yang melewati batas ditandai kuning. Aset yang memenuhi BR-21 masuk daftar "Perlu dicek" di beranda dan bisa difilter di daftar aset.
- Kriteria penerimaan:
  - AC-14.1 Given laporan terakhir berisi `cpu_persen` 37, `ram_persen` 81, `ram_total_mb` 16384, drive C: total 476 GB sisa 42%, When detail aset dibuka, Then tampil "CPU 37%", "RAM 81% dari 16 GB", dan "C: sisa 42% dari 476 GB" beserta waktu laporannya.
  - AC-14.2 Given disk "Samsung SSD 870 EVO" berkesehatan sehat, suhu 38°C, aus 12%, When detail aset dibuka, Then tampil "Sehat, 38°C, aus 12%".
  - AC-14.3 Given disk di balik RAID hardware yang tidak menyediakan kesehatan dan suhu, When detail aset dibuka, Then tampil "Tidak diketahui" dengan suhu "–", dan aset tidak masuk Perlu dicek karena disk itu.
  - AC-14.4 Given kesehatan disk berubah dari sehat menjadi peringatan, When laporan berikutnya diterima, Then aset masuk Perlu dicek dengan alasan "Disk <model>: diprediksi akan rusak".
  - AC-14.5 Given batas `BATAS_DISK_SISA_PERSEN=10`, When drive D: sisa 9%, Then aset masuk Perlu dicek dengan alasan "Drive D: sisa 9%"; When sisa 10%, Then tidak.
  - AC-14.6 Given batas `BATAS_SUHU_DISK_C=60`, When suhu disk 60°C, Then aset masuk Perlu dicek dengan alasan "Disk <model>: 60°C"; When 59°C, Then tidak.
  - AC-14.7 Given `cpu_persen` 100 dan `ram_persen` 98 di setiap laporan, When dashboard dibuka, Then aset tidak masuk Perlu dicek karena CPU atau RAM.
  - AC-14.8 Given aset di Perlu dicek lalu dipensiunkan (token dicabut), When dashboard dibuka, Then aset tidak lagi tampil di Perlu dicek.

### FR-15: Spesifikasi PC
- Peran: sistem (dikirim agent); Superadmin, IT, Viewer (lihat)
- Prioritas: Wajib
- Terkait: FR-04, FR-06, FR-12, BR-20, EC-29, NFR-08
- Deskripsi: Agent 1.1.0 ke atas membaca spesifikasi PC dari Windows (WMI) saat menyala lalu maks 1 kali per 60 menit, dan mengirimnya di laporan sebagai `spek` (BR-20). Kapasitas tiap disk fisik ikut di `disk[].total_gb`. Server hanya menyimpan spesifikasi terakhir; laporan tanpa `spek` (agent 1.0.0, atau Windows tidak menjawab) tidak menghapus yang lama. Detail aset menampilkan panel "Spesifikasi": pabrikan, model, motherboard, BIOS, prosesor (core/thread), RAM (total, keping, kecepatan), GPU, penyimpanan, Windows (edisi, arsitektur, build), dan MAC tiap kartu jaringan fisik. Isi yang tidak diketahui tidak ditampilkan. Merek dan model aset yang masih kosong diisi dari pabrikan dan model; isian manual tidak pernah ditimpa.
- Kriteria penerimaan:
  - AC-15.1 Given laporan berisi pabrikan "Dell Inc.", model "OptiPlex 7090", prosesor 6 core 12 thread, dua keping RAM 8 GB (3200 dan 2666 MHz), dan SSD 500 GB, When detail aset dibuka, Then panel Spesifikasi menampilkan "Intel Core i5-10500 (6 core, 12 thread)", "16 GB (2 × 8 GB, 2666 MHz)", dan "500 GB SSD", dan panel Kondisi PC menampilkan "· 500 GB" di samping model disk.
  - AC-15.2 Given aset bermerek kosong dan bermodel "Manual", When laporan pertama berisi spesifikasi tiba, Then merek menjadi "Dell Inc.", model tetap "Manual", versi aset naik, dan audit `agent.isi_aset` mencatat `merek: [null, "Dell Inc."]`; laporan berikutnya tidak menambah audit.
  - AC-15.3 Given agent 1.0.0, When detail aset dibuka, Then panel Spesifikasi hanya berisi Windows dan pesan untuk memasang ulang agent dari halaman cabang.

### FR-16: Peran Viewer
- Peran: Superadmin (atur); Viewer
- Prioritas: Wajib
- Terkait: FR-02, FR-04, FR-07, FR-08, BR-04, BR-06, BR-22, EC-13
- Deskripsi: Akun yang hanya melihat: beranda, daftar dan detail aset, daftar dan detail aktivitas, ekspor Excel keduanya, dan ganti password sendiri. Cakupannya "Semua klien dan cabang" (owner, GM) atau klien dan/atau cabang tertentu. Memilih klien mencakup semua cabangnya, termasuk yang dibuat kemudian. Halaman klien dan cabang tertutup karena berisi kode pendaftaran agent. Server menolak semua alamat di luar daftar yang diizinkan, jadi halaman baru otomatis tertutup sampai sengaja dibuka.
- Kriteria penerimaan:
  - AC-16.1 Given Viewer "owner" bercakupan semua klien, When membuka daftar aset, Then aset semua klien tampil; perubahan cakupan oleh Superadmin berlaku di halaman berikutnya tanpa login ulang.
  - AC-16.2 Given Viewer dengan Klien A dan cabang Denpasar (Klien B), When membuka beranda, aset, aktivitas, dan ekspornya, Then hanya data semua cabang Klien A dan Denpasar yang terhitung; URL aset cabang Ubud (Klien B) menghasilkan 404.
  - AC-16.3 Given Viewer mana pun, When membuka atau mengirim ke alamat di luar daftar yang diizinkan (misalnya `/klien`, `/aset/baru`, `/backup`), Then ditolak 403.
  - AC-16.4 Given akun IT dengan "Sembunyikan IP address, MAC, dan hostname", When membuka detail aset, Then ketiganya tidak ada di halaman, sedangkan harga dan catatan tetap tampil.
  - AC-16.5 Given cakupan "Klien atau cabang tertentu" tanpa satu pun centang, When disimpan, Then ditolak dengan pesan "Centang minimal satu klien atau cabang, atau pilih Semua klien."

### FR-17: Agent untuk Linux, macOS, BSD, Windows lama, dan Android
- Peran: IT (memasang)
- Prioritas: Wajib
- Terkait: FR-05, FR-06, FR-12, FR-14, FR-15, BR-08, BR-20, EC-03, EC-25
- Deskripsi: Isi laporan dan aturan pendaftarannya sama dengan agent Windows; yang tidak bisa dibaca dikirim kosong. Linux, macOS, FreeBSD, OpenBSD, dan NetBSD memakai satu skrip `sh` (`agent-unix/pantauit-agent.sh`) yang dijaga systemd, launchd, atau cron, dengan perintah `install`, `uninstall`, `cek`, dan `jalankan`. Windows 7, 8, Server 2008 R2/2012, dan Windows 32-bit memakai satu file cmd (`agent-win7/pantauit-agent.cmd`) yang dijalankan Task Scheduler tiap menit sebagai SYSTEM. Android 6+ (HP, tablet, TV) memakai APK (`android-agent/`) yang melapor tiap 5 menit lewat alarm. Semuanya diunduh dari halaman cabang tanpa login.
- Kriteria penerimaan:
  - AC-17.1 Given Linux dengan `/` dan `/home` di disk berbeda, When detail aset dibuka, Then tiap tempat pasang tampil dengan sisa ruangnya; bind mount, NFS, dan USB tidak ikut.
  - AC-17.2 Given container (LXC) di server fisik yang juga dipasangi agent, When keduanya mendaftar, Then keduanya menjadi aset terpisah karena nomor seri mesin induk tidak dikirim dari dalam container.
  - AC-17.3 Given skrip dijalankan dengan `--server http://it.domainmu.com`, Then ditolak karena bukan HTTPS dan tidak ada yang dikirim.
  - AC-17.4 Given HP Android mendaftar dengan kode cabang, Then aset baru berjenis "hp" dibuat. Given aplikasi dihapus lalu dipasang dan didaftarkan lagi, Then tertaut ke aset yang sama lewat ANDROID_ID.
  - AC-17.5 Given laporan terakhir HP Android jam 10:00:00, When diperiksa jam 10:20:00, Then masih online; When jam 10:20:01, Then offline. Komputer tetap 5 menit (BR-01).
  - AC-17.6 Given pool ZFS terisi 95% tapi dataset utamanya hampir kosong, When agent melapor, Then sisa ruangnya 5%, bukan 100%.
  - AC-17.7 Given `install` dijalankan tanpa root, Then perintah yang sama diulang lewat `sudo` atau `doas`; Given keduanya tidak ada, Then berhenti dengan pesan dan tidak ada yang dikirim.
  - AC-17.8 Given Windows 7 dengan disk yang SMART-nya memprediksi kerusakan, When agent cmd melapor, Then kesehatannya "peringatan" dan aset masuk Perlu dicek.
  - AC-17.9 Given PC yang sudah memakai `pantauit-agent.exe`, When `pantauit-agent.cmd install` dijalankan, Then ditolak dengan pesan dan tidak ada yang dikirim.
  - AC-17.10 Given IT membuka halaman cabang di PC Windows 7 lewat Chrome, When halaman tampil, Then bagian Windows 7 terbuka dengan label "Cocok untuk perangkat ini" dan bagian lain tetap bisa dibuka. OS yang tidak dikenali membuka bagian Windows tanpa label. Halaman ini tetap wajib login.

### FR-18: Remote desktop lewat RustDesk
- Peran: Superadmin, IT
- Prioritas: Wajib
- Terkait: FR-04, FR-15, FR-16
- Deskripsi: Aset punya ID RustDesk opsional. Detail aset menampilkan tombol "Buka RustDesk" (`rustdesk://connection/new/<id>`) yang membuka RustDesk di komputer IT. Agent Windows 1.2.0+ dan agent Linux/macOS membaca ID itu maks 1 kali per 60 menit dan mengisi yang masih kosong; isian manual tidak ditimpa. Arunika Netra tidak menyimpan password RustDesk dan tidak meneruskan layar atau kendali, jadi server yang dibobol tidak membuka komputer klien.
- Kriteria penerimaan:
  - AC-18.1 Given ID diketik "123 456 789", When disimpan, Then tersimpan "123456789" dan tombolnya tampil di detail aset.
  - AC-18.2 Given ID "123/45", When disimpan, Then ditolak dengan pesan di kolom itu.
  - AC-18.3 Given Viewer mana pun, When detail aset dibuka, Then ID dan tombolnya tidak ada di HTML.

### FR-19: Penjaga cabang
- Peran: Superadmin, IT (mengatur); sistem (mengecek)
- Prioritas: Wajib
- Terkait: FR-04, FR-06, FR-12, FR-17, BR-01, BR-02, BR-22, BR-23, EC-31, EC-32, EC-33
- Deskripsi: Printer, CCTV, router, dan alat lain tidak bisa dipasangi agent, jadi satu komputer ber-agent di cabang itu mengeceknya lewat ping. IT mengisi alamat IP di aset printer/router/CCTV/lainnya, dan mencentang "Penjaga cabang" di aset PC/laptop/server. Server membalas laporan penjaga dengan alamat yang harus dicek (`{cek: ["192.168.1.50"]}`); sebelum laporan berikutnya agent mem-ping semuanya dan mengirim hasilnya di laporan itu (`cek: {hidup[], mati[]}`). Status, jadwal, riwayat, dan beranda memakai aturan yang sama dengan aset ber-agent. Aset yang punya agent aktif tidak dicek, karena sudah melapor sendiri. Android tidak bisa jadi penjaga. Alamat IP belum ikut impor dan ekspor Excel. Penjaga yang sama mengukur internet cabang (FR-26) dan mencari perangkat di jaringannya (FR-27).
- Kriteria penerimaan:
  - AC-19.1 Given printer dan CCTV beralamat IP di Medan dan penjaganya online, When printer menjawab ping dan CCTV tidak, Then printer Online di cek pertama, dan CCTV mati setelah 3 cek berturut-turut gagal (sekitar 3 menit): merah di dalam jadwal efektif, abu-abu di luar jadwal.
  - AC-19.2 Given printer dengan IP yang sama di Medan dan Binjai, When penjaga Medan melapor, Then hanya aset Medan yang berubah. Laporan dari agent yang bukan penjaga tidak mengubah aset lain dan tidak dibalas dengan alamat.
  - AC-19.3 Given alamat IP "8.8.8.8" atau "192.168.1.256", When aset disimpan, Then ditolak dengan pesan di kolom itu.
  - AC-19.4 Given penjaga mati lebih dari 5 menit, When daftar aset dibuka, Then perangkat yang dijaganya "Tidak dipantau", bukan Bermasalah, dan detailnya menyebut penjaganya tidak melapor. When penjaga kembali dan cek pertamanya gagal semua, Then belum ada yang ditandai mati.
  - AC-19.5 Given PC-01 penjaga Medan, When IT mencentang Penjaga cabang di PC-02 Medan, Then PC-02 menggantikan PC-01 dan kedua perubahan tercatat di audit.
  - AC-19.6 Given server mengirim alamat internet, loopback, atau 169.254.x.x, Then agent tidak mengeceknya.
  - AC-19.7 Given IT yang tidak boleh melihat data jaringan, When membuka dan menyimpan form printer, Then alamat IP tidak ada di HTML dan tidak terhapus.

### FR-21: Komponen, sparepart, dan riwayat perubahan aset
- Peran: sistem (dari laporan agent); Superadmin, IT (catat); Viewer (lihat di detail aset)
- Prioritas: Wajib
- Terkait: FR-04, FR-06, FR-09, FR-15, BR-05, BR-11, BR-20, BR-22, BR-25, BR-26, EC-12, EC-25, EC-36
- Deskripsi: RAM, disk, VGA, prosesor, motherboard, dan power supply dicatat sebagai barang, jadi yang sudah bukan bagian dari sebuah PC tetap diketahui asalnya, kapan dilepas, dan ke mana perginya. Yang terbaca agent tercatat sendiri. Power supply, casing, dan komponen perangkat tanpa agent ditambah manual di detail aset. Panel "Komponen" di detail aset berisi yang terpasang dan yang pernah terpasang. Menu Sparepart berisi semua yang sudah dilepas, dengan pencarian (nama, nomor seri, aset asal) dan filter (klien, cabang, jenis, keadaan); tanpa filter keadaan, yang tampil hanya yang belum dicatat dan yang disimpan. Panel "Riwayat perubahan" di detail aset berisi 20 perubahan terakhir pada nama, alias, jenis, status, cabang, pemakai, merek, model, dan nomor seri: siapa, kapan, isi lama, dan isi baru. Sumbernya log audit, jadi paling lama 365 hari.
- Kriteria penerimaan:
  - AC-21.1 Given PC yang komponennya belum tercatat, When laporan pertama tiba, Then semua isinya tercatat tanpa tanggal pasang, dan tidak ada yang dianggap baru dipasang.
  - AC-21.2 Given PC berisi satu keping RAM 8 GB, When keping kedua dipasang, Then keping itu tercatat "Dipasang 25 Des 2026" dan audit `agent.komponen` mencatatnya.
  - AC-21.3 Given RAM 8 GB diganti 16 GB, When agent melapor, Then yang 16 GB tercatat dipasang, dan yang 8 GB masuk Sparepart sebagai "Belum dicatat" serta dihitung di beranda.
  - AC-21.4 Given komponen yang dilepas dan belum dicatat, When terbaca lagi di PC yang sama dalam 24 jam, Then dianggap tidak pernah dilepas; When lebih dari 24 jam, Then pelepasannya tetap jadi riwayat.
  - AC-21.5 Given disk dilepas dari PC-01, When nomor serinya terbaca di PC-02 milik klien yang sama, Then catatannya di PC-01 menjadi "Dipasang di PC-02" tanpa diisi siapa pun. PC milik klien lain tidak dihubungkan, supaya namanya tidak bocor.
  - AC-21.6 Given laporan yang daftar RAM atau disknya kosong, atau tanpa `spek`, Then tidak ada yang dianggap dilepas.
  - AC-21.7 Given disk USB dicolok lalu dicabut, Then tidak pernah tercatat sebagai komponen.
  - AC-21.8 Given power supply yang dicatat manual di PC-01, When IT memilih "Dipasang di aset lain" PC-02, Then power supply itu tercatat terpasang di PC-02; aset klien lain ditolak.
  - AC-21.9 Given RAM yang terpasang dan terbaca agent, When IT mengubahnya, Then hanya catatannya yang berubah.
  - AC-21.10 Given Viewer, When membuka detail aset, Then komponen tampil tanpa catatannya; When membuka `/sparepart` atau form komponen, Then ditolak 403.
  - AC-21.11 Given IT "sari" mengganti pemakai dari Budi ke Rina dan mengubah harga beli, When detail aset dibuka, Then Riwayat perubahan menyebut sari, waktunya, Budi, dan Rina. Harga beli, catatan, alamat IP, dan ID RustDesk tidak tampil di sana untuk siapa pun (BR-22).

### FR-22: Windows yang tidak didukung lagi
- Peran: sistem; Superadmin, IT, Viewer (lihat)
- Prioritas: Wajib
- Terkait: FR-04, FR-07, FR-15
- Deskripsi: Dari nama dan versi Windows di laporan agent, Arunika Netra menunjukkan sampai kapan Microsoft memberi update keamanan. Tanggalnya tampil di detail aset, yang sudah lewat dihitung di beranda dan bisa difilter di daftar aset, dan ekspor Excel berisi kolom `sistem_operasi`. Tabel tanggalnya ada di kode, diambil dari halaman Microsoft Lifecycle, dan ditambah lewat rilis saat Microsoft mengeluarkan versi baru; versi yang belum ada di tabel tidak ditandai. Perpanjangan berbayar (ESU) tidak bisa dibaca agent, jadi PC yang ikut ESU tetap ditandai.
- Kriteria penerimaan:
  - AC-22.1 Given PC Windows 10 Pro 22H2 (habis 14 Okt 2025), PC Windows 11 Pro 25H2 (sampai 12 Okt 2027), dan server Ubuntu, When beranda dibuka 25 Des 2026, Then "Windows tidak didukung" berisi 1, dan menekannya membuka daftar berisi PC Windows 10 itu saja.

### FR-23: Jadwal cabang dan hari libur
- Peran: Superadmin (jadwal cabang); Superadmin, IT (hari libur)
- Prioritas: Wajib
- Terkait: FR-03, FR-04, FR-05, FR-13, FR-24, BR-02, BR-03, BR-19, BR-27, EC-38
- Deskripsi: Jadwal pantau cukup diisi sekali di form cabang. Tiap aset memilih "Ikuti jadwal cabang", "Jadwal sendiri", atau "Tanpa jadwal". Aset baru, termasuk dari agent dan impor, mengikuti jadwal cabang, kecuali HP dan perangkat Android karena biasa dimatikan kapan saja. Saat update dari versi sebelum 1.12.0, aset tanpa jadwal selain HP juga jadi mengikuti jadwal cabang; tidak ada yang berubah sampai jadwal cabang diisi. Menu Hari libur berisi nama, tanggal mulai, tanggal selesai, dan cakupan: semua klien, satu klien, atau satu cabang. Selama libur, perangkat yang mati tampil "Tidak melapor", bukan "Bermasalah", dan tidak dikabarkan ke Telegram. Libur tidak diubah, tapi dihapus lalu ditambah lagi; yang sudah lewat hanya ada di log audit.
- Kriteria penerimaan:
  - AC-23.1 Given jadwal cabang Medan sedang berlaku dan tiga PC di sana mati: satu mengikuti jadwal cabang, satu berjadwal sendiri yang sedang tidak berlaku, satu tanpa jadwal, When daftar aset dibuka, Then hanya PC pertama yang Bermasalah.
  - AC-23.2 Given 40 aset mengikuti jadwal cabang, When jadwal cabang diubah, Then semuanya langsung memakai jadwal baru tanpa diubah satu per satu.
  - AC-23.3 Given hari ini libur untuk cabang Medan, When daftar aset dibuka, Then tidak ada aset Medan yang Bermasalah dan detail asetnya menyebut nama liburnya; cabang lain tidak berubah.

### FR-24: Notifikasi Telegram
- Peran: sistem (mengirim); pengelola server (menyalakan lewat `.env`)
- Prioritas: Wajib
- Terkait: FR-07, FR-10, FR-21, FR-23, FR-25, BR-02, BR-14, BR-21, EC-01, EC-02, EC-37, EC-39
- Deskripsi: Jika `TELEGRAM_TOKEN` dan `TELEGRAM_CHAT_ID` diisi, server mengirim kabar ke satu grup atau chat saat ada masalah baru dan saat masalahnya selesai: perangkat Bermasalah, satu cabang mati bersamaan, alasan Perlu dicek yang baru, komponen yang tidak terbaca lagi, laporan orang cabang lewat link, internet cabang yang putus atau lambat (AC-26.5, AC-26.6), dan backup otomatis yang gagal. Diperiksa setiap 60 detik, dan satu pesan berisi semua kabar baru, dikelompokkan per cabang. Yang sudah dikabarkan disimpan di database, jadi tidak terkirim dua kali walau server dinyalakan ulang. Aset berstatus rusak, di luar jadwal, atau sedang libur tidak dikabarkan mati. Isi pesan: nama klien, cabang, dan aset beserta aliasnya, tanpa IP address dan pemakai; untuk laporan orang cabang juga nama pelapor, perangkat, masalahnya, dan alamat tiketnya. Dikirim lewat `curl.exe` bawaan Windows; tokennya lewat stdin, jadi tidak tampil di daftar proses.
- Kriteria penerimaan:
  - AC-24.1 Given KASIR-2 terakhir melapor 10:05 di dalam jadwalnya, When 7 menit berlalu, Then terkirim satu kabar "KASIR-2 tidak melapor sejak 10:05"; When online lagi, Then satu kabar lagi.
  - AC-24.2 Given semua perangkat cabang Medan berhenti melapor bersamaan, Then terkirim satu kabar untuk cabang itu, dan satu lagi saat pulih; perangkat yang 15 menit kemudian masih mati dikabarkan sendiri.
  - AC-24.3 Given pengiriman gagal, When menit berikutnya, Then dicoba lagi dan kabarnya tidak hilang.
  - AC-24.4 Given "Drive C: sisa 9%" sudah dikabarkan, When turun ke 8%, Then tidak dikabarkan lagi; begitu juga jika hilang lalu muncul lagi dalam 24 jam.
  - AC-24.5 Given komponen tidak terbaca lagi selama 90 menit dan belum dicatat ke mana, Then dikabarkan sekali.
  - AC-24.6 Given orang cabang melapor lewat link, Then dikabarkan sekali beserta alamat tiketnya; tiket yang dicatat IT sendiri tidak dikabarkan.

### FR-25: Tiket
- Peran: Superadmin, IT; pelapor (tanpa login)
- Prioritas: Wajib
- Terkait: FR-03, FR-07, FR-08, FR-24, BR-04, BR-05, BR-28, BR-29, EC-12, EC-13, EC-40
- Deskripsi: Tiket = masalah yang belum beres. IT mencatatnya dari WA atau telepon (cabang, aset jika tahu, pelapor, masalah), atau orang cabang mengirimnya sendiri lewat link laporan cabangnya: nama, perangkat jika tahu, dan masalahnya. Status: Baru, Dikerjakan, Selesai, Batal. Daftar menampilkan yang belum selesai, dengan yang baru dan paling lama menunggu di atas; bisa difilter per status, klien, cabang, dan aset, dan diekspor ke Excel beserta lama penanganannya. Panel "Paling sering dilaporkan" menghitung aset yang dilaporkan lebih dari sekali dalam 90 hari terakhir, tanpa yang batal. Tiket yang belum selesai juga tampil di detail aset dan halaman cabang, dan jumlahnya di dashboard. Setiap tiket punya halaman status sendiri untuk pelapor, tanpa login. Isi laporan tidak bisa diubah; yang salah dibatalkan atau dihapus Superadmin.
- Kriteria penerimaan:
  - AC-25.1 Given aset PRN-KASIR di cabang Medan, When IT mencatat tiket dari detail asetnya, Then tiket berstatus Baru di cabang Medan; pelapor kosong atau masalah kurang dari 5 karakter ditolak.
  - AC-25.2 Given kode yang salah, kode pendaftaran agent, link yang sudah diganti atau dimatikan, atau cabang nonaktif, When `/lapor/KODE` dibuka, Then 404 "Link tidak berlaku" tanpa nama klien atau cabang.
  - AC-25.3 Given link laporan cabang Medan, When Rina mengirim "Kertas nyangkut", Then tiket Baru tercatat dan Rina dialihkan ke halaman statusnya; isian yang ditolak tidak hilang dari form.
  - AC-25.4 Given IT menyimpan tiket sebagai Dikerjakan dengan keterangan "Menunggu roller", Then halaman pelapor menampilkan status dan keterangan itu, tanpa nama teknisi dan nama aset.
  - AC-25.5 Given tiket untuk PRN-KASIR, When ditutup sebagai Selesai dengan keterangan "Ganti roller", Then tepat satu aktivitas tercatat di aset itu atas nama yang menutup; tanpa keterangan ditolak, dan tiketnya tidak berubah.
  - AC-25.6 Given tiket Selesai, When dibuka lagi, Then statusnya Dikerjakan, aktivitas lamanya tetap, dan menutupnya lagi mencatat aktivitas baru. Batal wajib beralasan dan tidak mencatat aktivitas.
  - AC-25.7 Given tiket Baru umur 1 dan 2 hari serta satu Dikerjakan, When daftar dibuka, Then urutannya Baru 2 hari, Baru 1 hari, lalu Dikerjakan.
  - AC-25.8 Given tiket dilaporkan 09:00 dan ditutup 12:30, When diekspor, Then kolom Lama berisi angka 3,5 jam dan waktunya dalam zona cabang.
  - AC-25.9 Given tiket dicatat, diubah, atau dihapus, Then audit mencatatnya; laporan dari link tampil sebagai "Link laporan", dan kode link tidak pernah tercatat.

### FR-26: Internet cabang
- Peran: sistem (mengukur); Superadmin, IT (lihat); Viewer hanya tandanya di beranda
- Prioritas: Wajib
- Terkait: FR-07, FR-19, FR-23, FR-24, BR-04, BR-23, BR-30, EC-01, EC-06, EC-41, EC-42, EC-43
- Deskripsi: Penjaga cabang (FR-19) mengukur dua hal di setiap laporan, sekitar tiap menit: koneksi ke router cabangnya, dan ke dua server DNS umum di internet (8.8.8.8 dan 1.0.0.1), masing-masing 5 ping. Dari situ halaman cabang menampilkan keadaan sekarang (Lancar, Lambat, atau tidak diketahui), perkiraan sebabnya (router dan jaringan cabang, atau ISP), grafik waktu tanggap 24 jam terakhir, dan daftar gangguan beserta durasinya. Ringkasan 30 hari menghitung berapa kali dan berapa lama putus dan lambat, dipisah menurut router-nya menyala atau tidak, supaya bisa dipakai untuk komplain ke ISP. Selama putus tidak ada laporan yang bisa dikirim, jadi agent mengingat putusnya dan mengirimnya setelah tersambung lagi. Yang diukur waktu tanggap dan paket yang hilang, bukan kecepatan Mbps. Beranda menyebut cabang yang internetnya sedang lambat; cabang yang putus sudah tampil karena semua perangkatnya berhenti melapor.
- Kriteria penerimaan:
  - AC-26.1 Given penjaga online, When dua server di internet dan server Arunika Netra sama-sama tidak terjangkau, Then putus dihitung sejak ukuran pertama yang gagal, dengan keadaan router saat itu. When hanya server Arunika Netra yang mati, Then tidak dihitung putus.
  - AC-26.2 Given internet sedang putus, When PC penjaga atau agent-nya dinyalakan ulang, Then waktu mulai putusnya tidak hilang.
  - AC-26.3 Given laporan setelah tersambung lagi, When diterima server, Then satu gangguan tercatat dengan waktu server dan paling awal sejak laporan terakhir; laporan yang terkirim dua kali tidak mencatat dua gangguan.
  - AC-26.4 Given internet lancar, When 5 ukuran berturut-turut buruk (BR-30), Then tercatat lambat sejak ukuran buruk yang pertama; kembali lancar juga setelah 5 ukuran. Penjaga yang berhenti melapor menutup catatan lambat di ukuran terakhirnya.
  - AC-26.5 Given internet putus 5 menit atau lebih di dalam jadwal cabang, When tersambung lagi, Then dikabarkan sekali ke Telegram beserta durasi dan perkiraan sebabnya. Di luar jadwal atau saat libur tidak dikabarkan; cabang tanpa jadwal selalu dikabarkan.
  - AC-26.6 Given internet lambat selama 15 menit, Then dikabarkan sekali; "lancar lagi" dikabarkan setelah 30 menit lancar.

### FR-27: Cari perangkat otomatis
- Peran: Superadmin, IT yang boleh melihat data jaringan (BR-22); sistem (mencari)
- Prioritas: Wajib
- Terkait: FR-04, FR-10, FR-19, BR-04, BR-22, BR-23, BR-31, EC-12, EC-32, EC-44, EC-45
- Deskripsi: Penjaga cabang mencari semua perangkat di jaringannya sendiri: alamat IP, MAC, port yang terbuka, dan judul halaman web-nya. Halaman "Perangkat di jaringan" menampilkan yang belum tercatat, dengan tebakan jenis (router, printer, CCTV) dan tombol "Jadikan aset" yang mengisi form-nya, lalu yang sudah jadi aset. Pemakai memilih sendiri mana yang dicatat; tidak ada aset yang dibuat otomatis. Alamat yang ditemukan juga jadi pilihan di kolom Alamat IP form aset. MAC printer, CCTV, dan router dipelajari dari pencarian, dan dipakai untuk menemukan lagi alamatnya saat berubah (BR-31).
- Kriteria penerimaan:
  - AC-27.1 Given penjaga online, Then diminta mencari jika belum pernah, jika hasil terakhir lebih dari 24 jam, jika lebih dari 1 jam selama ada perangkat ber-MAC yang tidak menjawab, atau jika "Cari sekarang" ditekan; selain itu tidak.
  - AC-27.2 Given printer beralamat 192.168.1.50 tanpa MAC, When pencarian menemukan perangkat di alamat itu, Then MAC-nya tersimpan di aset itu, kecuali port-nya jelas milik jenis lain.
  - AC-27.3 Given printer ber-MAC yang alamatnya pindah ke 192.168.1.77, When pencarian berikutnya, Then alamat asetnya ikut berubah dan tercatat di audit sebagai "Alamat IP pindah". MAC yang tampil di beberapa alamat tidak diikuti.
  - AC-27.4 Given perangkat hasil pencarian, Then yang IP atau MAC-nya sama dengan aset di cabang itu tampil sebagai sudah tercatat, dan yang lain bisa dijadikan aset dengan nama, jenis, cabang, dan alamat yang sudah terisi.
  - AC-27.5 Given IT yang tidak boleh melihat data jaringan, atau Viewer, When membuka halamannya, Then ditolak 403, tautannya tidak tampil, dan alamat hasil pencarian tidak ada di form aset. Cabang di luar aksesnya 404.
  - AC-27.6 Given penjaga di jaringan /29, When Windows menjawab alamat broadcast-nya dengan MAC PC itu sendiri, Then alamat itu tidak masuk hasil pencarian.
  - AC-27.7 Given penjaga di 192.168.200.x dan 15 PC cabang itu di 192.168.0.x, When halamannya dibuka, Then jaringan 192.168.0.x disebut beserta jumlah asetnya, dengan saran memindahkan penjaga ke sana. Jaringan yang hanya berisi satu alamat tidak disebut.

## 7. Aturan Bisnis
| ID | Aturan | Contoh |
|---|---|---|
| BR-01 | Agent "online" jika laporan terakhir ≤ 5 menit lalu (`BATAS_TIDAK_MELAPOR_MENIT=5`). Android ditambah 15 menit karena hanya melapor tiap 5 menit dan bisa ditunda mode hemat baterai (FR-17). Pemeriksaan berjalan setiap 60 detik. | Lapor 10:00, cek 10:05:30 → offline |
| BR-02 | Status pantau yang tampil: **Online** (hijau) = agent aktif dan status "online". **Bermasalah** (merah) = agent aktif, status "offline", dan sekarang di dalam jadwal efektif. **Tidak melapor** (abu-abu) = agent aktif, status "offline", dan di luar jadwal efektif atau tanpa jadwal. **Tidak dipantau** = tidak ada agent aktif. Untuk aset yang dicek penjaga cabang (FR-19), hasil cek menggantikan status agent: menjawab = "online", tidak menjawab = "offline", tidak ada hasil cek yang masih baru = Tidak dipantau (BR-23). | Lihat AC-07.1–07.5 |
| BR-03 | Jadwal pantau: hari (Sen–Min) + jam mulai + jam selesai, dalam zona waktu cabang. Aset memakai jadwalnya sendiri, atau jadwal cabangnya jika mengikuti cabang (FR-23). Jadwal dimulai pada hari yang dicentang. Jam selesai < jam mulai berarti lewat tengah malam. Jam mulai = jam selesai ditolak. Jadwal efektif = [jam mulai + 15 menit, jam selesai), dan tidak berlaku selama hari libur (BR-27). | Senin 06:00–02:00 berlaku sampai Selasa 02:00 |
| BR-04 | Superadmin dan IT mengakses semua klien. Viewer mengakses semua klien, atau hanya klien dan cabang yang dipilih. Data di luar itu → 404. | Viewer dibatasi Klien A → aset Klien B = 404 |
| BR-05 | Hapus aset permanen hanya oleh Superadmin dan hanya untuk aset tanpa aktivitas dan tanpa tiket (FR-25) yang tidak menjadi asal sparepart (FR-21). Selain itu, aset dipensiunkan. | Aset dengan 2 aktivitas → ditolak |
| BR-06 | Aktivitas bisa diubah oleh pembuatnya atau Superadmin; hanya Superadmin yang bisa menghapus. Viewer tidak bisa mengubah, walau dulu ia IT yang mencatatnya. | Doni ubah aktivitas Sari → 403 |
| BR-07 | Pengguna, klien, dan cabang tidak bisa dihapus, hanya dinonaktifkan. Minimal 1 Superadmin aktif. | |
| BR-08 | Saat agent mendaftar: jika nomor seri tidak termasuk "nomor seri sampah" (EC-03) dan cocok dengan aset di klien yang sama → tautkan ke aset itu. Jika nomor seri kosong atau sampah dan `token_lama` milik aset di klien yang sama → tautkan ke aset itu. Selain itu → buat aset baru (nama = hostname, jenis "pc" atau "hp" untuk Android, cabang dari kode, mengikuti jadwal cabang kecuali Android, `perlu_dilengkapi` = 1). | Lihat AC-05.1, AC-05.2, AC-05.5 |
| BR-09 | Satu aset maksimal punya 1 agent aktif. Pendaftaran ulang mencabut token lama. | |
| BR-10 | Nomor seri unik per klien jika diisi; disimpan huruf besar tanpa spasi di awal/akhir. | "5cg1234xyz " = "5CG1234XYZ" |
| BR-11 | Retensi: riwayat status 90 hari, log audit 365 hari, percobaan login/daftar 1 hari, backup otomatis 14 terbaru, backup sebelum-restore 5 terbaru. Pembersihan berjalan setiap hari setelah backup otomatis. | |
| BR-12 | Unduh backup dan restore hanya oleh Superadmin. Restore selalu didahului backup data saat ini. | |
| BR-13 | Login dikunci 15 menit setelah 5 kali gagal dalam 15 menit untuk username yang sama. | |
| BR-14 | Selama 10 menit pertama setelah server menyala, tidak ada agent yang ditandai offline. | Lihat AC-06.4 |
| BR-15 | Aset yang dipensiunkan otomatis mencabut token agent aktifnya. | |
| BR-16 | Aset hanya bisa dipindah ke cabang lain di klien yang sama. | |
| BR-17 | Pendaftaran agent dibatasi 10 percobaan gagal per IP per jam. | |
| BR-18 | Harga beli: bilangan bulat Rupiah 0–10.000.000.000, boleh kosong. Input boleh memakai "Rp", spasi, titik pemisah ribuan, dan akhiran ",00" atau ",0"; selain itu ditolak. | "Rp 7.250.000,00" → 7250000; "1.250,50" → ditolak |
| BR-19 | Import CSV: semua baris tersimpan atau tidak sama sekali. Maksimal 2.000 baris dan 2 MB per file. Hanya menambah aset baru, tidak mengubah aset yang sudah ada. Klien dan cabang dicocokkan berdasarkan nama (huruf besar/kecil dan spasi di ujung diabaikan) dan harus aktif. Jadwal pantau tidak ikut diimpor: aset impor mengikuti jadwal cabangnya, kecuali HP. Error ditampilkan per baris, maksimal 100 error pertama. | Lihat AC-13.1–13.8 |
| BR-20 | Isi kondisi PC: `cpu_persen` = rata-rata sejak laporan sebelumnya (0–100). `ram_persen` = terpakai ÷ total (0–100). `drive[]` = drive lokal tetap saja (bukan USB, jaringan, atau CD), maks 26 item `{huruf, total_gb, sisa_persen}`; `huruf` = "C" di Windows, tempat pasang seperti "/home" di OS lain (1–100 karakter). `disk[]` = disk fisik, maks 16 item `{model, jenis: ssd/hdd/lain, kesehatan: sehat/peringatan/rusak/tidak_diketahui, suhu_c, aus_persen}`; `suhu_c` dan `aus_persen` boleh kosong. Kesehatan disk dari penilaian Windows sendiri, dibaca agent maks 1 kali per 60 menit. `disk[].total_gb` = kapasitas disk dalam GB desimal (seperti di label disk), boleh kosong. `disk[].nomor_seri` boleh kosong, dan selalu kosong untuk disk USB (FR-21). `spek` (boleh tidak ada) = `{pabrikan, model, motherboard, bios, cpu, cpu_core, cpu_thread, ram[] maks 16 {kapasitas_mb, kecepatan_mhz, nama, nomor_seri}, gpu[] maks 4, os_build, nic[] maks 8 {nama, mac}, rustdesk}`; `rustdesk` = 6–32 huruf, angka, strip, atau garis bawah; setiap teks 1–100 karakter dan setiap isi boleh kosong. Hanya nilai terakhir yang disimpan. | Lihat AC-14.1–14.3, AC-15.1 |
| BR-21 | Aset "Perlu dicek" (kuning) jika punya agent aktif dan laporan terakhirnya memenuhi salah satu: kesehatan disk peringatan atau rusak; sisa drive < `BATAS_DISK_SISA_PERSEN` (10); suhu disk ≥ `BATAS_SUHU_DISK_C` (60); keausan SSD ≥ `BATAS_AUS_SSD_PERSEN` (90). CPU dan RAM tidak memicu. Tidak bergantung pada status pantau: aset bisa Bermasalah dan Perlu dicek sekaligus. | Drive D: sisa 9% → Perlu dicek |
| BR-22 | Data sensitif disaring di server, bukan hanya disembunyikan di tampilan. IP lokal, IP publik, alamat IP aset (FR-19), MAC, dan hostname: Superadmin selalu melihat; IT melihat kecuali disembunyikan; Viewer tidak melihat kecuali diizinkan. Harga beli: Viewer tidak melihat kecuali diizinkan. Catatan aset: Viewer tidak pernah melihat, karena teks bebas bisa berisi password. Kolom yang tidak boleh dilihat tidak ada di Excel. | Nama aset yang sama dengan hostname tetap tampil |
| BR-23 | Penjaga cabang: maksimal 1 per cabang, dan hanya mengecek alamat aset di cabangnya sendiri, maksimal 100 alamat. Alamatnya harus IPv4 jaringan lokal (10.x.x.x, 172.16–31.x.x, 192.168.x.x); diperiksa server saat disimpan dan diperiksa lagi oleh agent, jadi server yang dibobol tidak bisa menyuruh agent menghubungi internet. Selain itu server hanya bisa meminta penjaga mencari perangkat (FR-27), dan isinya ditentukan agent, bukan server: hanya 254 alamat di sekitar PC itu sendiri, hanya port 80, 515, 554, 631, 8291, 9100, 34567, dan 37777, paling sering tiap 2 menit. Tidak ada yang dikirim ke port itu selain permintaan halaman web di port 80, karena printer mencetak apa pun yang masuk ke 9100. Port berbagi file Windows tidak dicoba. Agent tidak menerima perintah lain. Mati = 3 cek berturut-turut tidak dijawab; jeda lebih dari 5 menit (`BATAS_TIDAK_MELAPOR_MENIT`) mengulang hitungan. Hasil cek berlaku 5 menit, setelah itu dianggap tidak diketahui. | Penjaga mati → printernya Tidak dipantau, bukan merah |
| BR-25 | Komponen dari agent (motherboard, prosesor, RAM, disk, VGA) mengikuti laporan: yang baru terbaca = dipasang, yang tidak terbaca lagi = dilepas, asalkan komponen sejenis masih terbaca di laporan itu. Dicocokkan lewat nomor seri; jika salah satunya tidak punya, lewat kapasitas dan nama. Nomor seri bawaan pabrik ("00000000") dan yang kembar di satu PC dianggap kosong. Tidak dicatat: grafis bawaan prosesor, disk tanpa nomor seri, mesin virtual, dan Android. | Lihat AC-21.1–21.7 |
| BR-26 | Keadaan komponen yang dilepas: belum dicatat, disimpan, dipasang di aset lain (klien yang sama), rusak, dibuang atau dijual, atau hilang. Jika dipasang di aset lain, komponennya langsung tercatat di aset itu, kecuali yang terbaca agent (RAM, disk, dan seterusnya) di PC ber-agent: itu menunggu laporan agent-nya. Hanya Superadmin yang bisa menghapus catatan komponen. | Lihat AC-21.8 |
| BR-27 | Selama hari libur, jadwal pantau aset di cabang itu tidak berlaku. Yang dihitung adalah hari jadwalnya dimulai, dalam zona waktu cabang. | Libur 25 Des, jadwal 18:00–02:00: yang mulai 24 Des tetap dipantau sampai 25 Des 02:00, yang mulai 25 Des tidak |
| BR-28 | Menutup tiket sebagai Selesai mencatat satu aktivitas di transaction yang sama: aset atau cabang tiketnya, jenis dan tanggal yang dipilih, dan keterangannya, atas nama yang menutup. Batal tidak mencatat apa pun. Tiket yang sudah ditutup hanya bisa dibuka lagi. Dikerjakan tanpa memilih teknisi = atas nama yang menyimpan. | Lihat AC-25.5, AC-25.6 |
| BR-29 | Link laporan cabang memakai kode acak 12 karakter yang terpisah dari kode pendaftaran agent. Hanya Superadmin yang membuat, mengganti, atau mematikannya; kode lama langsung tidak berlaku. Link tidak berlaku selama cabang atau kliennya nonaktif. Maksimal 10 laporan per cabang per jam lewat link. Halaman tanpa login tidak menampilkan daftar aset, nama teknisi, atau tiket lain, dan tidak diindeks mesin pencari. | Laporan ke-11 dalam sejam → ditolak, isiannya tetap ada |
| BR-30 | Satu ukuran internet "buruk" jika waktu tanggapnya > `BATAS_INTERNET_MS` (150) atau paket yang hilang ≥ `BATAS_INTERNET_HILANG_PERSEN` (10). Lambat = 5 ukuran buruk berturut-turut, sekitar 5 menit. Batas yang sama dipakai untuk koneksi ke router: jika itu juga buruk, masalahnya di jaringan cabang, bukan ISP. | 1 ukuran buruk saat mengunduh file besar → tetap Lancar |
| BR-31 | Perangkat dikenali lewat MAC. MAC yang sama di satu alamat lain = perangkatnya pindah, dan alamat asetnya ikut diubah. MAC yang tampil di lebih dari satu alamat, atau sudah dipakai aset lain di klien itu, tidak dipelajari dan tidak diikuti. Mengubah alamat IP atau cabang lewat form mengosongkan MAC-nya. | Printer .50 pindah ke .77 → asetnya ikut .77 |

## 8. Struktur Data
Konvensi SQLite:
- Semua tabel memakai `STRICT` (SQLite menolak tipe data yang salah).
- Setiap koneksi menyalakan `PRAGMA foreign_keys = ON`, `journal_mode = WAL`, `busy_timeout = 5000`.
- Waktu: TEXT format `YYYY-MM-DDTHH:MM:SSZ` dalam UTC. Karena formatnya tetap, waktu bisa dibandingkan dan diurutkan sebagai teks.
- Tanggal tanpa jam (tanggal beli, garansi, tanggal kerja): TEXT `YYYY-MM-DD`, tanggal lokal.
- Boolean: INTEGER 0/1 dengan `CHECK`.
- Uang: INTEGER Rupiah (bilangan bulat). Tidak memakai REAL atau DECIMAL, karena SQLite tidak punya tipe desimal yang pasti dan angka berkoma bisa tersimpan sebagai float.

### Tabel: pengguna
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| username | TEXT | Ya | unik (`COLLATE NOCASE`), 3–30 karakter: huruf kecil, angka, titik, garis bawah |
| nama | TEXT | Ya | 1–100 karakter |
| password_hash | TEXT | Ya | argon2id |
| peran | TEXT | Ya | `superadmin` / `it`; Viewer disimpan sebagai `it` dengan `viewer` terisi |
| viewer | TEXT | Tidak | kosong = bukan Viewer; `semua` / `terbatas` (BR-04) |
| lihat_jaringan | INTEGER | Ya | 0/1, default 1 (BR-22) |
| lihat_harga | INTEGER | Ya | 0/1, default 1 (BR-22) |
| aktif | INTEGER | Ya | 0/1, default 1 |
| created_at | TEXT (UTC) | Ya | otomatis |
| updated_at | TEXT (UTC) | Ya | otomatis |

### Tabel: pengguna_klien
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| pengguna_id | INTEGER FK pengguna | Ya | PK gabungan dengan klien_id; hanya untuk Viewer `terbatas` |
| klien_id | INTEGER FK klien | Ya | |

Sisa baris milik akun IT dari versi server sebelum 1.6.0 diabaikan.

### Tabel: pengguna_cabang
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| pengguna_id | INTEGER FK pengguna | Ya | PK gabungan dengan cabang_id; hanya untuk Viewer `terbatas` |
| cabang_id | INTEGER FK cabang | Ya | cabang yang kliennya sudah dipilih tidak dicatat |

### Tabel: sesi
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id_hash | TEXT PK | Ya | SHA-256 dari token sesi di cookie |
| pengguna_id | INTEGER FK pengguna | Ya | `ON DELETE CASCADE` |
| csrf_token | TEXT | Ya | acak per sesi |
| ip | TEXT | Tidak | |
| dibuat_at | TEXT (UTC) | Ya | |
| terakhir_aktif_at | TEXT (UTC) | Ya | sesi berakhir jika > 8 jam lalu |

### Tabel: percobaan_akses
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| jenis | TEXT | Ya | `login` / `daftar_agent` |
| kunci | TEXT | Ya | username untuk login; `-` untuk daftar agent |
| ip | TEXT | Ya | |
| berhasil | INTEGER | Ya | 0/1 |
| waktu | TEXT (UTC) | Ya | index (jenis, kunci, waktu) dan (jenis, ip, waktu) |

### Tabel: klien
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| nama | TEXT | Ya | unik `NOCASE`, 1–100 karakter |
| catatan | TEXT | Tidak | maks 1.000 karakter |
| aktif | INTEGER | Ya | 0/1, default 1 |
| created_at, updated_at | TEXT (UTC) | Ya | otomatis |

### Tabel: cabang
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| klien_id | INTEGER FK klien | Ya | |
| nama | TEXT | Ya | unik per klien (`NOCASE`), 1–100 karakter, spasi di awal/akhir dibuang |
| alamat | TEXT | Tidak | maks 500 karakter |
| utc_offset_menit | INTEGER | Ya | 420 (WIB) / 480 (WITA) / 540 (WIT); default 420 |
| kode_pendaftaran | TEXT | Ya | unik, 12 karakter dari A–Z dan 2–9 tanpa O, I, 0, 1 (supaya tidak salah baca) |
| jadwal_hari, jadwal_mulai, jadwal_selesai | sama dengan di aset | | jadwal bawaan untuk aset yang mengikuti cabang (FR-23, migration `0008`); jadwal_hari 0 = belum diatur |
| kode_laporan | TEXT | Tidak | unik, 12 karakter seperti kode_pendaftaran; kosong = link laporan mati (BR-29, migration `0010`) |
| aktif | INTEGER | Ya | 0/1, default 1 |
| created_at, updated_at | TEXT (UTC) | Ya | otomatis |

Alasan memakai offset menit, bukan nama zona waktu: Indonesia tidak memakai daylight saving time, jadi offset tetap sudah cukup dan tidak perlu library zona waktu.

### Tabel: aset
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| klien_id | INTEGER FK klien | Ya | harus sama dengan klien milik cabang_id |
| cabang_id | INTEGER FK cabang | Ya | BR-16 |
| kode_aset | TEXT | Ya | unik, otomatis `AST-000001`; tidak dipakai ulang walau asetnya dihapus |
| nama | TEXT | Ya | 1–100 karakter, contoh "LAPTOP-FIN-03" |
| jenis | TEXT | Ya | `pc` / `laptop` / `server` / `printer` / `router` / `cctv` / `hp` / `lainnya` |
| merek | TEXT | Tidak | maks 50 karakter |
| model | TEXT | Tidak | maks 100 karakter |
| nomor_seri | TEXT | Tidak | BR-10; index unik parsial (klien_id, nomor_seri) `WHERE nomor_seri IS NOT NULL` |
| pemakai | TEXT | Tidak | nama orang atau bagian, bukan akun aplikasi; maks 100 karakter |
| alias | TEXT | Tidak | nama panggilan perangkat, contoh "PC kasir depan"; maks 100 karakter (migration `0002`) |
| rustdesk_id | TEXT | Tidak | ID RustDesk (FR-18), 6–32 huruf, angka, strip, atau garis bawah (migration `0005`) |
| alamat_ip | TEXT | Tidak | IPv4 lokal, hanya jenis printer, router, cctv, dan lainnya (BR-23, migration `0006`) |
| penjaga | INTEGER | Ya | 0/1, default 0; hanya jenis pc, laptop, dan server; index unik parsial (cabang_id) `WHERE penjaga = 1` |
| cek_status | TEXT | Tidak | `online` / `offline`; hasil cek penjaga (FR-19). Kosong = belum diketahui. Dikosongkan saat alamat IP atau cabang berubah, begitu juga tiga kolom berikutnya |
| dicek_at | TEXT (UTC) | Tidak | cek terakhir; `cek_status` hanya berlaku selama ini masih baru (BR-23) |
| menjawab_at | TEXT (UTC) | Tidak | terakhir menjawab ping |
| cek_gagal | INTEGER | Ya | cek berturut-turut yang tidak dijawab, default 0 |
| mac | TEXT | Tidak | `AA-BB-CC-DD-EE-FF`, dipelajari dari pencarian (BR-31, migration `0011`); disaring seperti MAC lain (BR-22) |
| tgl_beli | TEXT (tanggal) | Tidak | ≤ hari ini |
| garansi_sampai | TEXT (tanggal) | Tidak | ≥ tgl_beli jika keduanya diisi |
| harga_beli | INTEGER | Tidak | Rupiah, 0–10.000.000.000 (BR-18) |
| status | TEXT | Ya | `aktif` / `rusak` / `dipensiunkan`; default `aktif` |
| perlu_dilengkapi | INTEGER | Ya | 0/1, default 0; 1 jika dibuat otomatis oleh agent; kembali 0 saat aset disimpan lewat form |
| jadwal_hari | INTEGER | Ya | bitmask 0–127 (Sen=1, Sel=2, Rab=4, Kam=8, Jum=16, Sab=32, Min=64); 0 = tanpa jadwal sendiri |
| jadwal_mulai | TEXT `HH:MM` | Bersyarat | wajib jika jadwal_hari > 0 |
| jadwal_selesai | TEXT `HH:MM` | Bersyarat | wajib jika jadwal_hari > 0; ≠ jadwal_mulai |
| ikut_cabang | INTEGER | Ya | 0/1, default 1; hanya berarti selama jadwal_hari = 0: 1 = mengikuti jadwal cabang, 0 = tanpa jadwal (migration `0008`) |
| catatan | TEXT | Tidak | maks 1.000 karakter |
| versi | INTEGER | Ya | naik 1 setiap disimpan (EC-12) |
| created_at, updated_at | TEXT (UTC) | Ya | otomatis |

### Tabel: agent
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| aset_id | INTEGER FK aset | Ya | `ON DELETE CASCADE`; index unik parsial (aset_id) `WHERE aktif = 1` (BR-09) |
| token_hash | TEXT | Ya | unik, SHA-256 dari token |
| aktif | INTEGER | Ya | 0/1 |
| hostname | TEXT | Ya | 1–63 karakter |
| nomor_seri_lapor | TEXT | Tidak | nomor seri asli dari BIOS |
| os | TEXT | Ya | contoh "Windows 11 Pro 23H2" |
| ip_lokal | TEXT | Tidak | daftar IP dipisah koma |
| ip_publik | TEXT | Tidak | dari `CF-Connecting-IP` |
| uptime_detik | INTEGER | Tidak | ≥ 0 |
| cpu_persen | INTEGER | Tidak | 0–100 (BR-20) |
| ram_persen | INTEGER | Tidak | 0–100 |
| ram_total_mb | INTEGER | Tidak | > 0 |
| drive | TEXT (JSON) | Tidak | daftar drive BR-20, ditulis ulang server setelah divalidasi |
| disk | TEXT (JSON) | Tidak | daftar disk fisik BR-20, ditulis ulang server setelah divalidasi |
| spek | TEXT (JSON) | Tidak | spesifikasi PC terakhir (FR-15, BR-20); kosong = agent 1.0.0 atau belum pernah terbaca |
| perlu_dicek | INTEGER | Ya | 0/1, default 0; dihitung ulang setiap laporan (BR-21). Alasannya disusun saat tampil dari `drive` dan `disk` |
| versi_agent | TEXT | Ya | |
| status_koneksi | TEXT | Ya | `online` / `offline`; default `offline` |
| terakhir_melapor | TEXT (UTC) | Tidak | kosong = belum pernah melapor; selalu jam server |
| didaftarkan_at | TEXT (UTC) | Ya | |
| dicabut_at | TEXT (UTC) | Tidak | |

### Tabel: komponen
Satu baris = satu barang selama terpasang di satu aset. Pindah aset = baris lama ditutup, lalu baris baru di aset tujuan (FR-21, migration `0007`).

| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis; tidak dipakai ulang |
| aset_id | INTEGER FK aset | Ya | `ON DELETE CASCADE`; index (aset_id) |
| jenis | TEXT | Ya | `motherboard` / `cpu` / `ram` / `disk` / `gpu` / `psu` / `lainnya` |
| nama | TEXT | Ya | maks 100 karakter; "" = RAM dari agent lama, yang diketahui hanya kapasitasnya |
| kapasitas | INTEGER | Tidak | > 0; RAM dalam MB, disk dalam GB |
| nomor_seri | TEXT | Tidak | 1–100 karakter; index parsial. Tidak unik (EC-36) |
| otomatis | INTEGER | Ya | 1 = dari laporan agent, 0 = dicatat manual |
| dipasang | TEXT (tanggal) | Tidak | tanggal di zona cabang; kosong = sudah ada saat komponen aset itu pertama dicatat |
| dilepas_at | TEXT (UTC) | Tidak | kosong = masih terpasang; index parsial |
| nasib | TEXT | Tidak | `disimpan` / `dipindah` / `rusak` / `dibuang` / `hilang` (BR-26); kosong = belum dicatat |
| pindah_ke | INTEGER FK aset | Tidak | `ON DELETE SET NULL` |
| asal_id | INTEGER FK komponen | Tidak | terisi jika baris ini dibuat dari form saat komponen itu dipindah ke sini; `ON DELETE SET NULL` |
| catatan | TEXT | Tidak | maks 500 karakter |
| versi | INTEGER | Ya | naik 1 setiap berubah (EC-12) |

### Tabel: libur
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis (migration `0008`) |
| nama | TEXT | Ya | 1–100 karakter |
| mulai, selesai | TEXT (tanggal) | Ya | selesai ≥ mulai; keduanya ikut libur |
| klien_id | INTEGER FK klien | Tidak | kosong = semua klien |
| cabang_id | INTEGER FK cabang | Tidak | kosong = semua cabang klien itu; harus cabang milik klien_id |
| created_at | TEXT (UTC) | Ya | otomatis |

### Tabel: riwayat_status
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| aset_id | INTEGER FK aset | Ya | `ON DELETE CASCADE`; index (aset_id, waktu) |
| status | TEXT | Ya | `online` / `offline` |
| waktu | TEXT (UTC) | Ya | retensi 90 hari |

### Tabel: aktivitas
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| cabang_id | INTEGER FK cabang | Ya | jika aset_id diisi, sama dengan cabang aset saat dicatat |
| aset_id | INTEGER FK aset | Tidak | `ON DELETE RESTRICT` (BR-05) |
| jenis | TEXT | Ya | `perbaikan` / `instalasi` / `maintenance` / `lainnya` |
| tgl_kerja | TEXT (tanggal) | Ya | ≤ hari ini di zona cabang |
| keterangan | TEXT | Ya | 5–2.000 karakter |
| dibuat_oleh | INTEGER FK pengguna | Ya | |
| versi | INTEGER | Ya | naik 1 setiap disimpan |
| created_at, updated_at | TEXT (UTC) | Ya | otomatis |

### Tabel: tiket
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis, tidak dipakai ulang; jadi nomor tiket (migration `0010`) |
| cabang_id | INTEGER FK cabang | Ya | cabang aset saat dicatat, atau cabang pemilik link |
| aset_id | INTEGER FK aset | Tidak | `ON DELETE RESTRICT` (BR-05) |
| kode | TEXT | Ya | unik, 12 karakter; alamat halaman status `/lapor/tiket/KODE` |
| pelapor | TEXT | Ya | 1–100 karakter, satu baris |
| perangkat | TEXT | Tidak | ditulis pelapor di form laporan, 1–100 karakter, satu baris |
| masalah | TEXT | Ya | 5–2.000 karakter |
| status | TEXT | Ya | `baru` / `dikerjakan` / `selesai` / `batal` |
| teknisi_id | INTEGER FK pengguna | Tidak | kosong selama baru |
| keterangan | TEXT | Tidak | kabar terakhir dari teknisi, dibaca pelapor; 1–2.000 karakter |
| dibuat_oleh | INTEGER FK pengguna | Tidak | kosong = dikirim lewat link laporan |
| aktivitas_id | INTEGER FK aktivitas | Tidak | pekerjaan terakhirnya (BR-28); `ON DELETE SET NULL` |
| versi | INTEGER | Ya | naik 1 setiap disimpan |
| created_at | TEXT (UTC) | Ya | waktu dilaporkan |
| ditutup_at | TEXT (UTC) | Tidak | terisi jika dan hanya jika selesai atau batal |

### Tabel: audit_log
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis |
| waktu | TEXT (UTC) | Ya | index (waktu) |
| pengguna_id | INTEGER FK pengguna | Tidak | kosong = sistem atau agent; index (pengguna_id, waktu) |
| aksi | TEXT | Ya | contoh `aset.ubah`, `agent.daftar`, `restore` |
| objek_tipe | TEXT | Tidak | contoh `aset` |
| objek_id | INTEGER | Tidak | index parsial `WHERE objek_tipe = 'aset'`, untuk riwayat perubahan aset (FR-21) |
| klien_id | INTEGER | Tidak | untuk filter |
| detail | TEXT (JSON) | Tidak | hanya kolom yang berubah: `{"status":["aktif","rusak"]}`; tidak pernah berisi password, hash, atau token |
| ip | TEXT | Tidak | |

### Tabel: info_sistem
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| kunci | TEXT PK | Ya | contoh `backup_terakhir_at`, `backup_terakhir_status` |
| nilai | TEXT | Ya | |

### Tabel: notifikasi
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| kunci | TEXT PK | Ya | masalah yang sudah dikabarkan ke Telegram dan belum selesai, contoh `aset:12`, `cabang:3`, `lambat:3`, `backup` (FR-24, migration `0009`) |
| sejak | TEXT (UTC) | Ya | waktu dikabarkan |

### Tabel: jaringan_cabang
Satu baris per cabang, hanya keadaan terakhir dari penjaganya (FR-26, FR-27, migration `0011`).

| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| cabang_id | INTEGER PK, FK cabang | Ya | |
| ukuran | TEXT (JSON) | Tidak | ukuran terakhir: `{router, luar}`, masing-masing `{kirim, terima, ms}` |
| diukur_at | TEXT (UTC) | Tidak | `ukuran` hanya berlaku selama ini masih baru, seperti `dicek_at` (BR-23) |
| beda, beda_sejak | INTEGER, TEXT (UTC) | Ya, Tidak | ukuran berturut-turut yang berlawanan dengan keadaan sekarang, dan sejak kapan (BR-30) |
| temuan | TEXT (JSON) | Tidak | hasil pencarian terakhir: `{jaringan, router, alat[]}` |
| dipindai_at | TEXT (UTC) | Tidak | |
| diminta_at | TEXT (UTC) | Tidak | "Cari sekarang" ditekan; dikosongkan saat hasilnya datang |

### Tabel: gangguan_internet
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| id | INTEGER PK | Ya | otomatis (migration `0011`) |
| cabang_id | INTEGER FK cabang | Ya | index (cabang_id, mulai) |
| jenis | TEXT | Ya | `putus` / `lambat` |
| mulai | TEXT (UTC) | Ya | retensi 365 hari |
| selesai | TEXT (UTC) | Tidak | ≥ mulai; kosong = masih berlangsung, hanya untuk `lambat`; index unik parsial (cabang_id) `WHERE selesai IS NULL` |
| router | INTEGER | Tidak | router-nya baik-baik saja saat gangguan mulai: 0/1; kosong = tidak diketahui |

### Tabel: internet_per_jam
| Kolom | Tipe | Wajib | Aturan |
|---|---|---|---|
| cabang_id, jam | INTEGER FK cabang, TEXT (UTC) | Ya | PK (cabang_id, jam); awal jamnya; retensi 31 hari (migration `0011`) |
| kirim, terima | INTEGER | Ya | jumlah ping ke internet dalam jam itu |
| ms, ukuran | INTEGER | Ya | jumlah waktu tanggap, dan banyaknya ukuran yang dijawab; rata-rata = ms / ukuran |

Versi skema dibaca dari tabel `_sqlx_migrations` milik SQLx.

### Relasi
- klien 1—N cabang
- klien 1—N aset; cabang 1—N aset
- aset 1—N agent (maksimal 1 aktif)
- aset 1—N riwayat_status
- aset 1—N komponen (tempatnya terpasang, dan tujuan pindahnya jika ada)
- klien 1—N libur; cabang 1—N libur (keduanya opsional)
- cabang 1—N aktivitas; aset 1—N aktivitas (opsional)
- cabang 1—1 jaringan_cabang; cabang 1—N gangguan_internet; cabang 1—N internet_per_jam
- cabang 1—N tiket; aset 1—N tiket (opsional); tiket 1—1 aktivitas (opsional)
- pengguna 1—N aktivitas (dibuat_oleh)
- pengguna N—N klien lewat pengguna_klien; pengguna N—N cabang lewat pengguna_cabang
- pengguna 1—N sesi; pengguna 1—N audit_log

## 9. Hak Akses
> Semua dicek di server pada setiap request, bukan hanya disembunyikan di tampilan. Yang dilihat Viewer mengikuti BR-04 dan BR-22.

| Aksi | Superadmin | IT | Viewer |
|---|---|---|---|
| Login, ganti password sendiri | Ya | Ya | Ya |
| Kelola pengguna dan aksesnya | Ya | Tidak | Tidak |
| Tambah, ubah, nonaktifkan klien dan cabang | Ya | Tidak | Tidak |
| Lihat klien, cabang, kode pendaftaran, dan link laporan | Ya | Ya | Tidak |
| Buat ulang kode pendaftaran; buat, ganti, dan matikan link laporan | Ya | Tidak | Tidak |
| Lihat dashboard dan aset | Ya | Ya | Ya |
| Tambah, ubah, pensiunkan aset | Ya | Ya | Tidak |
| Unduh template dan import aset dari CSV | Ya | Ya | Tidak |
| Ekspor daftar aset ke Excel | Ya | Ya | Ya |
| Hapus aset permanen | Ya (BR-05) | Tidak | Tidak |
| Lihat komponen dan riwayat perubahan aset | Ya | Ya | Ya |
| Catat komponen, lihat dan isi daftar Sparepart | Ya | Ya | Tidak |
| Hapus catatan komponen | Ya | Tidak | Tidak |
| Kelola hari libur | Ya | Ya | Tidak |
| Cabut token agent | Ya | Ya | Tidak |
| Lihat internet cabang | Ya | Ya | Hanya tanda lambat di beranda |
| Lihat dan cari perangkat di jaringan cabang | Ya | Ya, jika boleh melihat data jaringan | Tidak |
| Lihat, catat, dan tangani tiket; ekspor tiket ke Excel | Ya | Ya | Tidak |
| Hapus tiket | Ya | Tidak | Tidak |
| Catat aktivitas | Ya | Ya | Tidak |
| Ekspor aktivitas ke Excel | Ya | Ya | Ya |
| Ubah aktivitas | Ya | Hanya buatan sendiri | Tidak |
| Hapus aktivitas | Ya | Tidak | Tidak |
| Lihat log audit | Ya | Tidak | Tidak |
| Unduh backup, restore | Ya | Tidak | Tidak |

Tanpa login: halaman login, file `static`, API agent, form laporan cabang, dan halaman status tiket (BR-29).

Alasan backup hanya untuk Superadmin: file backup berisi data semua klien dan hash password semua pengguna.

## 10. Kebutuhan Non-Fungsional
| ID | Kategori | Kebutuhan |
|---|---|---|
| NFR-01 | Keamanan | Password di-hash dengan argon2id, minimal 10 karakter. Token sesi dan token agent ≥ 256-bit acak, disimpan sebagai hash SHA-256. Cookie `HttpOnly`, `Secure`, `SameSite=Lax`. Token CSRF di semua form POST yang butuh login, ditambah penolakan POST dari situs lain lewat header `Sec-Fetch-Site`. Halaman dikirim dengan `Cache-Control: no-store` dan `X-Frame-Options: DENY`. Semua input divalidasi di server. |
| NFR-02 | Jaringan | Aplikasi hanya mendengarkan di `127.0.0.1`; `BIND_ADDR` lain ditolak saat start, karena `CF-Connecting-IP` bisa dipalsukan dari luar tunnel. Akses dari luar hanya lewat Cloudflare Tunnel (HTTPS). IP pengguna diambil dari header `CF-Connecting-IP`. |
| NFR-03 | Akses | Hak akses dan filter klien dicek di server pada setiap request; data klien lain dibalas 404. |
| NFR-04 | Konsistensi | Perubahan ke beberapa tabel dibungkus 1 database transaction: pendaftaran agent (aset + agent + audit), perubahan status (agent + riwayat_status), simpan aset/aktivitas/pengguna (+ audit). Error tidak boleh meninggalkan data setengah tersimpan. |
| NFR-05 | Waktu | Simpan dalam UTC. Daftar memakai waktu relatif ("12 menit lalu"). Detail aset memakai zona cabang (WIB/WITA/WIT). Log audit dan nama file backup memakai WIB. Jam dari agent tidak dipakai. |
| NFR-06 | Audit | Dicatat: login sukses/gagal, logout, perubahan pengguna/klien/cabang/aset/aktivitas/tiket/komponen/hari libur, komponen yang dipasang dan dilepas menurut agent, buat ulang kode, buat dan matikan link laporan, daftar dan cabut agent, cari perangkat di jaringan cabang, alamat IP yang ikut berubah, unduh backup, backup otomatis gagal, restore. Laporan rutin agent tidak dicatat. |
| NFR-07 | Performa | Dengan 1.000 aset yang melapor: endpoint laporan p95 < 200 ms di sisi server; dashboard dan daftar aset < 2 detik; pencarian aset < 1 detik; import 2.000 baris < 10 detik. |
| NFR-08 | Ukuran data | Laporan agent tidak disimpan satu per satu; kondisi PC hanya nilai terakhir. Target ukuran database < 100 MB untuk 1.000 aset selama 1 tahun (batas upload Cloudflare Free). |
| NFR-09 | Ketersediaan | Server dan agent berjalan sebagai Windows service yang menyala otomatis saat boot. Server yang crash atau gagal start dicoba lagi setelah 5 detik (dua kali pertama), lalu tiap 60 detik. Stop paling lama 10 detik walau ada koneksi menggantung. |
| NFR-10 | Agent ringan | RAM < 20 MB, CPU rata-rata < 1%. |
| NFR-11 | Pencatatan error | Error server ditulis ke file log harian, disimpan 30 hari. Pesan error ke pengguna jelas dan tanpa detail teknis. |
| NFR-12 | Tampilan | Responsive mulai lebar layar 360 px. Tanpa framework JavaScript. Bahasa antarmuka Indonesia. |
| NFR-13 | Uang | Harga disimpan sebagai INTEGER Rupiah, tidak pernah REAL/float. Tampil dengan format "Rp12.500.000". |

## 11. Edge Case & Error
| ID | Situasi | Perilaku yang diharapkan |
|---|---|---|
| EC-01 | Server pusat baru menyala setelah mati | Selama 10 menit pertama tidak ada agent yang ditandai offline (BR-14) |
| EC-02 | Internet satu cabang putus, semua agent di sana berhenti melapor | Dashboard menampilkannya di baris cabang itu: jumlah agent, perkiraan jam berhenti, dan "Mungkin internet atau listrik putus" |
| EC-03 | Nomor seri "sampah" pada PC rakitan: kosong, "To be filled by O.E.M.", "Default string", "System Serial Number", "Not Specified", "Not Applicable", "0", "None" | Dianggap kosong; hanya bisa dicocokkan lewat token pemasangan sebelumnya (BR-08). Jika agent sudah di-uninstall atau Windows diinstal ulang, tetap menjadi aset baru |
| EC-04 | Agent dipasang ulang atau Windows diinstal ulang di PC yang sama | Dicocokkan lewat nomor seri ke aset yang sama; token lama dicabut (BR-09) |
| EC-05 | Token agent dicabut | Laporan dibalas 401; agent hanya mencoba setiap 15 menit dan menulis log |
| EC-06 | Jam komputer di cabang salah | `terakhir_melapor` selalu memakai jam server |
| EC-07 | Jadwal lewat tengah malam (06:00–02:00) | Mengikuti BR-03; lihat AC-07.4 |
| EC-08 | File restore bukan SQLite, rusak, atau dari versi skema lebih baru | Ditolak dengan pesan jelas; data sekarang tidak berubah |
| EC-09 | Agent melapor saat restore berjalan | Dibalas 503; agent mencoba lagi di siklus berikutnya |
| EC-10 | Backup otomatis terlewat karena server mati jam 02:00 | Saat menyala, jika backup otomatis terakhir > 24 jam, backup langsung dibuat |
| EC-11 | Disk server penuh saat backup | Backup gagal, file setengah jadi dihapus, error dicatat, banner untuk Superadmin |
| EC-12 | Dua pengguna mengubah aset atau aktivitas yang sama bersamaan | Yang menyimpan belakangan ditolak: "Data sudah diubah orang lain. Muat ulang halaman." |
| EC-13 | Viewer yang dibatasi membuka URL data klien atau cabang lain langsung | Dibalas 404, bukan 403, supaya keberadaan data tidak bocor |
| EC-14 | Fitur keamanan Cloudflare menantang request agent (agent bukan browser) | Bot Fight Mode dimatikan untuk domain itu, karena di paket Free tidak bisa dikecualikan per path; diuji di Fase 3. Agent mencatat kode HTTP yang diterima di log |
| EC-15 | Laptop pindah cabang (masih di klien yang sama) | IT mengubah cabang aset secara manual; agent tetap tertaut |
| EC-16 | File restore yang diunggah > 100 MB | Ditolak Cloudflare (413). Solusi: salin file ke folder backup di server, lalu restore dari daftar |
| EC-17 | Kode pendaftaran dicoba-coba | Dibatasi 10 percobaan gagal per IP per jam (BR-17) |
| EC-18 | Aset dipensiunkan tapi agentnya masih terpasang | Token otomatis dicabut (BR-15); laporan berikutnya dibalas 401 |
| EC-19 | CSV dari Excel berbahasa Indonesia memakai pemisah `;`, bukan `,` | Pemisah dideteksi otomatis dari baris judul; tanda BOM UTF-8 di awal file diterima |
| EC-20 | Excel mengubah nomor seri panjang jadi notasi ilmiah ("1.23457E+11") atau membuang nol di depan | Nomor seri berpola notasi ilmiah ditolak dengan petunjuk (AC-13.6). Panduan import menyarankan kolom nomor seri diformat Text sebelum diisi |
| EC-21 | File CSV bukan UTF-8 | Ditolak dengan petunjuk "Simpan ulang file sebagai CSV UTF-8" (AC-13.9) |
| EC-22 | Nomor seri yang sama muncul 2 kali di file untuk klien yang sama | Kedua baris ditandai error; tidak ada yang tersimpan |
| EC-23 | Nama klien atau cabang di file tidak ada, nonaktif, atau di luar akses IT | Error per baris "klien/cabang '...' tidak ditemukan", pesannya sama untuk ketiga kasus (EC-13) |
| EC-24 | Disk di balik RAID hardware, USB, atau mesin virtual tidak menyediakan kesehatan/suhu | Kesehatan "tidak_diketahui", suhu dan aus kosong; tidak memicu Perlu dicek (AC-14.3). Windows sering menyebut disk seperti ini "Healthy" tanpa memeriksanya, jadi penilaian sehat hanya dipercaya untuk disk SATA/NVMe langsung atau yang suhunya terbaca |
| EC-25 | Flashdisk atau hardisk eksternal dicolok | Tidak masuk `drive[]`, jadi tidak memicu peringatan sisa ruang |
| EC-26 | PC dengan disk Perlu dicek berhenti melapor | Tetap di Perlu dicek berdasarkan laporan terakhir, dengan waktu laporannya, sampai agent melapor lagi atau token dicabut |
| EC-27 | Agent mendaftar dari PC yang asetnya sudah dipensiunkan | Ditolak 409 dengan pesan untuk mengaktifkan dulu asetnya di Arunika Netra; aset tidak dihidupkan diam-diam |
| EC-28 | File hasil ekspor diimpor lagi apa adanya, dengan harapan mengubah aset lama | Baris yang `kode_aset`-nya terisi ditolak (AC-13.11), karena impor hanya menambah aset baru (BR-19). Mengubah aset tetap lewat form |
| EC-29 | PC rakitan: BIOS berisi "To Be Filled By O.E.M." atau "System Product Name" sebagai pabrikan/model | Isian bawaan seperti itu dianggap kosong. Jika pabrikan kosong, model juga dikosongkan karena isinya nama motherboard. Merek/model aset tidak diisi; motherboard tetap tampil di panel Spesifikasi |
| EC-30 | Setelah update, browser masih memakai CSS lama karena proxy (misalnya Cloudflare) mengganti header cache jadi `max-age` | Alamat CSS, JS, dan ikon memuat versi server (`/static/css/app.css?v=1.4.1`), jadi tiap rilis dianggap file baru. Contoh akibat tanpa ini: kotak centang di daftar aset tertutup link baris sehingga tidak bisa dicentang |
| EC-31 | Penjaga cabang dibawa keluar atau pindah jaringan, tapi masih tersambung internet | Semua perangkat cabangnya tampak mati, karena memang tidak menjawab dari sana. Form menyarankan komputer yang menetap; ganti penjaganya |
| EC-32 | Alamat IP printer berubah karena DHCP | Tampak mati, atau perangkat lain yang memakai IP itu dikira printer, sampai pencarian berikutnya menemukannya lagi lewat MAC, paling lama sekitar satu jam (BR-31). IP statis atau reservasi DHCP di router tetap lebih baik |
| EC-33 | Penjaga memakai agent lama, atau `ping` di Linux tidak terpasang atau tidak diizinkan | Tidak ada hasil cek, jadi perangkatnya tetap Tidak dipantau, bukan mati. Detail aset menyebut versi agent yang dibutuhkan |
| EC-36 | Dua PC yang sama-sama online melaporkan komponen bernomor seri sama, karena nomor dari pabriknya tidak unik | Keduanya tetap tercatat terpasang; catatannya tidak bolak-balik antar PC |
| EC-37 | Telegram tidak bisa dihubungi, token salah, atau bot dikeluarkan dari grup | Dicoba lagi setiap menit dan kabarnya tidak hilang (AC-24.3). Alasannya tampil di beranda Superadmin dan dicatat sekali di log |
| EC-38 | Shift malam di sekitar hari libur | Dihitung dari hari shift itu dimulai (BR-27) |
| EC-39 | Grup Telegram berubah jadi supergroup | ID chat-nya ikut berubah dan pengiriman gagal (EC-37). Ambil ID yang baru, lalu isi ulang `TELEGRAM_CHAT_ID` |
| EC-40 | Link laporan bocor dan dipakai iseng | Paling banyak 10 laporan per jam di cabang itu (BR-29). Superadmin mengganti link-nya; laporan isengnya ditutup sebagai Batal, atau dihapus Superadmin. Halaman status laporan yang asli tetap bisa dibuka |
| EC-41 | Jaringan atau router cabang memblokir ping | Yang belum pernah menjawab sejak agent menyala dianggap tidak diketahui, bukan mati atau putus. Panel Internet menyebut tidak bisa diukur |
| EC-42 | Penjaga mati atau dimatikan saat internet lancar maupun lambat | Internetnya tidak diketahui, bukan putus. Jamnya kosong di grafik, dan catatan lambat berakhir di ukuran terakhir |
| EC-43 | Jam PC penjaga salah atau melompat | Agent hanya mengirim "berapa detik yang lalu", dan server memotongnya di laporan terakhir (AC-26.3) |
| EC-44 | Perangkat di belakang repeater WiFi, atau router dengan proxy ARP yang menjawab untuk semua alamat | Satu MAC di beberapa alamat tidak dipelajari dan tidak diikuti (BR-31). Satu MAC di lebih dari 50 alamat dibuang dari hasil pencarian |
| EC-45 | Jaringan cabang lebih besar dari 254 alamat, atau perangkatnya di VLAN lain | Yang ditemukan hanya 254 alamat di sekitar penjaga, dan halamannya menyebut jaringan lain yang ada PC-nya (AC-27.7). Pindahkan penjaga ke jaringan yang berisi printer dan CCTV. Alamat lain tetap bisa diisi manual dan dicek lewat ping, selama router-nya meneruskan |

## 12. Teknologi & Batasan
- Bahasa: Rust (stable), satu workspace berisi 3 bagian: `server`, `agent`, dan `shared` (format JSON yang dipakai keduanya)
- Backend: Axum + Tokio
- Database: SQLite lewat SQLx (sudah termasuk migration)
- Tampilan: HTML dari server dengan template Askama (mirip Django template) + CSS sendiri, JavaScript seminimal mungkin
- Deploy: server Windows milik sendiri, dipasang dan di-update lewat `pasang.ps1` ke `C:\Program Files\PantauIT Server` atau folder lain yang ditentukan dengan `-Folder`. `pantauit-server.exe` berjalan sebagai Windows service `PantauIT` di `127.0.0.1:8080` dengan akun `NT SERVICE\PantauIT`, yang hanya boleh menulis ke folder `data` dan `BACKUP_DIR`. `cloudflared` berjalan sebagai service dan meneruskan `https://it.<domain>` ke alamat itu
- Konfigurasi lewat file `.env`: `DATABASE_URL`, `BIND_ADDR`, `URL_PUBLIK` (alamat server di perintah pasang agent), `BACKUP_DIR`, `LOG_DIR`, `BATAS_TIDAK_MELAPOR_MENIT=5`, `JAM_BACKUP=02:00`, `BATAS_DISK_SISA_PERSEN=10`, `BATAS_SUHU_DISK_C=60`, `BATAS_AUS_SSD_PERSEN=90`, `BATAS_INTERNET_MS=150`, `BATAS_INTERNET_HILANG_PERSEN=10`, `TELEGRAM_TOKEN` dan `TELEGRAM_CHAT_ID` (kosong = notifikasi mati)
- Notifikasi Telegram memakai `curl.exe` bawaan Windows 10 1803+ dan Windows Server 2019+, jadi tidak ada library HTTP di server

### Library yang dipakai (disetujui 2026-12-18)
Library di luar daftar ini harus disetujui dulu.

| Bagian | Library | Alasan |
|---|---|---|
| Server | axum | Kerangka web: routing dan handler (seperti urls + views di Django) |
| Server | csv | Membaca file CSV dengan benar, termasuk isi yang mengandung koma, tanda kutip, atau baris baru (FR-13) |
| Server | calamine | Membaca file Excel (.xlsx) untuk impor aset, tanpa perlu Excel terpasang (FR-13, disetujui 2026-12-18) |
| Server | rust_xlsxwriter | Membuat template impor .xlsx dengan kolom berformat Text (FR-13, disetujui 2026-12-18) |
| Server | tokio | Mesin async yang dibutuhkan axum; juga untuk tugas berkala (cek status, backup harian) |
| Server | sqlx (sqlite) | Akses database + migration; query dicek saat compile |
| Server | askama | Template HTML yang dicek saat compile |
| Server | argon2 | Hash password |
| Server | axum-extra (cookie) | Cookie sesi |
| Server | tower-http | File statis (CSS) dan batas ukuran request |
| Server | tracing, tracing-subscriber, tracing-appender | Log error ke file harian |
| Server | dotenvy | Membaca `.env` |
| Server | rpassword | Password tidak tampil saat diketik di perintah `buat-superadmin` (disetujui 2026-12-18) |
| Bersama | serde, serde_json | Membaca dan menulis JSON |
| Bersama | time | Tanggal dan waktu UTC |
| Bersama | rand, sha2 | Token acak dan hash token |
| Bersama | windows-service | Menjalankan server dan agent sebagai Windows service |
| Agent | ureq (rustls) | Klien HTTPS sederhana tanpa async, cocok untuk agent kecil |
| Agent | sysinfo | Info OS, hostname, nomor seri, uptime, CPU, RAM, drive, IP |
| Agent | wmi | Membaca kesehatan, suhu, dan keausan disk, serta mengenali disk USB, dari namespace Storage Windows |

### Batasan
- Upload lewat Cloudflare Free maksimal 100 MB (EC-16).
- Server pusat adalah satu-satunya titik: jika server atau internetnya mati, pemantauan dan kabar Telegram berhenti sampai menyala lagi.
- File agent tanpa code signing bisa memunculkan peringatan Windows SmartScreen atau antivirus; di versi 1 dikecualikan manual.
- Rust sulit dipelajari: kode dijaga sesederhana mungkin dan dikerjakan per fitur.

## 13. Urutan Pengerjaan
| Urutan | Fitur | Tergantung pada |
|---|---|---|
| 1 | Kerangka: workspace Rust, `.env`, migration awal, log, layout responsive, perintah `buat-superadmin`, Windows service, Cloudflare Tunnel | - |
| 2 | FR-01 Login dan sesi + fungsi pencatat audit (bagian dari FR-09) | 1 |
| 3 | FR-02 Pengguna | 2 |
| 4 | FR-03 Klien dan cabang | 3 |
| 5 | FR-04 Aset | 4 |
| 6 | FR-13 Import aset dari CSV | 5 |
| 7 | FR-08 Aktivitas | 5 |
| 8 | FR-10 Backup, FR-11 Restore | 5 |
| 9 | FR-05, FR-06, FR-14 API agent dan kondisi PC | 5 |
| 10 | FR-12 Program agent Windows | 9 |
| 11 | FR-07 Dashboard | 9 |
| 12 | FR-09 Halaman audit + pembersihan retensi | 2 |

## 14. Asumsi & Pertanyaan Terbuka
### Asumsi
- A-01: Server pusat (Windows) menyala 24 jam dan terhubung ke internet.
- A-02: Domain sudah dikelola di Cloudflare (DNS), memakai paket Free.
- A-03: Agent untuk Windows 10/11 dan Windows Server 2016+ 64-bit, Windows 7, 8, dan 32-bit (lewat cmd), Linux, macOS, BSD, dan Android 6+ (FR-17).
- A-04: Tampilan umum memakai WIB; jadwal pantau memakai zona waktu cabang.
- A-05: Kapasitas target 1.000 aset dan 30 pengguna.
- A-06: Bahasa antarmuka Indonesia.
- A-07: Aktivitas boleh tanpa aset, tetapi cabang wajib diisi (untuk pekerjaan seperti menarik kabel).
- A-08: Pembatasan klien per IT dihapus dan diganti Viewer yang bisa dibatasi per klien atau cabang (dikonfirmasi 2026-12-22).
- A-09: Agent dipasang manual oleh IT per komputer; pemasangan massal masuk "Nanti".
- A-10: Harga beli bisa dilihat dan diubah Superadmin dan IT; Viewer hanya melihatnya jika diizinkan (BR-22).
- A-11: Kesehatan, suhu, dan keausan disk dibaca dari fitur Storage bawaan Windows (`MSFT_PhysicalDisk`, `MSFT_StorageReliabilityCounter`). Agent berjalan sebagai SYSTEM sehingga punya hak akses yang dibutuhkan. Belum diuji di PC klien; diuji saat FR-12 dikerjakan.

### Pertanyaan terbuka
- Q-04: Baris judul kolom Excel yang dipakai sekarang (opsional, tanpa data asli), untuk menyesuaikan template import. (penanya: Claude, target jawab: sebelum FR-13 dikerjakan)

Sudah terjawab di v1.1: Q-01 (data saat ini di Excel), Q-02 (harga beli perlu), Q-03 (library disetujui).

## 15. Glosarium
| Istilah | Arti |
|---|---|
| Agent | Program kecil di komputer yang melapor ke server |
| Laporan (heartbeat) | Sinyal "aku hidup" dari agent setiap 60 detik, berisi info dasar komputer |
| Token | Kunci rahasia unik milik setiap agent untuk membuktikan identitasnya |
| Kode pendaftaran | Kode per cabang yang dipakai agent saat pertama kali mendaftar |
| Penjaga cabang | Komputer ber-agent yang ikut mengecek printer, CCTV, dan router di cabangnya lewat ping |
| Jadwal pantau | Hari dan jam sebuah aset seharusnya menyala |
| Tiket | Laporan masalah yang belum beres; begitu selesai, pekerjaannya jadi aktivitas |
| Link laporan | Alamat per cabang untuk melapor tanpa login |
| Jadwal efektif | Jadwal pantau dikurangi 15 menit pertama (masa tenggang saat perangkat baru dinyalakan) |
| Hari libur | Tanggal saat jadwal pantau tidak berlaku, untuk semua klien, satu klien, atau satu cabang |
| Bermasalah | Aset tidak melapor padahal sedang di dalam jadwal efektif |
| Perlu dicek | Aset yang disknya tidak sehat, hampir penuh, terlalu panas, atau hampir aus menurut laporan terakhir (BR-21) |
| Komponen | Barang di dalam sebuah aset: RAM, disk, VGA, prosesor, motherboard, power supply, dan lainnya |
| Sparepart | Komponen yang sudah dilepas dari asetnya |
| Keausan SSD | Persentase umur tulis SSD yang sudah terpakai menurut disk itu sendiri; 100% = sudah melewati umur rancangannya |
| Cloudflare Tunnel | Layanan yang membuka akses HTTPS ke server tanpa membuka port di router |
| WAL | Mode SQLite yang membuat pembacaan dan penulisan bisa berjalan bersamaan dengan lebih lancar |
| MDM | Mobile Device Management, software khusus untuk mengelola HP |
| Nomor seri sampah | Nomor seri bawaan pabrik yang tidak unik, umum pada PC rakitan |
| CSV | File teks berisi tabel, satu baris per data, kolom dipisah koma atau titik koma; bisa dibuat dari Excel lewat "Save As" |
