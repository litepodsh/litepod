CREATE TABLE cloudflare_dns_zones (
    organization_id TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    zone_id TEXT NOT NULL,
    zone_name TEXT NOT NULL,
    encrypted_api_token TEXT NOT NULL,
    PRIMARY KEY (organization_id, zone_id)
);
