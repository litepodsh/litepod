-- Receivers saved before this column existed keep 2222: their tunnels already point there.
ALTER TABLE reverse_ssh_settings ADD COLUMN port INTEGER NOT NULL DEFAULT 2222;
