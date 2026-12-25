-- FR-23: jadwal pantau bawaan cabang, untuk aset yang tidak punya jadwal sendiri. Bentuknya sama dengan jadwal aset.
ALTER TABLE cabang ADD COLUMN jadwal_hari INTEGER NOT NULL DEFAULT 0 CHECK (jadwal_hari BETWEEN 0 AND 127);
ALTER TABLE cabang ADD COLUMN jadwal_mulai TEXT CHECK (jadwal_mulai GLOB '[0-2][0-9]:[0-5][0-9]' AND jadwal_mulai < '24:00');
ALTER TABLE cabang ADD COLUMN jadwal_selesai TEXT CHECK (jadwal_selesai GLOB '[0-2][0-9]:[0-5][0-9]' AND jadwal_selesai < '24:00');

-- Hanya berarti selama aset.jadwal_hari = 0. 0 = memang sengaja tanpa jadwal.
ALTER TABLE aset ADD COLUMN ikut_cabang INTEGER NOT NULL DEFAULT 1 CHECK (ikut_cabang IN (0, 1));
UPDATE aset SET ikut_cabang = 0 WHERE jenis = 'hp'; -- biasa dimatikan kapan saja

-- Selama tanggal ini jadwal tidak berlaku (BR-27). klien_id kosong = semua klien, cabang_id kosong = semua cabangnya.
CREATE TABLE libur (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    nama       TEXT    NOT NULL CHECK (length(nama) BETWEEN 1 AND 100),
    mulai      TEXT    NOT NULL CHECK (mulai IS date(mulai)),
    selesai    TEXT    NOT NULL CHECK (selesai IS date(selesai) AND selesai >= mulai),
    klien_id   INTEGER REFERENCES klien (id),
    cabang_id  INTEGER,
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK (cabang_id IS NULL OR klien_id IS NOT NULL),
    FOREIGN KEY (cabang_id, klien_id) REFERENCES cabang (id, klien_id)
) STRICT;
