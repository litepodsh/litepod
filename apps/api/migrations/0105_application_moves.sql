-- Moving a single-server application to another server. One row per attempt,
-- kept as history; `finished_at IS NULL` marks the one move in flight.
CREATE TABLE application_moves (
    id               TEXT PRIMARY KEY,
    application_id   TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    source_server_id TEXT NOT NULL,
    target_server_id TEXT NOT NULL,
    copy_volumes     INTEGER NOT NULL DEFAULT 0,
    status           TEXT NOT NULL
        CHECK (status IN ('copying_volumes', 'deploying', 'retiring_source', 'succeeded', 'failed')),
    run_id           TEXT,
    error            TEXT,
    created_by       TEXT,
    started_at       INTEGER NOT NULL,
    finished_at      INTEGER
);
CREATE INDEX idx_application_moves_application ON application_moves(application_id, started_at);
CREATE UNIQUE INDEX idx_application_moves_active ON application_moves(application_id) WHERE finished_at IS NULL;
