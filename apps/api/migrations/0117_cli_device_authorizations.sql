CREATE TABLE cli_device_authorizations (
    device_digest TEXT PRIMARY KEY,
    code_digest TEXT NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL,
    next_poll INTEGER NOT NULL DEFAULT 0,
    approved INTEGER,
    user_id TEXT REFERENCES users(id) ON DELETE CASCADE
);
CREATE INDEX cli_device_expiry ON cli_device_authorizations(expires_at);
