-- What Caddy speaks to the application behind a domain. `http` is HTTP/1.1 (every
-- domain until now); `grpc` is HTTP/2 cleartext (h2c) with streaming flushes, for
-- gRPC servers. gRPC domains need HTTPS (clients reach Caddy over h2 with TLS) and
-- have no path prefix (gRPC routes are `/package.Service/Method`).
ALTER TABLE application_domains ADD COLUMN protocol TEXT NOT NULL DEFAULT 'http';
