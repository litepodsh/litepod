use sqlx::Row;

use crate::{dtos::response::AppError, servers::model::IngressMode, state::state::SharedState};

/// Hosts served by a published container port rather than a Caddy route.
pub fn is_local(host: &str) -> bool {
    matches!(
        host.trim().to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

pub fn domain_url(host: &str, port: i64, https: bool) -> String {
    let scheme = if https { "https" } else { "http" };
    // Proxied application domains are always entered through Caddy's shared
    // public listeners (:80 or :443). Their stored port is the internal
    // container target, never a public URL port.
    if !is_local(host) {
        return format!("{scheme}://{host}");
    }
    let default_port = if https { 443 } else { 80 };
    // Bracket IPv6 literals so the port separator stays unambiguous.
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if port == default_port {
        format!("{scheme}://{host_part}")
    } else {
        format!("{scheme}://{host_part}:{port}")
    }
}

pub(super) fn check_host(host: &str) -> Result<(), AppError> {
    let host = host.trim();
    if host.is_empty() {
        return Err(AppError::ValidationError("Host is required".into()));
    }
    if host.len() > 253 {
        return Err(AppError::ValidationError("Host is too long".into()));
    }
    // Colons are allowed so IPv6 literals pass; a scheme is still rejected because `//` contains `/`.
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    {
        return Err(AppError::ValidationError("Host must contain only letters, digits, dots, hyphens, or colons — no scheme, path, or spaces".into()));
    }
    Ok(())
}

/// Suffixes that never resolve on the public internet.
const INTERNAL_SUFFIXES: &[&str] = &[
    "localhost",
    "local",
    "internal",
    "lan",
    "home",
    "corp",
    "intranet",
    "test",
    "invalid",
    "arpa",
];

/// A public DNS name worth looking up: dotted, valid labels, not an IP
/// literal and not an internal-only suffix.
pub(super) fn check_public_hostname(host: &str) -> Result<(), AppError> {
    let invalid =
        || AppError::ValidationError("Enter a public hostname such as app.example.com".into());
    if host.len() > 253 || host.parse::<std::net::IpAddr>().is_ok() {
        return Err(invalid());
    }
    let labels = host.split('.').collect::<Vec<_>>();
    let label_ok = |label: &&str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let tld = labels.last().copied().unwrap_or_default();
    if labels.len() < 2
        || !labels.iter().all(label_ok)
        || tld.chars().all(|c| c.is_ascii_digit())
        || INTERNAL_SUFFIXES.contains(&tld)
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn check_https(host: &str, https: bool) -> Result<(), AppError> {
    if https && is_local(host) {
        return Err(AppError::ValidationError("HTTPS is not available for local hosts — Caddy cannot issue a certificate for localhost".into()));
    }
    Ok(())
}

pub fn validate(state: &SharedState, host: &str, port: i64, https: bool) -> Result<(), AppError> {
    check_host(host)?;
    check_https(host, https)?;
    if !(1..=65_535).contains(&port) {
        return Err(AppError::ValidationError(
            "Port must be between 1 and 65535".into(),
        ));
    }
    // The configured range governs auto-generation only. A user picking a port
    // by hand may use any free one that is not claimed by infrastructure.
    if is_local(host) && state.reserved_ports.contains(&port) {
        return Err(AppError::ValidationError(format!(
            "Port {port} is reserved for infrastructure"
        )));
    }
    Ok(())
}

/// Public hostnames are an ingress capability of the selected server, not a property an organization
/// can opt into while creating a domain. This check runs before the row is written so a
/// private-only workload can never leave a stale central-Caddy route behind.
pub fn validate_domain_for_ingress(ingress_mode: IngressMode, host: &str) -> Result<(), AppError> {
    if !is_local(host) && !ingress_mode.allows_public_domains() {
        return Err(AppError::ValidationError(
            "This application is assigned to a private-only server and cannot use a public domain"
                .into(),
        ));
    }
    Ok(())
}

/// Caddy - central and edge alike - keys a site block by hostname, so two
/// domains that resolve to the same server with the same host adapt to two site
/// blocks for one address. Caddy then rejects the whole config ("ambiguous site
/// definition") and every later reload on that server fails. The `(host, port)`
/// unique index does not catch this: a Compose app fronting two container ports
/// of one service can legitimately hold two rows with the same host and
/// different ports. Reject that before the row is written.
///
/// Refuses a host that routes to Litepod's own control plane (the panel/API).
///
/// An application's maintenance site is served from whatever `Host` the visitor
/// sends (`handler::maintenance_site`), so if a tenant could register the panel
/// host as their domain, their uploaded HTML+JS would be served from the panel's
/// own origin and could act on a signed-in admin's session. The panel host is
/// the active server domain, or `PUBLIC_URL` when none is set; both are checked
/// so a tenant cannot claim whichever one is not currently active.
pub(super) async fn reject_reserved_host(state: &SharedState, host: &str) -> Result<(), AppError> {
    let host = host.trim().to_ascii_lowercase();
    // A local domain is a published port, never routed through the panel's Caddy,
    // so it cannot share the panel's origin (dev runs the panel on localhost too).
    if is_local(&host) {
        return Ok(());
    }
    let bases = [
        crate::handler::settings::public_base_url(state).await,
        state.public_url.clone(),
    ];
    let reserved = bases
        .iter()
        .filter_map(|base| url::Url::parse(base).ok())
        .filter_map(|url| url.host_str().map(str::to_ascii_lowercase))
        .any(|reserved_host| reserved_host == host);
    if reserved {
        return Err(AppError::ValidationError(
            "This hostname is reserved by Litepod's control plane and cannot be used for an application".into(),
        ));
    }
    Ok(())
}

/// An exact `(host, port, path)` duplicate is left to the unique index, which reports
/// it as a 409 conflict; this guard only fires for a *different* port on the same path.
pub(super) async fn reject_conflicting_public_host(
    state: &SharedState,
    server_id: &str,
    host: &str,
    port: i64,
    path: Option<&str>,
    exclude_domain_id: Option<&str>,
) -> Result<(), AppError> {
    if is_local(host) {
        return Ok(());
    }
    let conn = crate::git::repositories::db::get_conn(state).await;
    let rows = sqlx::query(
        "SELECT d.id FROM application_domains d \
         JOIN applications a ON a.id = d.application_id \
         WHERE d.host = ?1 AND d.port <> ?3 AND COALESCE(d.path, '') = COALESCE(?4, '') \
           AND COALESCE(d.server_id, a.server_id) = ?2",
    )
    .bind(host)
    .bind(server_id)
    .bind(port)
    .bind(path)
    .fetch_all(&conn)
    .await
    .map_err(|error| AppError::DatabaseError(error.to_string()))?;
    let conflict = rows.iter().any(|row| match row.try_get::<String, _>(0) {
        Ok(id) => exclude_domain_id != Some(id.as_str()),
        Err(_) => true,
    });
    if conflict {
        return Err(AppError::ValidationError(format!(
            "Another domain on this server already uses the host {host}; each public domain needs its own hostname"
        )));
    }
    Ok(())
}

/// What Caddy speaks to the application behind a domain.
pub const PROTOCOL_HTTP: &str = "http";
/// HTTP/2 cleartext (h2c) with streaming flushes, for gRPC servers.
pub const PROTOCOL_GRPC: &str = "grpc";

/// `HTTP`, ` grpc ` and the like to the stored value; `None` keeps the default.
pub fn normalize_protocol(raw: Option<&str>) -> Result<Option<&'static str>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    match raw.to_ascii_lowercase().as_str() {
        PROTOCOL_HTTP => Ok(Some(PROTOCOL_HTTP)),
        PROTOCOL_GRPC => Ok(Some(PROTOCOL_GRPC)),
        _ => Err(AppError::ValidationError(format!(
            "Unknown domain protocol `{raw}`: use `http` or `grpc`"
        ))),
    }
}

/// A gRPC domain is a whole host over HTTPS on a server whose routes live in a
/// Caddy JSON config (the main server or a private relay):
/// - gRPC clients reach Caddy over HTTP/2, which Caddy only offers with TLS.
/// - gRPC paths are `/package.Service/Method`; stripping a prefix breaks them.
/// - Public-edge servers render Caddyfile fragments that only speak HTTP/1.1.
pub fn validate_protocol(
    protocol: &str,
    https: bool,
    path: Option<&str>,
    ingress_mode: IngressMode,
) -> Result<(), AppError> {
    if protocol != PROTOCOL_GRPC {
        return Ok(());
    }
    if !https {
        return Err(AppError::ValidationError(
            "A gRPC domain needs HTTPS: gRPC clients reach it over HTTP/2 with TLS".into(),
        ));
    }
    if path.is_some() {
        return Err(AppError::ValidationError(
            "A gRPC domain cannot have a path: gRPC calls use `/package.Service/Method`".into(),
        ));
    }
    if matches!(ingress_mode, IngressMode::PublicEdge) {
        return Err(AppError::ValidationError(
            "gRPC domains are not available on public-edge servers yet".into(),
        ));
    }
    Ok(())
}

pub(super) async fn server_ingress_mode(
    state: &SharedState,
    server_id: &str,
) -> Result<IngressMode, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let row = sqlx::query("SELECT ingress_mode FROM servers WHERE id = ?1")
        .bind(server_id)
        .fetch_optional(&conn)
        .await
        .map_err(|error| AppError::DatabaseError(error.to_string()))?
        .ok_or(AppError::ApplicationNotFound)?;
    let ingress_mode: String = row
        .try_get(0)
        .map_err(|error| AppError::DatabaseError(error.to_string()))?;
    ingress_mode.parse::<IngressMode>()
}

pub(super) async fn validate_domain_for_application(
    state: &SharedState,
    server_id: &str,
    host: &str,
) -> Result<(), AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let row = sqlx::query("SELECT ingress_mode FROM servers WHERE id = ?1")
        .bind(server_id)
        .fetch_optional(&conn)
        .await
        .map_err(|error| AppError::DatabaseError(error.to_string()))?
        .ok_or(AppError::ApplicationNotFound)?;
    let ingress_mode: String = row
        .try_get(0)
        .map_err(|error| AppError::DatabaseError(error.to_string()))?;
    let ingress_mode = ingress_mode.parse::<IngressMode>()?;
    validate_domain_for_ingress(ingress_mode, host)
}

/// `/API/` becomes `/api`; empty or `/` is the host's root (`None`). Lowercased because
/// Caddy's path matcher ignores case, so `/api` and `/API` would be one route. Each
/// segment is a plain URL token, so the prefix is safe inside a Caddy matcher and rewrite.
pub(super) fn normalize_path(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let path = raw.unwrap_or_default().trim();
    let path = path.strip_suffix('/').unwrap_or(path);
    if path.is_empty() {
        return Ok(None);
    }
    let segment_ok = |segment: &str| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '~' | '-'))
    };
    match path.strip_prefix('/') {
        Some(rest) if path.len() <= 200 && rest.split('/').all(segment_ok) => {
            Ok(Some(path.to_ascii_lowercase()))
        }
        _ => Err(AppError::ValidationError(
            "Path must look like /api: letters, digits, - . _ ~ separated by /".into(),
        )),
    }
}

/// HTTPS of the host's root domain, which a path domain inherits: Caddy keys the
/// listener, SNI and certificate by host, so only the root owns them.
pub(super) async fn path_domain_https(
    state: &SharedState,
    application_id: &str,
    server_id: &str,
    host: &str,
    exclude_domain_id: Option<&str>,
) -> Result<bool, AppError> {
    if is_local(host) {
        return Err(AppError::ValidationError(
            "Paths are not available for local hosts".into(),
        ));
    }
    // Edge servers write one Caddyfile site block per host; a second route there is ambiguous.
    if !super::caddy_sync::application_uses_local_caddy(state, application_id).await? {
        return Err(AppError::ValidationError(
            "Path routing is only available on the main server for now".into(),
        ));
    }
    let conn = crate::git::repositories::db::get_conn(state).await;
    let row = sqlx::query(
        "SELECT d.https FROM application_domains d \
         JOIN applications a ON a.id = d.application_id \
         WHERE d.host = ?1 AND d.path IS NULL AND d.id <> COALESCE(?3, '') \
           AND COALESCE(d.server_id, a.server_id) = ?2",
    )
    .bind(host)
    .bind(server_id)
    .bind(exclude_domain_id)
    .fetch_optional(&conn)
    .await
    .map_err(|error| AppError::DatabaseError(error.to_string()))?
    .ok_or_else(|| {
        AppError::ValidationError(format!(
            "Add {host} without a path first; path domains use its HTTPS settings"
        ))
    })?;
    Ok(row
        .try_get::<i64, _>(0)
        .map_err(|error| AppError::DatabaseError(error.to_string()))?
        != 0)
}

/// A root cannot go away (delete, rename, move, gain a path) while path domains
/// still hang off its host, or they would keep a route with no TLS owner.
pub(super) async fn reject_orphaning_paths(
    state: &SharedState,
    server_id: &str,
    host: &str,
) -> Result<(), AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT d.path FROM application_domains d \
         JOIN applications a ON a.id = d.application_id \
         WHERE d.host = ?1 AND d.path IS NOT NULL \
           AND COALESCE(d.server_id, a.server_id) = ?2 ORDER BY d.path",
    )
    .bind(host)
    .bind(server_id)
    .fetch_all(&conn)
    .await
    .map_err(|error| AppError::DatabaseError(error.to_string()))?;
    if paths.is_empty() {
        return Ok(());
    }
    Err(AppError::ValidationError(format!(
        "Remove the path domains of {host} first: {}",
        paths.join(", ")
    )))
}
