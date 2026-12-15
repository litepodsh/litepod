ALTER TABLE servers ADD COLUMN reverse_ssh INTEGER NOT NULL DEFAULT 0;
ALTER TABLE servers ADD COLUMN tunnel_token_hash TEXT;
ALTER TABLE servers ADD COLUMN tunnel_expires_at INTEGER;
ALTER TABLE servers ADD COLUMN tunnel_key TEXT;
CREATE UNIQUE INDEX servers_tunnel_port ON servers(ssh_port) WHERE reverse_ssh = 1;
CREATE UNIQUE INDEX servers_tunnel_token ON servers(tunnel_token_hash) WHERE tunnel_token_hash IS NOT NULL;
