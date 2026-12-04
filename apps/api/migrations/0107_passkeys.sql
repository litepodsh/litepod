-- Passkeys as a second factor, alongside TOTP (never instead of it). Rows survive
-- TOTP being disabled; they are only honored while `users.totp_enabled` is 1.
CREATE TABLE passkeys (
    id            TEXT PRIMARY KEY,
    user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    -- `webauthn_rs::prelude::Passkey` as JSON: credential id, public key, counter.
    credential    TEXT NOT NULL,
    created_at    TEXT NOT NULL DEFAULT (datetime('now')),
    last_used_at  TEXT
);

CREATE INDEX idx_passkeys_user ON passkeys(user_id);
