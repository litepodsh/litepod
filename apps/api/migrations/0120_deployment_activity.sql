-- Run history is trimmed to ten runs per app. Keep only the data needed for the 24h chart.
CREATE TABLE deployment_activity (
    environment_id TEXT NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
    finished_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('succeeded', 'failed'))
);
CREATE INDEX idx_deployment_activity_finished ON deployment_activity(finished_at);

INSERT INTO deployment_activity (environment_id, finished_at, status)
SELECT environment_id, finished_at, status FROM deployment_jobs
WHERE finished_at > unixepoch() * 1000 - 86400000 AND status IN ('succeeded', 'failed');

CREATE TRIGGER record_deployment_activity
AFTER UPDATE OF finished_at ON deployment_jobs
WHEN OLD.finished_at IS NULL AND NEW.finished_at IS NOT NULL AND NEW.status IN ('succeeded', 'failed')
BEGIN
    INSERT INTO deployment_activity (environment_id, finished_at, status)
    VALUES (NEW.environment_id, NEW.finished_at, NEW.status);
    DELETE FROM deployment_activity WHERE finished_at <= unixepoch() * 1000 - 86400000;
END;
