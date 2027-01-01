# Git Compose domains Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Route app.example.com to web:3000 and api.example.com to backend:8080 in one Git Compose deployment.

**Architecture:** Resolve domain IDs through the existing Compose proxy route table. Share a typed ingress override between local and remote providers, and use the same container naming rule on deployment and Caddy reconciliation. Keep HTTPS and the existing domain form.

**Tech Stack:** Rust, axum, SQLite, Podman Compose, Caddy, Svelte 5.

**Spec:** https://github.com/litepodsh/litepod/issues/55

## Global Constraints

Preserve the public service fallback, private services, isolated releases, access checks and existing standalone Compose behavior. No new dependencies or migrations. Use backend as the service name because api is reserved by Litepod. Remote services require distinct container ports.

## Review Focus

- Existing domains still work without a proxy route.
- A deleted service fails validation before promotion.
- Two domains on one service share a loopback port.
- A private service never joins the proxy automatically.
- A failed domain write cannot leave a route to another service.

### Task 1: Build the shared routing model

Files under apps/api/src/deployment: compose/ingress.rs, compose/mod.rs, compose_standalone/overrides.rs, git/compose.rs and domains/caddy_sync.rs.

- [x] Test web:3000 fallback, backend:8080, duplicate bindings and missing services in git/compose.rs.
- [x] Implement IngressOverride and Git routing using RouteTarget and ComposeProxyRouteDto. Keep the public container suffix and reuse the naming rule in caddy_target.
- [x] Run `just --justfile apps/Justfile api-test compose` and check private network and loopback tests.

### Task 2: Save and resolve the route

Files under apps/api/src: handler/compose.rs, handler/deployments.rs, deployment/compose/proxy_routes.rs and deployment/domains/{crud,tests}.rs.

- [x] Test explicit and implicit routes on a running Git application and invalid writes.
- [x] Read only catalog metadata from the checkout, validate service membership and store the optional route with the domain transaction. Restore the previous target on failure. Flag new services for redeploy.
- [x] Run `just --justfile apps/Justfile api-test deployment::domains`.

### Task 3: Use the existing service selector

Files under apps/ui/src: application +page.svelte, lib/components/projects/application-domains-tab.svelte and lib/clients/project-client.ts.

- [x] Load the Git catalog and saved routes on the domains tab. Default unassigned domains to the public service. Keep volume options unchanged.
- [x] Check new and edited destinations, client serialization and the redeploy prompt using `just --justfile apps/Justfile ui-check` and focused UI tests.
- [x] Review the diff and run `git diff --check`.

## Verification

- `just --justfile apps/Justfile api-test "-- compose deployment::domains servers::ingress"` passed 171 tests.
- `just --justfile apps/Justfile ui-test application-domains-tab domain-form-dialog project-client application-tab-loaders` passed 34 tests.
- `just --justfile apps/Justfile ui-check` reported no errors and one unrelated CSS warning.
- The selector uses the checked-out repository. Before the first checkout it offers the public service. A new destination may require redeployment.
- Live Podman, DNS and HTTPS were outside the automated test run.
