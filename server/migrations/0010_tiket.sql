-- FR-25: tiket = masalah yang belum beres. Begitu selesai, pekerjaannya dicatat sebagai aktivitas (BR-28).
CREATE TABLE tiket (
    -- AUTOINCREMENT: nomor tiket yang dihapus tidak dipakai lagi
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    cabang_id    INTEGER NOT NULL REFERENCES cabang (id),
    aset_id      INTEGER REFERENCES aset (id) ON DELETE RESTRICT,
    -- alamat halaman status untuk pelapor: /lapor/tiket/KODE
    kode         TEXT    NOT NULL UNIQUE CHECK (length(kode) = 12),
    pelapor      TEXT    NOT NULL CHECK (length(pelapor) BETWEEN 1 AND 100),
    -- ditulis pelapor di link laporan; asetnya dipilih teknisi
    perangkat    TEXT    CHECK (length(perangkat) BETWEEN 1 AND 100),
    masalah      TEXT    NOT NULL CHECK (length(masalah) BETWEEN 5 AND 2000),
    status       TEXT    NOT NULL DEFAULT 'baru' CHECK (status IN ('baru', 'dikerjakan', 'selesai', 'batal')),
    teknisi_id   INTEGER REFERENCES pengguna (id),
    -- kabar terakhir dari teknisi; dibaca pelapor
    keterangan   TEXT    CHECK (length(keterangan) BETWEEN 1 AND 2000),
    -- NULL = dikirim lewat link laporan
    dibuat_oleh  INTEGER REFERENCES pengguna (id),
    aktivitas_id INTEGER REFERENCES aktivitas (id) ON DELETE SET NULL,
    versi        INTEGER NOT NULL DEFAULT 1,
    created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ditutup_at   TEXT,
    CHECK ((ditutup_at IS NOT NULL) = (status IN ('selesai', 'batal')))
) STRICT;
CREATE INDEX tiket_cabang ON tiket (cabang_id);
CREATE INDEX tiket_aset ON tiket (aset_id) WHERE aset_id IS NOT NULL;

-- BR-29: link laporan untuk orang cabang, /lapor/KODE. NULL = mati. Bukan kode pendaftaran agent.
ALTER TABLE cabang ADD COLUMN kode_laporan TEXT CHECK (length(kode_laporan) = 12);
CREATE UNIQUE INDEX cabang_kode_laporan ON cabang (kode_laporan) WHERE kode_laporan IS NOT NULL;
