-- Nama panggilan perangkat, contoh "PC kasir depan" (FR-04)
ALTER TABLE aset ADD COLUMN alias TEXT CHECK (length(alias) <= 100);
