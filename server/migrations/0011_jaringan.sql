-- FR-26, FR-27: yang diukur dan ditemukan penjaga cabang di jaringannya. Satu baris per cabang, hanya keadaan terakhir.
CREATE TABLE jaringan_cabang (
    cabang_id   INTEGER PRIMARY KEY REFERENCES cabang (id),
    -- ukuran internet terakhir (JSON `Internet` di shared). Berlaku selama diukur_at masih baru, seperti hasil cek (BR-23).
    ukuran      TEXT,
    diukur_at   TEXT,
    -- berapa ukuran berturut-turut yang berlawanan dengan keadaan sekarang (lambat atau tidak), dan sejak kapan
    beda        INTEGER NOT NULL DEFAULT 0,
    beda_sejak  TEXT,
    -- hasil pemindaian terakhir (JSON `Pindai` di shared)
    temuan      TEXT,
    dipindai_at TEXT,
    -- tombol "Cari sekarang"; dikosongkan begitu hasilnya datang
    diminta_at  TEXT
) STRICT;

CREATE TABLE gangguan_internet (
    id        INTEGER PRIMARY KEY,
    cabang_id INTEGER NOT NULL REFERENCES cabang (id),
    jenis     TEXT    NOT NULL CHECK (jenis IN ('putus', 'lambat')),
    mulai     TEXT    NOT NULL,
    -- NULL = masih berlangsung. Hanya 'lambat': putus baru ketahuan setelah tersambung lagi.
    selesai   TEXT    CHECK (selesai >= mulai),
    -- router-nya sendiri baik-baik saja saat gangguan mulai? NULL = tidak diketahui
    router    INTEGER CHECK (router IN (0, 1)),
    CHECK (selesai IS NOT NULL OR jenis = 'lambat')
) STRICT;
CREATE INDEX gangguan_internet_cabang ON gangguan_internet (cabang_id, mulai);
CREATE UNIQUE INDEX gangguan_internet_berlangsung ON gangguan_internet (cabang_id) WHERE selesai IS NULL;

-- Untuk grafik dan rata-rata; ukuran per menitnya tidak disimpan.
CREATE TABLE internet_per_jam (
    cabang_id INTEGER NOT NULL REFERENCES cabang (id),
    -- awal jamnya: '2026-12-25T03:00:00Z'
    jam       TEXT    NOT NULL,
    kirim     INTEGER NOT NULL,
    terima    INTEGER NOT NULL,
    -- jumlah waktu tanggap, dan banyaknya ukuran yang dijawab
    ms        INTEGER NOT NULL,
    ukuran    INTEGER NOT NULL,
    PRIMARY KEY (cabang_id, jam)
) STRICT, WITHOUT ROWID;

-- Dipelajari dari pemindaian: alamat IP perangkat yang berubah ditemukan lagi lewat MAC-nya.
ALTER TABLE aset ADD COLUMN mac TEXT CHECK (length(mac) = 17);
