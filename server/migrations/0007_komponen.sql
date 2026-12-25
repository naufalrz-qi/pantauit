-- FR-21: komponen (RAM, disk, VGA, PSU, dst.) dicatat sebagai barang, supaya yang dilepas dari PC tetap ketahuan ke mana.
-- Satu baris = satu barang selama terpasang di satu aset. Pindah aset = baris lama ditutup, lalu baris baru di aset tujuan.
CREATE TABLE komponen (
    -- AUTOINCREMENT: id yang dihapus tidak dipakai lagi
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    aset_id    INTEGER NOT NULL REFERENCES aset (id) ON DELETE CASCADE,
    jenis      TEXT    NOT NULL CHECK (jenis IN ('motherboard', 'cpu', 'ram', 'disk', 'gpu', 'psu', 'lainnya')),
    -- kosong = RAM dari agent lama, hanya kapasitasnya yang diketahui
    nama       TEXT    NOT NULL CHECK (length(nama) <= 100),
    -- RAM dalam MB, disk dalam GB
    kapasitas  INTEGER CHECK (kapasitas > 0),
    nomor_seri TEXT    CHECK (length(nomor_seri) BETWEEN 1 AND 100),
    -- 1 = dari laporan agent, jadi pasang dan lepasnya mengikuti agent
    otomatis   INTEGER NOT NULL CHECK (otomatis IN (0, 1)),
    -- tanggal di zona cabang; NULL = sudah ada saat komponen aset ini pertama dicatat
    dipasang   TEXT    CHECK (dipasang IS date(dipasang)),
    -- NULL = masih terpasang
    dilepas_at TEXT,
    -- NULL = belum dicatat ke mana
    nasib      TEXT    CHECK (nasib IN ('disimpan', 'dipindah', 'rusak', 'dibuang', 'hilang')),
    pindah_ke  INTEGER REFERENCES aset (id) ON DELETE SET NULL,
    -- terisi jika baris ini dibuat dari form saat komponen asal_id dipindah ke sini
    asal_id    INTEGER REFERENCES komponen (id) ON DELETE SET NULL,
    catatan    TEXT    CHECK (length(catatan) <= 500),
    versi      INTEGER NOT NULL DEFAULT 1,
    CHECK (dilepas_at IS NOT NULL OR (nasib IS NULL AND pindah_ke IS NULL))
) STRICT;
CREATE INDEX komponen_aset ON komponen (aset_id);
CREATE INDEX komponen_seri ON komponen (nomor_seri) WHERE nomor_seri IS NOT NULL;
CREATE INDEX komponen_lepas ON komponen (dilepas_at) WHERE dilepas_at IS NOT NULL;

-- riwayat perubahan data di halaman aset
CREATE INDEX audit_aset ON audit_log (objek_id) WHERE objek_tipe = 'aset';
