-- -1 keeps every previous production project running.
ALTER TABLE applications ADD COLUMN compose_retention INTEGER NOT NULL DEFAULT 0 CHECK (compose_retention BETWEEN -1 AND 2147483647);

CREATE TABLE compose_previous_releases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    server_id TEXT NOT NULL,
    project TEXT NOT NULL,
    UNIQUE(application_id, server_id, project)
);
