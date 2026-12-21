-- FR-15: spesifikasi PC terakhir dari agent (JSON shared::Spek). NULL = agent 1.0.0 atau belum pernah terbaca.
ALTER TABLE agent ADD COLUMN spek TEXT;
