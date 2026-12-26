# Design: Arunika Netra

## 0. Info Dokumen
- Versi: 1.8
- Status: Draft
- Pemilik: Naufal Rifqi Z
- Terakhir diubah: 2026-12-25
- Pasangan dari: `docs/PRD.md` v1.2. Jika ada yang bertentangan, PRD yang berlaku.

| Versi | Tanggal | Perubahan |
|---|---|---|
| 1.0 | 2026-12-18 | Draft awal |
| 1.1 | 2026-12-18 | Kondisi PC (FR-14): bar pemakaian (5.11), panel "Perlu dicek" di beranda, panel "Kondisi PC" di detail aset. Pengecualian CSS inline untuk angka data (`--n`, `--p`). |
| 1.2 | 2026-12-21 | Aset: tombol "Ekspor Excel" di baris cari/filter, alias di daftar aset, tombol "Duplikat" di detail aset (PRD v1.8). |
| 1.3 | 2026-12-21 | Halaman cabang: tautan "Unduh pantauit-agent.exe" (PRD v1.9). Detail aset: panel "Spesifikasi" setelah Agent, kapasitas disk di Kondisi PC (PRD v1.10). |
| 1.4 | 2026-12-22 | Tampilan HP: isi tidak boleh melebar (menu bawah selalu terlihat), menu titik tiga, filter dan dialog dari bawah layar, bar ubah status, animasi pindah halaman (bagian 5, 6, 8). |
| 1.5 | 2026-12-22 | Beranda jadi ringkasan saja (6.1, 6.2): satu panel ringkasan, lalu Cabang, Aset per jenis, dan Aktivitas IT dengan grafik kolom 14 hari (5.12). |
| 1.6 | 2026-12-25 | Halaman Sparepart, Form komponen, dan Hari libur. Detail aset: panel "Komponen" dan "Riwayat perubahan". Pilihan jadwal di form aset dan jadwal di form cabang (PRD v1.21). |
| 1.7 | 2026-12-25 | Tiket: daftar, form catat, detail, dan halaman lapor tanpa login. Badge status tiket (5.7). Menu bawah di HP jadi 5 item. Beranda: angka di ringkasan turun baris di HP, dan pindah ke bawah bar status jika lebih dari empat (PRD v1.22). |
| 1.8 | 2026-12-25 | Halaman cabang: panel "Internet" dengan grafik 24 jam (5.12). Halaman baru "Perangkat di jaringan". Lampu status `lambat` (5.2). Beranda menyebut cabang yang internetnya lambat (PRD v1.23). |

## 1. Konsep: "warna hanya untuk status"
Arunika Netra dipakai teknisi untuk satu pertanyaan utama: **perangkat mana yang bermasalah sekarang?** Karena itu tampilannya meniru lampu di rak server. Panelnya polos dan tenang, dan **lampu berwarna hanya menyala untuk status**. Semua yang lain hitam, putih, dan abu-abu, jadi mata langsung tertuju ke warna merah.

Prinsip:
1. **Warna = status.** Merah hanya untuk "Bermasalah", error, dan aksi berbahaya. Hijau hanya untuk "Online" dan pesan berhasil. Tombol, link, dan menu memakai warna tinta, bukan warna merek.
2. **Yang bermasalah selalu di depan.** Di setiap daftar dan strip status, merah ada di kiri atau paling atas.
3. **Rapat tapi lega.** Banyak data per layar (compact), tapi setiap baris punya ruang napas yang konsisten (kelipatan 4px).
4. **Baris, bukan kartu.** Data ditampilkan sebagai baris yang dipisah garis tipis, bukan tumpukan kartu berbayang.
5. **Dinamis = data terasa hidup.** Angka memperbarui sendiri, waktu relatif berjalan, dan baris yang statusnya berubah ditandai sebentar. Di HP, gerak pendek menunjukkan asal dan tujuan (pindah halaman, panel yang naik). Tidak ada animasi hiasan.
6. **Tetap jalan tanpa JavaScript.** JavaScript hanya menambah kenyamanan; semua form dan halaman tetap berfungsi tanpanya.

Elemen yang paling khas: **strip status**, yaitu bar tipis yang dibagi proporsional menurut status (bagian 5.1). Kesehatan 11+ cabang terlihat dalam sekali lirik.

## 2. Warna
### 2.1 Palet
| Nama | Token | Hex | Dipakai untuk |
|---|---|---|---|
| Kertas | `--bg` | `#F5F6F8` | Latar halaman |
| Putih | `--surface` | `#FFFFFF` | Panel, input, dialog |
| Abu muda | `--sunken` | `#EEF0F3` | Hover, baris terpilih, blok kode |
| Tinta | `--ink` | `#1C2430` | Teks utama, tombol utama, menu aktif, garis fokus |
| Abu teks | `--muted` | `#566070` | Teks sekunder, label, keterangan |
| Garis | `--line` | `#DDE1E6` | Garis pemisah baris dan panel |
| Abu kontrol | `--field` | `#7A8495` | Border input, ikon nonaktif |

### 2.2 Warna status
| Status | Lampu | Teks | Latar tipis | Bentuk lampu |
|---|---|---|---|---|
| Bermasalah | `--bad` `#D92D20` | `--bad-text` `#B42318` | `--bad-tint` `#FDECEA` | Bulat penuh, berkedip 3× saat baru berubah |
| Online | `--ok` `#17914D` | `--ok-text` `#147A42` | `--ok-tint` `#E8F5EE` | Bulat penuh |
| Tidak melapor | `--idle` `#7A8495` | `--muted` | – | Bulat penuh |
| Tidak dipantau | `--idle` (garis) | `--muted` | – | Lingkaran kosong |
| Peringatan (backup gagal, aset rusak, perlu dicek) | – | `--warn-text` `#8A5300` | `--warn-tint` `#FDF3E1` | – |

Status tidak pernah ditunjukkan dengan warna saja: lampu selalu disertai teks atau label yang terbaca screen reader, dan "Tidak dipantau" memakai bentuk yang berbeda (lingkaran kosong).

### 2.3 Kontras (sudah dicek, standar WCAG AA)
- Tinta di putih 15,6:1; abu teks di putih 6,4:1 dan di kertas 5,9:1.
- Teks hijau 5,4:1, teks merah 6,6:1, teks peringatan 6,3:1 di putih; semuanya ≥ 4,8:1 di atas latar tipisnya masing-masing.
- Lampu dan border input ≥ 3:1 di semua latar (syarat untuk elemen non-teks).

### 2.4 Logo
Monitor dengan fajar di garis horizon ("arunika" = cahaya matahari pagi, "netra" = mata).
- Di menu dan halaman login: `icons.svg#logo`, satu warna mengikuti teks (tinta), supaya warna tetap hanya untuk status.
- Di ikon aplikasi Android (`ikon_depan.xml`) dan `favicon.svg`: latar tinta, garis putih, matahari `#F5A623`. Warna ini tidak dipakai di dalam halaman.

## 3. Huruf
- **Atkinson Hyperlegible Next** untuk semua teks, berat 400 dan 600.
- **Atkinson Hyperlegible Mono** hanya untuk teks mesin: nomor seri, IP, hostname, kode aset, kode pendaftaran, dan perintah instal.

Alasan: keluarga huruf ini dirancang supaya karakter mirip mudah dibedakan (O/0, I/l/1, B/8). Itu penting karena teknisi sering membaca dan mengetik nomor seri dari layar HP.

Font disimpan sendiri di `static/fonts/` (file .woff2, lisensi SIL OFL, bukan library kode) dengan `font-display: swap`. Jika file font gagal dimuat, tampilan jatuh ke font sistem (`system-ui`, Segoe UI, Roboto).

| Peran | Ukuran | Berat | Tinggi baris |
|---|---|---|---|
| Judul halaman (desktop) | 24px | 600 | 1,25 |
| Judul halaman (HP), angka strip status | 20px | 600 | 1,25 |
| Judul panel | 17px | 600 | 1,25 |
| Teks isi, isi tabel | 15px | 400 | 1,45 |
| Input dan select | 16px | 400 | 1,45 |
| Keterangan, waktu, teks bantuan | 13px | 400 | 1,45 |

Aturan:
- Input selalu 16px supaya iPhone tidak zoom otomatis saat input disentuh.
- Angka di tabel dan strip status memakai `font-variant-numeric: tabular-nums` supaya digitnya sejajar.
- Huruf kapital mengikuti kalimat biasa. Tidak ada label huruf besar semua dan tidak ada huruf tebal di tengah kalimat.
- Lebar teks paragraf maksimal 70 karakter.

## 4. Token CSS
Salin blok ini ke awal `static/css/app.css`. Semua komponen hanya boleh memakai token ini, tanpa hex lepas.

```css
:root {
  /* Warna dasar */
  --bg: #F5F6F8;
  --surface: #FFFFFF;
  --sunken: #EEF0F3;
  --ink: #1C2430;
  --muted: #566070;
  --placeholder: #6B7585;
  --line: #DDE1E6;
  --field: #7A8495;

  /* Warna status: hanya untuk status */
  --ok: #17914D;   --ok-text: #147A42;   --ok-tint: #E8F5EE;
  --bad: #D92D20;  --bad-text: #B42318;  --bad-tint: #FDECEA;
  --idle: #7A8495;
  --warn-text: #8A5300; --warn-tint: #FDF3E1;

  /* Huruf */
  --font: "Atkinson Hyperlegible Next", system-ui, "Segoe UI", Roboto, sans-serif;
  --mono: "Atkinson Hyperlegible Mono", ui-monospace, Consolas, monospace;
  --t-caption: 0.8125rem;  /* 13px */
  --t-body: 0.9375rem;     /* 15px */
  --t-input: 1rem;         /* 16px */
  --t-h3: 1.0625rem;       /* 17px */
  --t-h2: 1.25rem;         /* 20px */
  --t-h1: 1.5rem;          /* 24px */
  --lh: 1.45;
  --lh-tight: 1.25;

  /* Jarak: kelipatan 4px */
  --s1: 4px; --s2: 8px; --s3: 12px; --s4: 16px; --s5: 24px; --s6: 32px;

  /* Bentuk */
  --r-sm: 4px;   /* input, tombol, badge */
  --r-md: 8px;   /* panel, dialog */
  --r-lg: 16px;  /* panel bawah di HP */
  --shadow-pop: 0 8px 24px rgb(28 36 48 / 0.16);  /* hanya dialog dan menu */

  /* Gerak */
  --fast: 120ms;
  --sedang: 220ms;  /* pindah halaman, panel bawah (HP) */
  --flash: 2000ms;
  --ease: cubic-bezier(0.2, 0.8, 0.2, 1);

  /* Ukuran tetap */
  --topbar: 52px; --bottomnav: 56px; --rail: 64px; --sidebar: 224px;
  --control: 40px;        /* tinggi tombol dan input di desktop */
  --control-touch: 44px;  /* tinggi minimum di HP */
}
```

## 5. Komponen
### 5.1 Strip status
Bar horizontal yang dibagi proporsional menurut jumlah aset per status.
- Urutan dari kiri: Bermasalah (merah), Tidak melapor (abu), Online (hijau), Tidak dipantau (garis-garis abu `--line` di atas putih).
- Tinggi 8px di ringkasan beranda, 4px di baris cabang. Sudut `--r-sm`, celah 2px antar-segmen.
- Lebar minimum segmen 4px, supaya 1 aset bermasalah tetap terlihat walau ada 1.000 aset.
- Punya `aria-label`, contoh: "Medan: 3 bermasalah, 2 tidak melapor, 30 online, 7 tidak dipantau".

### 5.2 Lampu status
- Lingkaran 8px, diikuti label teks. Di baris yang sempit, label boleh disembunyikan secara visual asalkan tetap ada untuk screen reader.
- Selain status pantau, daftar gangguan internet memakai lampu merah untuk putus dan kuning `--warn-text` (`lambat`) untuk lambat, selalu bersama tulisannya.
- "Bermasalah" berkedip 3 kali (cincin memudar, 1 detik per kedip) saat statusnya baru berubah, lalu diam. Tidak berkedip jika pengguna menyalakan `prefers-reduced-motion`.

### 5.3 Baris data
Semua daftar (aset, aktivitas, cabang, pengguna, audit) memakai satu markup: `<ul class="rows">`, dengan setiap `<li>` disusun memakai CSS grid.
- **HP:** dua baris per item. Baris 1: lampu + nama (600) + waktu di kanan. Baris 2: keterangan kecil (`--muted`, 13px), misalnya jenis, cabang, dan klien, dipisah jarak, bukan tanda titik. Di daftar aset, nama sendirian di baris pertama; alias dan badge turun ke bawahnya supaya nama tidak pernah hilang. Daftar yang namanya panjang dan harus terbaca utuh (komponen, sparepart, hari libur) memakai `.nama-utuh`: nama turun baris, tidak dipotong elipsis.
- **Desktop (≥ 1024px):** item yang sama tampil sebagai kolom sejajar dengan baris judul kolom. Angka rata kanan.
- Tinggi minimum 44px di HP dan 40px di desktop. Pemisah memakai garis 1px `--line`. Hover `--sunken` hanya untuk mouse; di layar sentuh, baris menggelap selama ditekan.
- Seluruh baris bisa diklik; link asli ada di nama, supaya keyboard dan screen reader tetap jelas.
- Baris yang statusnya berubah setelah muat ulang otomatis mendapat latar tipis sesuai status barunya, lalu memudar dalam 2 detik.

### 5.4 Panel
Wadah untuk satu kelompok isi: latar putih, border 1px `--line`, sudut `--r-md`, tanpa bayangan. Kepala panel berisi judul (17px) di kiri dan satu aksi opsional di kanan. Di HP, panel melebar penuh tanpa border kiri dan kanan.

### 5.5 Tombol
| Jenis | Tampilan | Contoh |
|---|---|---|
| Utama | Latar tinta, teks putih | Simpan aset, Impor |
| Biasa | Latar putih, border `--field`, teks tinta | Batal, Unduh |
| Bahaya | Latar `--bad-text`, teks putih; hanya di dialog konfirmasi | Pulihkan data, Hapus aset |
| Teks | Tanpa border, teks tinta bergaris bawah saat hover | Lihat semua |

- Maksimal 1 tombol utama per layar.
- Tinggi 40px (desktop) dan 44px (HP). Sudut `--r-sm`.
- Teks tombol diawali kata kerja dan menyebut hasilnya. Tidak memakai panah atau ikon dekoratif.
- Di HP, aksi yang jarang dipakai di kepala halaman masuk menu titik tiga (`<details class="titik di-hp">`): Impor dan Ekspor Excel di Aset, Duplikat di Detail aset. Versi desktopnya memakai class `.bukan-hp`.
- Setelah ditekan, tombol simpan berubah jadi "Menyimpan…" dan tidak bisa ditekan lagi sampai halaman berganti (mencegah data tersimpan dua kali).

### 5.6 Input dan form
- Label di atas input (13px, 600). Isian yang tidak wajib diberi tanda "(opsional)", karena kebanyakan isian aset memang opsional.
- Input: tinggi 40/44px, border 1px `--field`, sudut `--r-sm`, teks 16px.
- Fokus: garis 2px tinta dengan jarak 2px, untuk semua elemen yang bisa difokus.
- Error: border dan pesan merah (`--bad-text`) tepat di bawah input. Pesan menjelaskan apa yang salah dan cara memperbaikinya. Jika error lebih dari 1, tampilkan ringkasan di atas form berisi link ke setiap isian.
- Form satu kolom, lebar maksimal 640px, dikelompokkan dengan judul kecil.
- Di HP, tombol simpan ada di bar bawah yang menempel di atas menu bawah.
- **Pemilih jadwal:** 7 tombol hari (Sen–Min) yang bisa dicentang, ditambah 2 input jam. Di bawahnya ada ringkasan yang berubah langsung saat diisi, misalnya "Dipantau Sen–Sab, 08:00–16:00 WITA" atau "06:00–02:00, selesai keesokan harinya".
- **Harga:** `inputmode="numeric"`, diformat jadi `12.500.000` saat input ditinggalkan.

### 5.7 Badge status aset dan tiket
Status aset (bukan status pantau) memakai badge teks kecil, sudut `--r-sm`:
- Aktif: tanpa badge, supaya tidak ramai.
- Rusak: latar `--warn-tint`, teks `--warn-text`.
- Dipensiunkan: latar `--sunken`, teks `--muted`.
- Perlu dilengkapi: latar putih, border putus-putus `--field`, teks `--muted`. Garis putus-putus menandakan datanya belum lengkap.

Status tiket selalu ditulis, dengan badge yang sama:
- Baru: latar `--warn-tint`, teks `--warn-text`, karena menunggu ditangani.
- Dikerjakan: latar putih, border `--field`.
- Selesai: latar `--ok-tint`, teks `--ok-text`.
- Batal: latar `--sunken`, teks `--muted`.

### 5.8 Pesan dan dialog
- **Pesan setelah aksi:** bar di atas isi halaman. Berhasil memakai `--ok-tint`/`--ok-text` dan hilang sendiri setelah 5 detik. Error memakai `--bad-tint`/`--bad-text`, tetap tampil, dan bisa ditutup.
- **Dialog konfirmasi:** elemen `<dialog>` bawaan browser, latar putih, `--shadow-pop`, lebar maksimal 440px. Isinya judul berupa pertanyaan, akibatnya dalam 1 kalimat, lalu tombol Batal dan tombol Bahaya. Restore meminta pengguna mengetik `PULIHKAN`. Di HP, dialog menempel di bawah layar selebar layar.
- **Filter di HP:** panel dari bawah layar (`.filters-body`), maksimal 85% tinggi layar, dengan latar gelap. Tekan di luar panel atau tombol Esc untuk menutup.
- **Ubah status di HP:** bar di atas menu bawah, muncul hanya saat ada aset yang dicentang.
- **Kosong:** kalimat ajakan dan aksi, bukan permintaan maaf. Contoh: "Tambahkan aset pertama. Ketik satu per satu atau impor dari file CSV hasil Excel." dengan tombol [Tambah aset] dan [Impor CSV].

### 5.9 Teks mesin dan tombol salin
Nomor seri, IP, hostname, kode, dan perintah ditulis dengan `--mono`. Perintah instal agent ditampilkan dalam blok `--sunken` dengan tombol "Salin perintah"; setelah ditekan, teksnya berubah jadi "Tersalin" selama 2 detik.

### 5.10 Ikon
Sekitar 12 ikon SVG garis (tebal 1,75px, ukuran 20px) disalin dari Lucide (lisensi ISC) ke `static/icons.svg`. Ini file gambar, bukan library. Ikon dipakai untuk menu, cari, filter, tambah, unduh, unggah, kembali, peringatan, salin, dan keluar. Ikon selalu disertai teks, kecuali di tempat yang jelas (misalnya tombol tutup), dan di sana memakai `aria-label`.

### 5.11 Bar pemakaian
Untuk CPU, RAM, dan drive di panel "Kondisi PC".
- Teks nilai di atas, bar 4px di bawahnya selebar kolom: `<dd class="meter"><span>37%</span><span class="bar" style="--p:37%"></span></dd>`.
- Bar menunjukkan bagian terpakai (drive: 100 − sisa). Warna netral `--field` di atas `--sunken`.
- Jika melewati batas BR-21, teks dan bar memakai `--warn-text` di atas `--warn-tint`. CPU dan RAM tidak pernah kuning.
- Suhu dan kesehatan disk ditulis sebagai teks ("Sehat, 41°C, aus 12%"), tanpa bar. "Sehat" tidak hijau, karena hijau hanya untuk Online.

### 5.12 Grafik kolom
Aktivitas per hari di beranda:
- Satu warna netral (`--field`), hari yang disorot `--ink`; warna status tidak dipakai.
- Tinggi 64px, lebar kolom maksimal 14px, celah 2px. Hari kosong tetap punya garis dasar. Skala penuh = hari tersibuk, minimal 4 aktivitas.
- Tiap kolom tautan ke laporan hari itu, dengan keterangan tanggal dan jumlah saat disorot atau difokus. Tanpa JavaScript.

Waktu tanggap internet per jam di halaman cabang (`.kolom-jam`), 24 kolom:
- Kolom biasa `--field`. Warna status hanya untuk jam yang ada gangguannya: merah = putus, kuning = lambat; tingginya minimal 8px supaya tetap terlihat. Jam yang tidak diukur hanya punya garis dasar.
- Garis putus-putus menandai batas lambat, dengan angkanya di atas grafik.
- Keterangan jam, waktu tanggap, paket hilang, dan lama gangguan tampil saat disorot, rata kiri grafik supaya tidak keluar layar. Isinya juga tersedia sebagai teks untuk screen reader. Kolomnya bukan tautan dan tidak ikut urutan Tab; daftar gangguan di bawahnya memuat hal yang sama.

## 6. Tata letak dan responsive
Dirancang untuk HP dulu, lalu diperlebar.

| Lebar layar | Navigasi | Jarak tepi isi |
|---|---|---|
| < 768px (HP) | Bar atas 52px + menu bawah 56px (5 item, Viewer 4) | 12px |
| 768–1023px (tablet) | Rail kiri 64px berisi ikon + label kecil | 16px |
| ≥ 1024px (desktop) | Sidebar kiri 224px berisi label lengkap | 24px; isi maksimal 1200px, rata kiri |

- Lebar minimum yang didukung: 360px. Di 320px semua halaman tetap tidak melebar, hanya judul panjang yang dipotong.
- **Isi tidak boleh lebih lebar dari layar.** Kalau melebar, browser HP menggeser menu bawah keluar layar. `.page` memakai `overflow-x: clip` sebagai pengaman; isi panjang tetap harus turun baris atau dipotong dengan elipsis.
- HP dimiringkan (tinggi ≤ 430px): bar atas 48px, menu bawah 44px dengan ikon dan label sebaris.
- Menu bawah di HP: Beranda, Aset, Tiket (bukan Viewer), Aktivitas, Lainnya. "Lainnya" membuka halaman berisi Sparepart, Klien dan cabang, Hari libur, Pengguna\*, Log audit\*, Backup\*, Akun, dan Keluar.
- Sidebar desktop berisi item yang sama tanpa "Lainnya". Item bertanda \* hanya tampil untuk Superadmin (server tetap memeriksa hak akses).
- Menu aktif: latar `--sunken` dan teks tinta 600, plus garis tinta 2px di sisi kiri (desktop). Di HP garisnya pendek (40 × 3px) di atas ikon dan bergeser ke menu yang dibuka.
- Menu bawah turun keluar layar selama keyboard HP terbuka.
- Menu bawah memperhitungkan `env(safe-area-inset-bottom)` untuk iPhone tanpa tombol home.
- Semua teks rata kiri; angka di kolom rata kanan.

### 6.1 Beranda di HP
Ringkasan saja. Daftar perangkat ada di halaman Aset; angka di sini tautannya. Setelah empat angka tetap, ada yang hanya tampil jika tidak nol: Tiket belum selesai, Windows tidak didukung, dan Sparepart belum dicatat. Empat angka per baris.
```
+--------------------------------+
| Beranda           Semua klien v|  bar atas
+--------------------------------+
| 18 bermasalah di 5 cabang      |  merah hanya angkanya
| 35 dari 53 ... online (66%)    |
| [###|==============|////////]  |  strip status
| 18 Bermasalah   0 Tdk melapor  |
| 35 Online      26 Tdk dipantau |
| ------------------------------ |
| 79      25      15      25     |
| Total   Dicek   Rusak   Belum  |
+--------------------------------+
| Cabang            Semua cabang |
| Medan             6 bermasalah |
| [###|=======|///]              |
| Klien A         9 dari 15 online|
+--------------------------------+
| Aset per jenis     Lihat semua |
| PC      [##|========]  30 6 rusak
| Laptop  [#|===]        16 2 rusak
+--------------------------------+
| Aktivitas IT       Lihat semua |
| 22 Bulan ini    30 Bulan lalu  |
| | . | : | . . | | : | |        |  14 hari
+--------------------------------+
| Bran  Aset  Tiket  Aktv  Lain  |  menu bawah
+--------------------------------+
```

### 6.2 Beranda di desktop
Muat satu layar 1280x800 untuk 5 cabang. Jika angkanya lebih dari empat, semuanya pindah ke bawah bar status supaya bar-nya tidak terjepit. Tablet: Cabang di kiri, dua panel lain bertumpuk di kanan.
```
+-----------+--------------------------------------------------+
| Arunika   | Beranda                          Semua klien v   |
| Netra     | 18 bermasalah di 5 cabang    | 79   25   15   25 |
| Beranda   | [###|==============|///////] | aset dicek rusak  |
| Aset      | 18 Bermasalah  0 ... 35 ...  |                   |
| Tiket     |                                                  |
| Aktivitas | +-- Cabang ----+ +-- Per jenis -+ +- Aktivitas -+|
| Klien     | | Medan      6 | | PC  [#|===]30| | 22     30   ||
| Pengguna  | | [##|===|//]  | | Lap [#|=] 16 | | ini    lalu ||
| Log audit | | Binjai     3 | | ...          | | |.|:|..||:| ||
| Backup    | +--------------+ +--------------+ +-------------+|
| Akun      | Diperbarui 12 detik lalu                         |
| Keluar    |                                                  |
+-----------+--------------------------------------------------+
```

### 6.3 Detail aset di HP
```
+--------------------------------+
| <  LAPTOP-FIN-03          Ubah |
+--------------------------------+
| (o) Online, melapor 1 mnt lalu |
| [Perlu dicek]       AST-000123 |
+--------------------------------+
| Kondisi PC     dari lap. 1 mnt |
|  CPU        37%                |
|             [====      ]       |
|  RAM        81% dari 16 GB     |
|             [========  ]       |
|  Drive C:   Sisa 8% dari 476GB |  kuning
|             [==========]       |
|  Disk SSD   SAMSUNG MZVL2512.. |
|             · 512 GB           |
|             Sehat, 41°C, aus 12%|
+--------------------------------+
| Agent                          |
|  Hostname   LAPTOP-FIN-03      |
|  IP         192.168.1.23       |
|  Uptime     3 hari 4 jam       |
+--------------------------------+
| Spesifikasi                    |
|  Pabrikan   Dell Inc.          |
|  Model      Latitude 5420      |
|  Prosesor   Core i5-1145G7     |
|             (4 core, 8 thread) |
|  RAM        16 GB (2 × 8 GB)   |
|  Windows    11 Pro 23H2, 64-bit|
|  MAC        AA-BB-CC-DD-EE-FF  |
+--------------------------------+
| Data aset  (jenis, cabang,     |
|  pemakai, nomor seri, garansi, |
|  harga beli)                   |
+--------------------------------+
| Jadwal pantau                  |
|  [Sen][Sel][Rab][Kam][Jum][Sab]|
|  08:00-16:00 WIB               |
+--------------------------------+
| Komponen     [Tambah komponen] |
|  Kingston KF3200.., 8 GB       |
|  Dipasang 25 Des 2026          |
+--------------------------------+
| Riwayat perubahan (20 terakhir)|
+--------------------------------+
| Riwayat status (30 terakhir)   |
| Aktivitas    [Catat aktivitas] |
+--------------------------------+
```
Di desktop, detail aset tampil 2 kolom: kiri Data aset + Jadwal + Komponen, kanan Kondisi PC + Agent + Spesifikasi + Riwayat perubahan + Riwayat status. Aktivitas memakai lebar penuh di bawahnya.

## 7. Halaman
| Halaman | Isi utama | Aksi utama |
|---|---|---|
| Login | Kolom sempit (maks 360px) di tengah, logo dan tulisan "Arunika Netra", username, password | Masuk |
| Beranda | Bagian 6.1 dan 6.2 | – |
| Aset | Cari + filter (di HP dilipat jadi tombol "Filter (2)" memakai `<details>`) + tombol biasa "Ekspor Excel" di baris yang sama (di HP masuk menu titik tiga), daftar baris dengan alias kecil abu-abu di samping nama (di HP di bawahnya), halaman 50 per halaman | Tambah aset; Impor CSV sebagai tombol biasa |
| Detail aset | Bagian 6.3; tombol biasa "Duplikat" di samping "Ubah" (di HP masuk menu titik tiga) | Catat aktivitas |
| Form aset | Kelompok: Identitas (nama, alias, ...), Lokasi dan pemakai, Pembelian, Jadwal pantau (Ikuti jadwal cabang, Jadwal sendiri, atau Tanpa jadwal), Catatan. Dari "Duplikat": pesan netral di atas form menyebut aset sumbernya | Simpan aset |
| Sparepart | Cari + filter klien, cabang, jenis, dan keadaan; daftar komponen yang sudah dilepas: jenis, nomor seri, aset asal, keadaan, tanggal dilepas. Tanpa filter, yang belum dicatat paling atas | – (buka barisnya untuk mencatat ke mana perginya) |
| Form komponen | Jenis, nama, nomor seri, tanggal dipasang, keadaan, catatan. Yang terbaca agent hanya bisa diisi catatannya, dan keadaannya setelah dilepas | Simpan komponen |
| Hari libur | Daftar yang sedang dan akan berlaku dengan tombol Hapus, lalu form tambah di bawahnya | Tambah hari libur |
| Impor CSV | 4 langkah bernomor (Unduh template, Isi dan simpan sebagai CSV UTF-8, Periksa, Impor). Hasil pemeriksaan: tabel Baris, Kolom, Masalah | Impor |
| Aktivitas | Filter klien, cabang, jenis, tanggal; daftar baris | Catat aktivitas |
| Tiket | Filter status, klien, cabang (bawaan: belum selesai) + "Ekspor Excel"; lipatan "Paling sering dilaporkan"; daftar baris: masalah, badge status dengan teknisi atau lamanya, perangkat, cabang, pelapor, waktu lapor | Catat tiket |
| Form tiket | Pilih cabang dulu jika tidak dibuka dari aset atau cabang, lalu aset (opsional), pelapor, masalah | Catat tiket |
| Detail tiket | Isi laporan, lalu form penanganan: status, aset, teknisi atau tanggal dan jenis pekerjaan (mengikuti status yang dipilih), keterangan. Di bawahnya link untuk pelapor. Yang sudah ditutup hanya punya tombol "Buka lagi" | Simpan tiket |
| Lapor (tanpa login) | Tanpa menu, kolom sempit maks 480px: nama cabang, form nama, perangkat, masalah. Setelah dikirim: status, kabar dari IT, dan link untuk disimpan | Kirim laporan |
| Klien dan cabang | Daftar klien, lalu daftar cabang dengan strip status. Halaman cabang menampilkan perintah instal agent (mengunduh exe dari server) dan tombol salin, plus tautan teks "Unduh pantauit-agent.exe" untuk pasang manual, tiket yang belum selesai, link laporan, dan panel "Internet": keadaan sekarang dan perkiraan sebabnya, grafik 24 jam (5.12), ringkasan 30 hari, lalu daftar gangguan (yang lama dilipat) | Tambah cabang (Superadmin) |
| Perangkat di jaringan | Kapan terakhir dicari, lalu "Belum tercatat": nama atau IP address, MAC, tebakan jenis, port, dan tombol "Jadikan aset"; lalu yang sudah jadi aset, bertautan ke asetnya. Penjaga yang belum ada, mati, atau agent-nya lama disebutkan beserta caranya | Cari sekarang (tombol biasa) |
| Pengguna | Daftar pengguna, peran, klien yang boleh diakses | Tambah pengguna |
| Log audit | Filter pengguna, aksi, tanggal; baris berisi waktu, pengguna, aksi, dan perubahan | – |
| Backup | Status backup terakhir (berhasil/gagal), daftar file backup (nama dalam font mono, ukuran, waktu) | Unduh backup sekarang |
| Akun | Ganti password | Simpan password |
| Halaman error | 403, 404, 500, dan 503 saat restore. Satu kalimat penyebab + satu jalan keluar | Kembali ke beranda |

## 8. Perilaku dinamis
Semua ada di satu file `static/js/app.js` (maksimal ±220 baris, tanpa framework) dan diaktifkan lewat atribut `data-*`. Tanpa JavaScript, semua halaman tetap berfungsi; beranda menyediakan tombol "Muat ulang".

| Atribut | Perilaku |
|---|---|
| `data-refresh="60"` + `data-src="/beranda/fragmen"` | Mengambil potongan HTML beranda setiap 60 detik lalu menggantinya. Berhenti saat tab tidak dilihat dan langsung memperbarui saat tab dibuka lagi. Jika gagal: "Gagal memperbarui. Mencoba lagi dalam 60 detik." |
| `data-refresh="60"` tanpa `data-src` | Di daftar aset, detail aset, halaman cabang, dan status laporan: mengambil halaman yang sama lalu mengganti isi elemen ber-`id` sama. Dilewati selama ada yang dicentang, teks diblok, dialog terbuka, atau fokus keyboard di dalamnya. |
| `data-refresh="15"` | Halaman Perangkat di jaringan, supaya hasil pencarian cepat terlihat. Perilakunya sama dengan baris di atas. |
| `data-id` + `data-status` di setiap baris | Setelah diperbarui, baris yang statusnya berubah diberi tanda sesaat (5.3) dan lampu merahnya berkedip (5.2). |
| `data-time="2026-12-18T03:15:00Z"` | Ditampilkan sebagai waktu relatif ("12 menit lalu"), diperbarui setiap 30 detik. Dihitung dari jam server (`data-kini` di `<html>`), bukan jam perangkat. Waktu lengkap muncul di `title`. |
| `data-copy="#id"` | Menyalin teks ke clipboard; teks tombol jadi "Tersalin" selama 2 detik. |
| `data-confirm="#dialog-id"` | Membuka dialog konfirmasi sebelum form dikirim. |
| `data-once` di form | Tombol kirim berubah jadi "Menyimpan…" dan tidak bisa ditekan lagi. |
| `data-autosubmit="400"` di kotak cari | Form cari terkirim otomatis 400 ms setelah berhenti mengetik. |
| `data-jadwal` | Memperbarui ringkasan jadwal saat hari atau jam diubah (5.6). Teks saat tidak ada hari yang dipilih diambil dari `data-kosong`. |
| `data-rupiah` | Memformat angka harga saat input ditinggalkan. |

Gerak:
- Hover dan fokus: transisi 120 ms. Tidak ada animasi saat menggulir.
- **Hanya di HP (< 768px), 220 ms, CSS saja:** pindah halaman memakai `@view-transition`. Bar atas dan menu bawah diam, isi halaman naik pelan, dan halaman dalam (yang punya tombol kembali) masuk dari kanan. Panel filter dan dialog naik dari bawah. Browser yang belum mendukung pindah halaman seperti biasa.
- Menu bawah yang ditekan berdenyut sampai halamannya datang. Hasil cari yang muncul sambil mengetik tidak dianimasikan.
- Tablet dan desktop tidak memakai animasi pindah halaman. Hanya dua animasi otomatis: tanda baris berubah (2 detik) dan kedip lampu merah (3 kali).
- `prefers-reduced-motion: reduce` mematikan semua gerak di atas. Sebagai gantinya, baris yang berubah diberi tanda statis selama 10 detik.
- Baris "Diperbarui 12 detik lalu" memakai `aria-live="polite"`. Daftar di bawahnya tidak dibacakan ulang, supaya screen reader tidak berisik.

## 9. Teks di antarmuka
- Bahasa Indonesia santai dan jelas, menyapa pengguna dengan "kamu" (sama dengan pesan error di PRD). Huruf kapital mengikuti kalimat biasa.
- Nama aksi konsisten dari tombol sampai pesan:

| Tombol | Pesan sesudahnya |
|---|---|
| Simpan aset | Aset disimpan |
| Catat aktivitas | Aktivitas dicatat |
| Impor | 152 aset diimpor |
| Cabut token | Token agent dicabut |
| Unduh backup sekarang | (file terunduh) |
| Pulihkan data | Data dipulihkan dari backup 17 Des 2026, 02:00 WIB |

- Pesan error: apa yang terjadi + cara memperbaikinya, tanpa minta maaf. Contoh: "Nomor seri sudah dipakai aset LAPTOP-FIN-03. Periksa lagi nomor serinya atau buka aset itu."
- Format angka dan waktu: `1.204`, `Rp12.500.000`, `18 Des 2026`, `10:32 WIB`, jam 24, waktu relatif "12 menit lalu" / "kemarin 16:05".
- Hindari istilah sistem di layar: tulis "Agent tidak melapor sejak 09:00", bukan "heartbeat timeout".

## 10. Aksesibilitas (wajib lolos sebelum fitur dianggap selesai)
- Kontras sesuai bagian 2.3.
- Semua elemen interaktif bisa dipakai dengan keyboard dan punya garis fokus yang terlihat.
- Target sentuh minimal 44 × 44 px di HP.
- Status selalu punya teks, tidak hanya warna.
- Setiap input punya `<label>`; pesan error terhubung lewat `aria-describedby`.
- Gerak menghormati `prefers-reduced-motion`.
- HTML semantik: `<nav>`, `<main>`, `<h1>` satu per halaman, `<button>` untuk aksi, `<a>` untuk pindah halaman.

## 11. Struktur file tampilan
```
server/
  templates/
    base.html            kerangka: bar atas, menu, pesan, <main>
    partials/
      _led.html          lampu status + label
      _strip.html        strip status
      _rows_header.html  judul kolom desktop
      _flash.html        pesan setelah aksi
      _empty.html        tampilan kosong
      _pagination.html
      _dialog.html
    beranda/ aset/ aktivitas/ klien/ pengguna/ audit/ backup/ akun/ auth/ error/
  static/
    css/app.css          token (bagian 4) -> dasar -> tata letak -> komponen
    js/app.js            bagian 8
    fonts/               Atkinson Hyperlegible Next 400/600, Mono 400 (.woff2)
    icons.svg            bagian 5.10
    favicon.svg          bagian 2.4
```
- Nama class CSS pendek dan jelas: `.rows`, `.row`, `.panel`, `.btn`, `.btn-primary`, `.btn-danger`, `.field`, `.led`, `.strip`, `.badge`.
- Status ditulis lewat atribut, bukan class warna: `<span class="led" data-status="bermasalah">`. Nilainya `online`, `bermasalah`, `tidak-melapor`, `tidak-dipantau`, dan `lambat` (5.2).
- Tidak ada CSS inline dan tidak ada hex lepas di luar blok token. Satu pengecualian: angka data untuk lebar segmen strip (`style="--n:31"`) dan bar (`style="--p:37%"`). Jika nanti memakai CSP, izinkan `style-src-attr 'unsafe-inline'`.

## 12. Tidak dikerjakan di versi 1
- Mode gelap. Token sudah disiapkan sehingga bisa ditambahkan nanti tanpa mengubah komponen.
- Grafik selain 5.12, ilustrasi, dan animasi hiasan.
- Framework CSS atau JavaScript (Tailwind, Bootstrap, React, htmx, dan sejenisnya).
- PWA / pasang ke layar utama HP.
