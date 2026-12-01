-- Preview deployments: one short-lived application per open pull request.
-- A preview is a copy of its parent's `applications` row that builds the pull
-- request's branch; `preview_of` names the parent, `preview_number` the PR.
ALTER TABLE applications ADD COLUMN preview_of TEXT REFERENCES applications(id) ON DELETE CASCADE;
ALTER TABLE applications ADD COLUMN preview_number INTEGER;

CREATE UNIQUE INDEX idx_applications_preview
    ON applications(preview_of, preview_number) WHERE preview_of IS NOT NULL;

-- Per-parent settings. Previews are always behind basic auth, so the
-- credentials are required to turn them on; only the bcrypt hash is kept.
CREATE TABLE application_preview_settings (
    application_id  TEXT PRIMARY KEY REFERENCES applications(id) ON DELETE CASCADE,
    enabled         INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    max_previews    INTEGER NOT NULL DEFAULT 3 CHECK (max_previews BETWEEN 1 AND 20),
    auth_username   TEXT,
    auth_password_hash TEXT,
    updated_at      INTEGER NOT NULL
);

-- Variables layered over the parent's when a preview builds or starts. Write
-- only: the API returns names, never values.
CREATE TABLE application_preview_variables (
    application_id  TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    scope           TEXT NOT NULL CHECK (scope IN ('runtime', 'build')),
    name            TEXT NOT NULL,
    encrypted_value TEXT NOT NULL,
    updated_at      INTEGER NOT NULL,
    PRIMARY KEY (application_id, scope, name)
);
