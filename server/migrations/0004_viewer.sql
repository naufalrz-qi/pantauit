-- FR-16: peran Viewer (hanya melihat).
-- Disimpan di kolom baru karena CHECK di kolom peran tidak bisa diubah tanpa membangun ulang tabel pengguna.
-- NULL = bukan viewer; 'semua' = semua klien; 'terbatas' = hanya isi pengguna_klien dan pengguna_cabang.
ALTER TABLE pengguna ADD COLUMN viewer TEXT CHECK (viewer IS NULL OR (peran = 'it' AND viewer IN ('semua', 'terbatas')));
-- IP address, MAC, dan hostname
ALTER TABLE pengguna ADD COLUMN lihat_jaringan INTEGER NOT NULL DEFAULT 1 CHECK (lihat_jaringan IN (0, 1));
-- harga beli aset
ALTER TABLE pengguna ADD COLUMN lihat_harga INTEGER NOT NULL DEFAULT 1 CHECK (lihat_harga IN (0, 1));

-- Klien di pengguna_klien mencakup semua cabangnya, termasuk yang baru dibuat; tabel ini untuk cabang satu per satu.
CREATE TABLE pengguna_cabang (
    pengguna_id INTEGER NOT NULL REFERENCES pengguna (id) ON DELETE CASCADE,
    cabang_id   INTEGER NOT NULL REFERENCES cabang (id) ON DELETE CASCADE,
    PRIMARY KEY (pengguna_id, cabang_id)
) STRICT;
