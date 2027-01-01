-- A user disabled by a SysAdmin may ask to be let back in, once per lockout.
-- Both columns are cleared whenever the account is disabled or re-enabled.
ALTER TABLE users ADD COLUMN reactivation_requested_at TEXT;
ALTER TABLE users ADD COLUMN reactivation_message TEXT;
