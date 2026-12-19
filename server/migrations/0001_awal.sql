-- Skema awal sesuai PRD v1.2 bagian 8.
-- Waktu: TEXT UTC 'YYYY-MM-DDTHH:MM:SSZ'. Tanggal: TEXT 'YYYY-MM-DD'. Boolean: INTEGER 0/1.
-- Aturan yang butuh "hari ini" (tgl_beli ≤ hari ini, dst.) dicek di aplikasi: CHECK SQLite tidak boleh memakai date('now').

CREATE TABLE pengguna (
    id            INTEGER PRIMARY KEY,
    username      TEXT    NOT NULL COLLATE NOCASE UNIQUE
                  CHECK (length(username) BETWEEN 3 AND 30 AND username NOT GLOB '*[^a-z0-9._]*'),
    nama          TEXT    NOT NULL CHECK (length(nama) BETWEEN 1 AND 100),
    password_hash TEXT    NOT NULL,
    peran         TEXT    NOT NULL CHECK (peran IN ('superadmin', 'it')),
    aktif         INTEGER NOT NULL DEFAULT 1 CHECK (aktif IN (0, 1)),
    created_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;

CREATE TABLE klien (
    id         INTEGER PRIMARY KEY,
    nama       TEXT    NOT NULL COLLATE NOCASE UNIQUE CHECK (length(nama) BETWEEN 1 AND 100),
    catatan    TEXT    CHECK (length(catatan) <= 1000),
    aktif      INTEGER NOT NULL DEFAULT 1 CHECK (aktif IN (0, 1)),
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;

-- Tidak ada baris untuk seorang IT = boleh semua klien (BR-04).
CREATE TABLE pengguna_klien (
    pengguna_id INTEGER NOT NULL REFERENCES pengguna (id) ON DELETE CASCADE,
    klien_id    INTEGER NOT NULL REFERENCES klien (id) ON DELETE CASCADE,
    PRIMARY KEY (pengguna_id, klien_id)
) STRICT;

CREATE TABLE sesi (
    id_hash           TEXT    PRIMARY KEY,
    pengguna_id       INTEGER NOT NULL REFERENCES pengguna (id) ON DELETE CASCADE,
    csrf_token        TEXT    NOT NULL,
    ip                TEXT,
    dibuat_at         TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    terakhir_aktif_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;
CREATE INDEX sesi_pengguna ON sesi (pengguna_id);

CREATE TABLE percobaan_akses (
    id       INTEGER PRIMARY KEY,
    jenis    TEXT    NOT NULL CHECK (jenis IN ('login', 'daftar_agent')),
    kunci    TEXT    NOT NULL,
    ip       TEXT    NOT NULL,
    berhasil INTEGER NOT NULL CHECK (berhasil IN (0, 1)),
    waktu    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;
CREATE INDEX percobaan_kunci ON percobaan_akses (jenis, kunci, waktu);
CREATE INDEX percobaan_ip ON percobaan_akses (jenis, ip, waktu);

CREATE TABLE cabang (
    id               INTEGER PRIMARY KEY,
    klien_id         INTEGER NOT NULL REFERENCES klien (id),
    nama             TEXT    NOT NULL COLLATE NOCASE
                     CHECK (length(nama) BETWEEN 1 AND 100 AND nama = trim(nama)),
    alamat           TEXT    CHECK (length(alamat) <= 500),
    utc_offset_menit INTEGER NOT NULL DEFAULT 420 CHECK (utc_offset_menit IN (420, 480, 540)),
    -- 12 karakter A–Z dan 2–9, tanpa O, I, 0, 1
    kode_pendaftaran TEXT    NOT NULL UNIQUE
                     CHECK (length(kode_pendaftaran) = 12 AND kode_pendaftaran NOT GLOB '*[^A-HJ-NP-Z2-9]*'),
    aktif            INTEGER NOT NULL DEFAULT 1 CHECK (aktif IN (0, 1)),
    created_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (klien_id, nama),
    UNIQUE (id, klien_id) -- target FK gabungan dari aset
) STRICT;

CREATE TABLE aset (
    -- AUTOINCREMENT: id (dan kode_aset) aset yang dihapus tidak pernah dipakai lagi
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    klien_id         INTEGER NOT NULL REFERENCES klien (id),
    cabang_id        INTEGER NOT NULL,
    kode_aset        TEXT    GENERATED ALWAYS AS (printf('AST-%06d', id)) VIRTUAL,
    nama             TEXT    NOT NULL CHECK (length(nama) BETWEEN 1 AND 100),
    jenis            TEXT    NOT NULL
                     CHECK (jenis IN ('pc', 'laptop', 'server', 'printer', 'router', 'cctv', 'hp', 'lainnya')),
    merek            TEXT    CHECK (length(merek) <= 50),
    model            TEXT    CHECK (length(model) <= 100),
    nomor_seri       TEXT,
    pemakai          TEXT    CHECK (length(pemakai) <= 100),
    tgl_beli         TEXT    CHECK (tgl_beli IS date(tgl_beli)),
    garansi_sampai   TEXT    CHECK (garansi_sampai IS date(garansi_sampai) AND garansi_sampai >= tgl_beli),
    harga_beli       INTEGER CHECK (harga_beli BETWEEN 0 AND 10000000000),
    status           TEXT    NOT NULL DEFAULT 'aktif' CHECK (status IN ('aktif', 'rusak', 'dipensiunkan')),
    perlu_dilengkapi INTEGER NOT NULL DEFAULT 0 CHECK (perlu_dilengkapi IN (0, 1)),
    -- bitmask Sen=1 Sel=2 Rab=4 Kam=8 Jum=16 Sab=32 Min=64; 0 = tanpa jadwal
    jadwal_hari      INTEGER NOT NULL DEFAULT 0 CHECK (jadwal_hari BETWEEN 0 AND 127),
    jadwal_mulai     TEXT    CHECK (jadwal_mulai GLOB '[0-2][0-9]:[0-5][0-9]' AND jadwal_mulai < '24:00'),
    jadwal_selesai   TEXT    CHECK (jadwal_selesai GLOB '[0-2][0-9]:[0-5][0-9]' AND jadwal_selesai < '24:00'),
    catatan          TEXT    CHECK (length(catatan) <= 1000),
    versi            INTEGER NOT NULL DEFAULT 1,
    created_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    -- cabang harus milik klien yang sama
    FOREIGN KEY (cabang_id, klien_id) REFERENCES cabang (id, klien_id),
    CHECK (jadwal_hari = 0 OR (jadwal_mulai IS NOT NULL AND jadwal_selesai IS NOT NULL AND jadwal_mulai <> jadwal_selesai))
) STRICT;
CREATE UNIQUE INDEX aset_nomor_seri ON aset (klien_id, nomor_seri) WHERE nomor_seri IS NOT NULL;
CREATE INDEX aset_cabang ON aset (cabang_id, klien_id);

CREATE TABLE agent (
    id               INTEGER PRIMARY KEY,
    aset_id          INTEGER NOT NULL REFERENCES aset (id) ON DELETE CASCADE,
    token_hash       TEXT    NOT NULL UNIQUE,
    aktif            INTEGER NOT NULL CHECK (aktif IN (0, 1)),
    hostname         TEXT    NOT NULL CHECK (length(hostname) BETWEEN 1 AND 63),
    nomor_seri_lapor TEXT,
    os               TEXT    NOT NULL,
    ip_lokal         TEXT,
    ip_publik        TEXT,
    uptime_detik     INTEGER CHECK (uptime_detik >= 0),
    cpu_persen       INTEGER CHECK (cpu_persen BETWEEN 0 AND 100),
    ram_persen       INTEGER CHECK (ram_persen BETWEEN 0 AND 100),
    ram_total_mb     INTEGER CHECK (ram_total_mb > 0),
    drive            TEXT    CHECK (json_valid(drive)),
    disk             TEXT    CHECK (json_valid(disk)),
    perlu_dicek      INTEGER NOT NULL DEFAULT 0 CHECK (perlu_dicek IN (0, 1)),
    versi_agent      TEXT    NOT NULL,
    status_koneksi   TEXT    NOT NULL DEFAULT 'offline' CHECK (status_koneksi IN ('online', 'offline')),
    terakhir_melapor TEXT,
    didaftarkan_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    dicabut_at       TEXT
) STRICT;
CREATE UNIQUE INDEX agent_aktif ON agent (aset_id) WHERE aktif = 1;

CREATE TABLE riwayat_status (
    id      INTEGER PRIMARY KEY,
    aset_id INTEGER NOT NULL REFERENCES aset (id) ON DELETE CASCADE,
    status  TEXT    NOT NULL CHECK (status IN ('online', 'offline')),
    waktu   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;
CREATE INDEX riwayat_aset ON riwayat_status (aset_id, waktu);

CREATE TABLE aktivitas (
    id          INTEGER PRIMARY KEY,
    cabang_id   INTEGER NOT NULL REFERENCES cabang (id),
    aset_id     INTEGER REFERENCES aset (id) ON DELETE RESTRICT,
    jenis       TEXT    NOT NULL CHECK (jenis IN ('perbaikan', 'instalasi', 'maintenance', 'lainnya')),
    tgl_kerja   TEXT    NOT NULL CHECK (tgl_kerja IS date(tgl_kerja)),
    keterangan  TEXT    NOT NULL CHECK (length(keterangan) BETWEEN 5 AND 2000),
    dibuat_oleh INTEGER NOT NULL REFERENCES pengguna (id),
    versi       INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;
CREATE INDEX aktivitas_cabang ON aktivitas (cabang_id, tgl_kerja);
CREATE INDEX aktivitas_aset ON aktivitas (aset_id) WHERE aset_id IS NOT NULL;

-- detail: hanya kolom yang berubah; tidak pernah berisi password, hash, atau token.
CREATE TABLE audit_log (
    id          INTEGER PRIMARY KEY,
    waktu       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    pengguna_id INTEGER REFERENCES pengguna (id), -- kosong = sistem atau agent
    aksi        TEXT    NOT NULL,
    objek_tipe  TEXT,
    objek_id    INTEGER,
    klien_id    INTEGER,
    detail      TEXT    CHECK (json_valid(detail)),
    ip          TEXT
) STRICT;
CREATE INDEX audit_waktu ON audit_log (waktu);
CREATE INDEX audit_pengguna ON audit_log (pengguna_id, waktu);

CREATE TABLE info_sistem (
    kunci TEXT PRIMARY KEY,
    nilai TEXT NOT NULL
) STRICT;
