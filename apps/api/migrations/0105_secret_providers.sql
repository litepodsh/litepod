CREATE TABLE secret_providers (
    id TEXT PRIMARY KEY NOT NULL,
    organization_id TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    alias TEXT NOT NULL,
    config TEXT NOT NULL,
    UNIQUE (organization_id, alias)
);

CREATE TABLE secret_provider_grants (
    provider_id TEXT NOT NULL REFERENCES secret_providers(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    environment_id TEXT REFERENCES environments(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX idx_secret_provider_grants_project
    ON secret_provider_grants(provider_id, project_id) WHERE environment_id IS NULL;
CREATE UNIQUE INDEX idx_secret_provider_grants_environment
    ON secret_provider_grants(provider_id, project_id, environment_id) WHERE environment_id IS NOT NULL;
