-- FR-19: penjaga cabang mengecek perangkat tanpa agent (printer, CCTV, router) lewat ping di jaringan cabangnya.
ALTER TABLE aset ADD COLUMN alamat_ip TEXT CHECK (length(alamat_ip) <= 15);
ALTER TABLE aset ADD COLUMN penjaga INTEGER NOT NULL DEFAULT 0 CHECK (penjaga IN (0, 1));
CREATE UNIQUE INDEX aset_penjaga ON aset (cabang_id) WHERE penjaga = 1;
-- Hasil cek terakhir. Hanya berlaku selama dicek_at masih baru (BR-23): penjaga yang mati berarti "tidak tahu", bukan "mati".
ALTER TABLE aset ADD COLUMN cek_status TEXT CHECK (cek_status IN ('online', 'offline'));
ALTER TABLE aset ADD COLUMN dicek_at TEXT;
ALTER TABLE aset ADD COLUMN menjawab_at TEXT;
-- berapa cek berturut-turut tidak dijawab
ALTER TABLE aset ADD COLUMN cek_gagal INTEGER NOT NULL DEFAULT 0;
