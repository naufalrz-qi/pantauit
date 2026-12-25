-- FR-24: yang sudah dikabarkan ke Telegram dan belum selesai, supaya tidak dikirim dua kali. Isi kuncinya ada di telegram.rs.
CREATE TABLE notifikasi (
    kunci TEXT PRIMARY KEY,
    sejak TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
) STRICT;
