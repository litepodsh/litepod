-- Pending management keys are individually encrypted like private_key_encrypted.
ALTER TABLE servers ADD COLUMN ssh_fallback_keys TEXT NOT NULL DEFAULT '[]';
ALTER TABLE servers ADD COLUMN require_pq_kex INTEGER NOT NULL DEFAULT 0;
CREATE TABLE reverse_ssh_host_key (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    ecdsa_encrypted TEXT NOT NULL
);
