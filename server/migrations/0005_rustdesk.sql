-- FR-18: ID RustDesk untuk tombol remote desktop. Password-nya tidak pernah disimpan.
ALTER TABLE aset ADD COLUMN rustdesk_id TEXT CHECK (length(rustdesk_id) <= 32);
