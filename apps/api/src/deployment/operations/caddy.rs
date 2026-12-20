use super::super::{basic_auth, domains, maintenance};

use crate::{dtos::response::AppError, state::state::SharedState};

/// `container_port` is the port Caddy dials inside the container, which a
/// domain may override. When `https` is set this also opens the `:443`
/// listener, adds a TLS connection policy for `hostname`, and enables Caddy's
/// automatic HTTPS (certificate issuance) for that host; the HTTP->HTTPS
/// redirect comes from `http_redirect`. Posting a single route via `/config/.../routes` (the old
/// approach) skips all of that — Caddyfile adaptation normally wires it up,
/// but raw JSON posted straight to the admin API does not, so HTTPS domains
/// had no TLS listener anywhere and every browser saw ERR_SSL_PROTOCOL_ERROR.
///
/// If the domain is in the application's basicauth protected set, an
/// `authentication` handler is prepended to the route's handle chain. The
/// accounts come from `basic_auth::load_payload_for_domain`.
pub(crate) async fn caddy_route(
    state: &SharedState,
    id: &str,
    hostname: &str,
    path: Option<&str>,
    container_name: &str,
    container_port: i64,
    https: bool,
) -> Result<(), AppError> {
    // The Caddy `@id` for an application domain is `litepod-route-<domain_id>`.
    // Strip the prefix back off so we can ask basic_auth about the domain.
    let domain_id = id.strip_prefix("litepod-route-").unwrap_or(id);
    let payload = basic_auth::load_payload_for_domain(state, domain_id).await?;
    let maintenance = maintenance::load_payload_for_domain(state, domain_id).await?;
    let grpc = domains::is_grpc(state, domain_id).await?;
    let certificate = crate::deployment::certificates::load(state, id).await?;
    edit_caddy_config(state, |config| {
        apply_app_domain_to_config(
            config,
            id,
            hostname,
            path,
            container_name,
            container_port,
            https,
            grpc,
            payload.as_ref(),
            maintenance.as_ref(),
        )?;
        if path.is_some() {
            return Ok(());
        }
        crate::deployment::certificates::apply(config, id, hostname, https, &certificate, None)
    })
    .await
}

/// Changes all application upstreams in one Caddy load, preserving TLS and auth.
pub(crate) async fn caddy_application_routes(
    state: &SharedState,
    application_id: &str,
    targets: &[(String, String, i64)],
) -> Result<(), AppError> {
    let mut prepared = Vec::new();
    for (domain_id, container, port) in targets {
        let domain = domains::get(state, application_id, domain_id).await?;
        if domain.is_local {
            continue;
        }
        let id = domains::route_id(domain_id);
        let auth = basic_auth::load_payload_for_domain(state, domain_id).await?;
        // A deploy replaces the upstream, never the page: an application in
        // maintenance stays in maintenance through its own rollout.
        let maintenance = maintenance::load_payload_for_domain(state, domain_id).await?;
        let certificate = crate::deployment::certificates::load(state, &id).await?;
        prepared.push((domain, id, container, port, auth, maintenance, certificate));
    }
    edit_caddy_config(state, |config| {
        for (domain, id, container, port, auth, maintenance, certificate) in prepared {
            apply_app_domain_to_config(
                config,
                &id,
                &domain.host,
                domain.path.as_deref(),
                container,
                *port,
                domain.https,
                domain.protocol == domains::PROTOCOL_GRPC,
                auth.as_ref(),
                maintenance.as_ref(),
            )?;
            if domain.path.is_some() {
                continue;
            }
            crate::deployment::certificates::apply(
                config,
                &id,
                &domain.host,
                domain.https,
                &certificate,
                None,
            )?;
        }
        Ok(())
    })
    .await
}

/// Re-runs `caddy_route` for a single domain. Used by `basic_auth` after
/// enabled/realm/users/protected set changes, because the authentication
/// handler is part of the route handle chain and must be re-pushed when any
/// of those change. Best-effort: logs and continues on Caddy failure so the
/// DB write that triggered this still succeeds.
pub(crate) async fn reconcile_caddy_basicauth(state: &SharedState, domain_id: &str) {
    if let Err(error) = reconcile_domain_route(state, domain_id).await {
        tracing::warn!(
            domain_id,
            %error,
            "could not reconcile the route after a basicauth change"
        );
    }
}

/// Rebuilds one domain's route from the database, which is where basic auth and
/// maintenance mode live. Same work as `reconcile_caddy_basicauth`, but a failure
/// is returned: maintenance mode is often switched on to hide an application,
/// and "saved" must not mean "still public".
///
/// A domain with nothing to route to (container not running, no endpoint yet)
/// is `Ok`: no route exists to change, and the one written when the application
/// comes up reads the same database.
pub(crate) async fn reconcile_domain_route(
    state: &SharedState,
    domain_id: &str,
) -> Result<(), AppError> {
    let domain = domains::get_by_id(state, domain_id).await?;
    // A remote application's routes live on its server, not in the central
    // Caddy: the edge fragment (or private-relay route) is rebuilt from the
    // database, which now carries the authentication block.
    if !domain.is_local
        && !domains::application_uses_local_caddy(state, &domain.application_id).await?
    {
        return crate::servers::ingress::sync_domain(state, &domain).await;
    }
    let Some((container_name, container_port)) =
        domains::caddy_target(state, &domain.application_id, &domain).await?
    else {
        return Ok(());
    };
    caddy_route(
        state,
        &route_id_from_domain(domain_id),
        &domain.host,
        domain.path.as_deref(),
        &container_name,
        container_port,
        domain.https,
    )
    .await
}

pub(super) fn route_id_from_domain(domain_id: &str) -> String {
    format!("litepod-route-{domain_id}")
}

// One central Caddy per API process. All writers, including settings and recovery,
// must serialize their GET/mutate/POST so concurrent deploys cannot lose routes.
// ponytail: process-wide lock; use per-proxy locks if one process manages multiple Caddies.
static CADDY_CONFIG_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Read the live Caddy admin config, let `mutate` edit the JSON tree in place,
/// then load it back. Every route change litepod makes to the central Caddy —
/// app domains, manual routes, orphan pruning — goes through this one
/// GET-`/config/` → mutate → POST-`/load` round trip.
pub(crate) async fn edit_caddy_config<F>(state: &SharedState, mutate: F) -> Result<(), AppError>
where
    F: FnOnce(&mut serde_json::Value) -> Result<(), AppError>,
{
    let _guard = CADDY_CONFIG_LOCK.lock().await;
    edit_caddy_config_unlocked(state, mutate).await
}

// The caller must hold CADDY_CONFIG_LOCK, including while reading recovery inputs.
async fn edit_caddy_config_unlocked<F>(state: &SharedState, mutate: F) -> Result<(), AppError>
where
    F: FnOnce(&mut serde_json::Value) -> Result<(), AppError>,
{
    let (client, base) = crate::deployment::caddy_admin::client(
        &state.caddy_admin_url,
        Some(std::time::Duration::from_secs(10)),
    )
    .map_err(AppError::InternalError)?;
    let response = client
        .get(format!("{base}/config/"))
        .send()
        .await
        .map_err(|e| AppError::InternalError(format!("Could not reach Caddy admin API: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::InternalError(format!(
            "Caddy returned {}",
            response.status()
        )));
    }
    let mut config: serde_json::Value = response
        .json()
        .await
        .map_err(|e| AppError::InternalError(format!("Invalid Caddy configuration: {e}")))?;
    // Read before the edit; if it fails the error pages stay as they are rather
    // than blocking a route change.
    let error_pages = crate::deployment::error_page::load(state)
        .await
        .inspect_err(|error| tracing::warn!(%error, "could not read error page settings"))
        .ok();
    let redirect_opt_outs = crate::deployment::http_redirect::load_opt_outs(state)
        .await
        .inspect_err(|error| tracing::warn!(%error, "could not read HTTPS redirect settings"))
        .ok();
    let previous = config.clone();
    mutate(&mut config)?;
    if let Some(pages) = &error_pages {
        crate::deployment::error_page::sync(&mut config, pages);
    }
    // After the error pages: the HTTP server copies srv0's routes and errors.
    if let Some(opt_outs) = &redirect_opt_outs {
        crate::deployment::http_redirect::sync(&mut config, opt_outs);
    }
    // Request analytics; this round trip runs every 30s (route recovery), so a restarted
    // Caddy gets its access log back without a separate job.
    if let Some(dial) = crate::metrics_history::requests::access_log_dial() {
        crate::metrics_history::requests::ensure_access_log(&mut config, dial);
    }
    if config == previous {
        return Ok(());
    }
    let response = client
        .post(format!("{base}/load"))
        .json(&config)
        .send()
        .await
        .map_err(|e| {
            AppError::InternalError(format!("Could not apply Caddy configuration: {e}"))
        })?;
    if !response.status().is_success() {
        let status = response.status();
        return Err(AppError::InternalError(format!(
            "Caddy rejected route update ({status}); inspect the Caddy service logs"
        )));
    }
    Ok(())
}

/// Retry after slow boots, transient proxy failures and independent Caddy restarts.
/// This repairs ingress only: it never starts containers or removes existing routes.
pub(crate) fn spawn_caddy_recovery(state: SharedState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            if let Err(error) = recover_missing_caddy_routes(&state).await {
                tracing::warn!(%error, "Caddy route recovery failed; will retry");
            }
        }
    });
}

pub(crate) async fn recover_missing_caddy_routes(state: &SharedState) -> Result<(), AppError> {
    let _guard = CADDY_CONFIG_LOCK.lock().await;
    let settings = crate::handler::settings::load(state).await?;
    let mut apps = Vec::new();
    for route in domains::expected_routes(state).await? {
        if route.dial.is_some() {
            // Restore the authentication handler along with the route, never a
            // temporarily public proxy for an application protected by basic auth.
            let auth = basic_auth::load_payload_for_domain(state, &route.domain_id).await?;
            let maintenance = maintenance::load_payload_for_domain(state, &route.domain_id).await?;
            let grpc = domains::is_grpc(state, &route.domain_id).await?;
            let certificate = crate::deployment::certificates::load(state, &route.route_id).await?;
            apps.push((route, auth, maintenance, grpc, certificate));
        }
    }
    let manual = super::super::manual_routes::list_all(state).await?;
    edit_caddy_config_unlocked(state, |config| {
        if let Some(host) = &settings.domain
            && (!route_present(config, "litepod-server-domain", host, settings.https)
                || !crate::deployment::certificates::matches_config(
                    config,
                    "litepod-server-domain",
                    settings.https,
                    &settings.certificate,
                ))
        {
            crate::handler::settings::apply_server_domain_to_config(
                config,
                &settings,
                &state.caddy_server_upstream,
            )?;
        }
        for (route, auth, maintenance, grpc, certificate) in &apps {
            // A path route owns no TLS: its root's entry checks and restores that.
            if route_present(
                config,
                &route.route_id,
                &route.host,
                route.https && route.path.is_none(),
            ) && (route.path.is_some()
                || crate::deployment::certificates::matches_config(
                    config,
                    &route.route_id,
                    route.https,
                    certificate,
                ))
            {
                continue;
            }
            let Some((container, port)) =
                route.dial.as_deref().and_then(|dial| dial.rsplit_once(':'))
            else {
                continue;
            };
            let port = port
                .parse::<i64>()
                .map_err(|error| AppError::InternalError(error.to_string()))?;
            apply_app_domain_to_config(
                config,
                &route.route_id,
                &route.host,
                route.path.as_deref(),
                container,
                port,
                route.https,
                *grpc,
                auth.as_ref(),
                maintenance.as_ref(),
            )?;
            if route.path.is_some() {
                continue;
            }
            crate::deployment::certificates::apply(
                config,
                &route.route_id,
                &route.host,
                route.https,
                certificate,
                None,
            )?;
        }
        for route in &manual {
            let id = super::super::manual_routes::route_id(&route.id);
            if !route_present(config, &id, &route.host, route.https) {
                super::super::manual_routes::apply_manual_route_to_config(config, route)?;
            }
        }
        Ok(())
    })
    .await
}

pub(super) fn route_present(config: &serde_json::Value, id: &str, host: &str, https: bool) -> bool {
    let has_route = config
        .pointer("/apps/http/servers/srv0/routes")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|routes| routes.iter().any(|route| route["@id"] == id));
    if !has_route || !https {
        return has_route;
    }
    let has_listener = config
        .pointer("/apps/http/servers/srv0/listen")
        .and_then(serde_json::Value::as_array)
        // Socket-activated installs serve HTTPS on the inherited `fd/4`, never `:443`.
        .is_some_and(|listeners| {
            listeners
                .iter()
                .any(|listener| listener == ":443" || listener == "fd/4")
        });
    let has_sni = config
        .pointer("/apps/http/servers/srv0/tls_connection_policies")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|policies| {
            policies.iter().any(|policy| {
                policy
                    .pointer("/match/sni")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|names| names.iter().any(|name| name == host))
            })
        });
    let has_automation = config
        .pointer("/apps/tls/automation/policies")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|policies| {
            policies.iter().any(|policy| {
                policy["subjects"]
                    .as_array()
                    .is_some_and(|names| names.iter().any(|name| name == host))
            })
        });
    let tag = format!("{id}-certificate");
    let has_custom = config
        .pointer("/apps/tls/certificates/load_pem")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|certificates| {
            certificates.iter().any(|certificate| {
                certificate["tags"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|value| value == &tag))
            })
        });
    has_listener && has_sni && (has_automation || has_custom)
}

/// The proxy to an application. gRPC needs HTTP/2 to the upstream, which for a
/// plaintext container is h2c, and every frame flushed as it comes so streams
/// are not buffered.
pub(crate) fn upstream_handle(dial: &str, grpc: bool) -> serde_json::Value {
    let mut handle = serde_json::json!({
        "handler": "reverse_proxy",
        "upstreams": [{ "dial": dial }]
    });
    if grpc {
        handle["transport"] = serde_json::json!({ "protocol": "http", "versions": ["h2c", "2"] });
        handle["flush_interval"] = serde_json::json!(-1);
    }
    handle
}

/// A gRPC "trailers-only" answer with status UNAVAILABLE (14): what a gRPC
/// client understands where a browser would get an HTML page.
pub(crate) fn grpc_unavailable_handle(message: &str) -> serde_json::Value {
    serde_json::json!({
        "handler": "static_response",
        "status_code": "200",
        "headers": {
            "Content-Type": ["application/grpc"],
            "Grpc-Status": ["14"],
            "Grpc-Message": [message.replace(' ', "%20")],
        },
    })
}

/// Whether a route's proxy speaks gRPC (see [`upstream_handle`]).
pub(crate) fn is_grpc_route(route: &serde_json::Value) -> bool {
    route["handle"].as_array().is_some_and(|handles| {
        handles.iter().any(|handle| {
            handle["transport"]["versions"]
                .as_array()
                .is_some_and(|versions| versions.iter().any(|version| version == "h2c"))
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_app_domain_to_config(
    config: &mut serde_json::Value,
    id: &str,
    hostname: &str,
    path: Option<&str>,
    container_name: &str,
    container_port: i64,
    https: bool,
    grpc: bool,
    basicauth: Option<&basic_auth::BasicAuthPayload>,
    maintenance: Option<&maintenance::MaintenancePayload>,
) -> Result<(), AppError> {
    let tls_policy_id = format!("{id}-tls");
    let apps = config
        .as_object_mut()
        .and_then(|root| root.get_mut("apps"))
        .and_then(serde_json::Value::as_object_mut)
        .ok_or_else(|| AppError::InternalError("Caddy configuration has no apps section".into()))?;
    let http = apps
        .entry("http")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::InternalError("Caddy HTTP app is invalid".into()))?;
    let servers = http
        .entry("servers")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::InternalError("Caddy HTTP servers are invalid".into()))?;
    let server = servers
        .entry("srv0")
        .or_insert_with(|| serde_json::json!({ "listen": [":80"], "routes": [] }))
        .as_object_mut()
        .ok_or_else(|| AppError::InternalError("Caddy srv0 is invalid".into()))?;

    // While a Railpack-built page serves the domain, an `errors` route on the same
    // host covers the companion dying behind it. Any other state removes it.
    let errors_id = maintenance::errors_route_id(id);
    let has_errors_id = |route: &serde_json::Value| {
        route.get("@id").and_then(serde_json::Value::as_str) == Some(errors_id.as_str())
    };
    let mut errors_slot = None;
    if let Some(errors) = server
        .get_mut("errors")
        .and_then(|errors| errors.get_mut("routes"))
        .and_then(serde_json::Value::as_array_mut)
    {
        errors_slot = take_matching(errors, has_errors_id);
    }
    // shortcut: no companion-death fallback on path routes, add a path matcher to errors_route if users hit it
    // A gRPC client cannot read an HTML page: maintenance answers it with a gRPC status instead.
    if let Some(page) =
        maintenance.filter(|page| page.companion.is_some() && path.is_none() && !grpc)
    {
        let errors = server
            .entry("errors")
            .or_insert_with(|| serde_json::json!({ "routes": [] }))
            .as_object_mut()
            .ok_or_else(|| AppError::InternalError("Caddy errors config is invalid".into()))?
            .entry("routes")
            .or_insert_with(|| serde_json::json!([]))
            .as_array_mut()
            .ok_or_else(|| AppError::InternalError("Caddy error routes are invalid".into()))?;
        let index = errors_slot.unwrap_or(errors.len()).min(errors.len());
        errors.insert(index, maintenance::errors_route(id, hostname, page));
    }
    let routes = server
        .entry("routes")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or_else(|| AppError::InternalError("Caddy routes are invalid".into()))?;
    let slot = take_matching(routes, |route| {
        route.get("@id").and_then(serde_json::Value::as_str) == Some(id)
    });
    // Caddy evaluates handlers in array order. When basicauth is enabled the
    // `authentication` handler must run before the `reverse_proxy` so the
    // upstream is never dialed for an unauthenticated request. When disabled
    // we emit just the proxy handle so older routes with a stale auth handler
    // get cleaned up.
    let mut handles = Vec::with_capacity(2);
    if maintenance.is_some() && grpc {
        handles.push(grpc_unavailable_handle(
            "The application is in maintenance mode",
        ));
    } else if let Some(page) = maintenance {
        // Everyone sees the page: no authentication challenge, and the upstream
        // is never dialed, so the application can be restarted behind it.
        handles.extend(maintenance::response_handles(page));
    } else {
        if let Some(payload) = basicauth {
            handles.push(basic_auth::authentication_handle(payload)?);
        }
        if let Some(path) = path {
            handles.push(serde_json::json!({ "handler": "rewrite", "strip_path_prefix": path }));
        }
        handles.push(upstream_handle(
            &format!("{container_name}:{container_port}"),
            grpc,
        ));
    }
    // Caddy evaluates routes in order. The bootstrap Caddyfile installs
    // litepod's catch-all UI/API proxy first, so application host routes must be
    // prepended or they will never be reached. A route that already exists keeps
    // its slot: moving it to the front on every reconcile flips the order of two
    // relay routes back and forth, the config never compares equal, and each
    // `/load` makes Caddy drop every open WebSocket (terminals cut every 30s).
    let mut matcher = serde_json::json!({ "host": [hostname] });
    if let Some(path) = path {
        matcher["path"] = serde_json::json!([path, format!("{path}/*")]);
    }
    routes.insert(
        slot.unwrap_or(0).min(routes.len()),
        serde_json::json!({
            "@id": id,
            "match": [matcher],
            "handle": handles,
            "terminal": true
        }),
    );
    sort_path_routes_first(routes);
    if path.is_some() {
        // The host's root owns the listener, SNI, HTTPS skip list and TLS policy.
        return Ok(());
    }

    // Raw JSON posted to the admin API skips Caddyfile-to-JSON adaptation, so
    // the :443 listener and TLS connection policy have to be added by hand or
    // Caddy never negotiates TLS on the domain.
    let listen = server
        .entry("listen")
        .or_insert_with(|| serde_json::json!([":80"]))
        .as_array_mut()
        .ok_or_else(|| AppError::InternalError("Caddy listen addresses are invalid".into()))?;
    let inherited = crate::deployment::caddy_admin::inherits_sockets(listen);
    if https && !inherited && !listen.iter().any(|addr| addr == ":443") {
        listen.push(serde_json::Value::String(":443".into()));
    }
    crate::deployment::caddy_admin::adapt_inherited_sockets(server, https);

    let conn_policies = server
        .entry("tls_connection_policies")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or_else(|| {
            AppError::InternalError("Caddy TLS connection policies are invalid".into())
        })?;
    let slot = take_matching(conn_policies, |policy| {
        policy
            .get("match")
            .and_then(|m| m.get("sni"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|values| values.iter().any(|value| value.as_str() == Some(hostname)))
    });
    if https {
        let index = slot.unwrap_or(conn_policies.len()).min(conn_policies.len());
        conn_policies.insert(index, serde_json::json!({ "match": { "sni": [hostname] } }));
    }

    // The HTTP->HTTPS redirect is not Caddy's: `http_redirect` writes it.
    let automatic_https = server
        .entry("automatic_https")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::InternalError("Caddy automatic HTTPS is invalid".into()))?;
    automatic_https.remove("disable");
    let skipped_hosts = automatic_https
        .entry("skip")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or_else(|| AppError::InternalError("Caddy HTTPS skip list is invalid".into()))?;
    let slot = take_matching(skipped_hosts, |host| host.as_str() == Some(hostname));
    if !https {
        let index = slot.unwrap_or(skipped_hosts.len()).min(skipped_hosts.len());
        skipped_hosts.insert(index, serde_json::Value::String(hostname.into()));
    }
    let remove_automatic_https = automatic_https.is_empty()
        || (automatic_https.len() == 1
            && automatic_https
                .get("skip")
                .is_some_and(|value| value.as_array().is_some_and(Vec::is_empty)));
    if remove_automatic_https {
        server.remove("automatic_https");
    }

    let tls = apps
        .entry("tls")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::InternalError("Caddy TLS app is invalid".into()))?;
    let automation = tls
        .entry("automation")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::InternalError("Caddy TLS automation is invalid".into()))?;
    let policies = automation
        .entry("policies")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or_else(|| AppError::InternalError("Caddy TLS policies are invalid".into()))?;
    // Drop our previous policy for this route AND any other policy that already
    // claims this host. Caddy refuses to load a config with two automation
    // policies matching the same host ("cannot apply more than one automation
    // policy to host: …"), so a stale policy left by an earlier delete would
    // otherwise wedge every future `/load`.
    let slot = take_matching(policies, |policy| {
        let same_id =
            policy.get("@id").and_then(serde_json::Value::as_str) == Some(tls_policy_id.as_str());
        let claims_host = policy
            .get("subjects")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|subjects| subjects.iter().any(|s| s.as_str() == Some(hostname)));
        same_id || claims_host
    });
    if https {
        policies.insert(
            slot.unwrap_or(0).min(policies.len()),
            serde_json::json!({ "@id": tls_policy_id, "subjects": [hostname] }),
        );
    }
    Ok(())
}

/// Removes an app domain's route and every piece of Caddy config `caddy_route`
/// added for it (TLS policy, connection policy, automatic-HTTPS skip entry).
/// Leaves the shared `:443` listener in place since other domains may still
/// need it.
pub(crate) async fn remove_caddy_route_config(
    state: &SharedState,
    id: &str,
    hostname: &str,
) -> Result<(), AppError> {
    // Best-effort: a transient Caddy outage must not block a domain delete; the
    // next reconcile or an orphan prune clears a route left behind.
    let _ = edit_caddy_config(state, |config| {
        apply_app_domain_removal_to_config(config, id, hostname)
    })
    .await;
    Ok(())
}

/// Rebuilds the live Caddy config keeping only the litepod-owned routes / TLS
/// policies whose id is in `keep_route_ids` (plus everything litepod does not
/// own). This is the console's "Prune orphans" button: it clears routes and TLS
/// automation policies left behind by a deleted application — the state that
/// makes every subsequent `/load` fail with "cannot apply more than one
/// automation policy to host". Returns the number of `srv0` routes dropped.
pub async fn prune_orphaned_caddy_config(
    state: &SharedState,
    keep_route_ids: &std::collections::HashSet<String>,
    keep_hosts: &std::collections::HashSet<String>,
) -> Result<usize, AppError> {
    let mut dropped = 0usize;
    edit_caddy_config(state, |config| {
        dropped = prune_orphans_in_config(config, keep_route_ids, keep_hosts);
        Ok(())
    })
    .await?;
    Ok(dropped)
}

pub(super) fn prune_orphans_in_config(
    config: &mut serde_json::Value,
    keep_route_ids: &std::collections::HashSet<String>,
    keep_hosts: &std::collections::HashSet<String>,
) -> usize {
    let is_ours = |id: &str| {
        id.starts_with("litepod-route-")
            || id.starts_with("litepod-manual-")
            || id.starts_with("litepod-server-domain")
    };
    let route_hosts = |route: &serde_json::Value| -> Vec<String> {
        route
            .get("match")
            .and_then(serde_json::Value::as_array)
            .map(|matchers| {
                matchers
                    .iter()
                    .filter_map(|m| m.get("host").and_then(serde_json::Value::as_array))
                    .flatten()
                    .filter_map(|h| h.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };

    let mut dropped = 0usize;
    let mut dropped_hosts: std::collections::HashSet<String> = std::collections::HashSet::new();

    if let Some(server) = config
        .pointer_mut("/apps/http/servers/srv0")
        .and_then(serde_json::Value::as_object_mut)
    {
        if let Some(routes) = server
            .get_mut("routes")
            .and_then(serde_json::Value::as_array_mut)
        {
            routes.retain(|route| {
                let keep = match route.get("@id").and_then(serde_json::Value::as_str) {
                    Some(id) if is_ours(id) => keep_route_ids.contains(id),
                    _ => true,
                };
                if !keep {
                    dropped += 1;
                    dropped_hosts.extend(route_hosts(route));
                }
                keep
            });
        }
        if let Some(errors) = server
            .get_mut("errors")
            .and_then(|errors| errors.get_mut("routes"))
            .and_then(serde_json::Value::as_array_mut)
        {
            errors.retain(
                |route| match route.get("@id").and_then(serde_json::Value::as_str) {
                    Some(id) => match id.strip_suffix("-maint-errors") {
                        Some(base) => keep_route_ids.contains(base),
                        None => true,
                    },
                    None => true,
                },
            );
        }
        // Only prune host-keyed entries for hosts that lost their route and are
        // not still claimed by something we keep.
        dropped_hosts.retain(|host| !keep_hosts.contains(host));
        if let Some(conn) = server
            .get_mut("tls_connection_policies")
            .and_then(serde_json::Value::as_array_mut)
        {
            conn.retain(|policy| {
                policy
                    .get("match")
                    .and_then(|m| m.get("sni"))
                    .and_then(serde_json::Value::as_array)
                    .is_none_or(|snis| {
                        !snis
                            .iter()
                            .any(|s| s.as_str().is_some_and(|h| dropped_hosts.contains(h)))
                    })
            });
        }
        if let Some(skip) = server
            .get_mut("automatic_https")
            .and_then(|value| value.get_mut("skip"))
            .and_then(serde_json::Value::as_array_mut)
        {
            skip.retain(|h| h.as_str().is_none_or(|h| !dropped_hosts.contains(h)));
        }
    }

    if let Some(policies) = config
        .pointer_mut("/apps/tls/automation/policies")
        .and_then(serde_json::Value::as_array_mut)
    {
        policies.retain(|policy| {
            let Some(id) = policy.get("@id").and_then(serde_json::Value::as_str) else {
                return true;
            };
            if !id.starts_with("litepod-") {
                return true;
            }
            let base = id.strip_suffix("-tls").unwrap_or(id);
            keep_route_ids.contains(base) || keep_route_ids.contains(id)
        });
    }

    dropped
}

/// Longest path prefix first, so `/api/v2` wins over `/api` and both over the
/// host's root. Stable: routes without a path keep their relative order.
/// Removes every entry `matches` accepts and returns where the first one sat,
/// so a re-apply puts an unchanged entry back in the same place. Re-adding at
/// the front or back instead reorders entries of different routes on each
/// reconcile, the config never compares equal, and every `/load` makes Caddy
/// drop all open WebSockets.
fn take_matching(
    list: &mut Vec<serde_json::Value>,
    matches: impl Fn(&serde_json::Value) -> bool,
) -> Option<usize> {
    let index = list.iter().position(&matches);
    list.retain(|entry| !matches(entry));
    index
}

fn sort_path_routes_first(routes: &mut [serde_json::Value]) {
    routes.sort_by_key(|route| {
        std::cmp::Reverse(
            route
                .pointer("/match/0/path/0")
                .and_then(serde_json::Value::as_str)
                .map_or(0, str::len),
        )
    });
}

pub(super) fn apply_app_domain_removal_to_config(
    config: &mut serde_json::Value,
    id: &str,
    hostname: &str,
) -> Result<(), AppError> {
    let tls_policy_id = format!("{id}-tls");
    let Some(server) = config
        .as_object_mut()
        .and_then(|root| root.get_mut("apps"))
        .and_then(|apps| apps.get_mut("http"))
        .and_then(|http| http.get_mut("servers"))
        .and_then(|servers| servers.get_mut("srv0"))
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(());
    };
    if let Some(routes) = server
        .get_mut("routes")
        .and_then(serde_json::Value::as_array_mut)
    {
        routes.retain(|route| route.get("@id").and_then(serde_json::Value::as_str) != Some(id));
    }
    let errors_id = maintenance::errors_route_id(id);
    if let Some(errors) = server
        .get_mut("errors")
        .and_then(|errors| errors.get_mut("routes"))
        .and_then(serde_json::Value::as_array_mut)
    {
        errors.retain(|route| {
            route.get("@id").and_then(serde_json::Value::as_str) != Some(errors_id.as_str())
        });
    }
    // Another route (a path domain or its root) still serves this host: keep its TLS.
    let host_still_routed = server
        .get("routes")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|routes| {
            routes.iter().any(|route| {
                route["match"].as_array().is_some_and(|matchers| {
                    matchers.iter().any(|m| {
                        m["host"]
                            .as_array()
                            .is_some_and(|hosts| hosts.iter().any(|h| h == hostname))
                    })
                })
            })
        });
    if host_still_routed {
        return Ok(());
    }
    if let Some(conn_policies) = server
        .get_mut("tls_connection_policies")
        .and_then(serde_json::Value::as_array_mut)
    {
        conn_policies.retain(|policy| {
            policy
                .get("match")
                .and_then(|m| m.get("sni"))
                .and_then(serde_json::Value::as_array)
                .is_none_or(|values| !values.iter().any(|value| value.as_str() == Some(hostname)))
        });
    }
    if let Some(skip) = server
        .get_mut("automatic_https")
        .and_then(|value| value.get_mut("skip"))
        .and_then(serde_json::Value::as_array_mut)
    {
        skip.retain(|host| host.as_str() != Some(hostname));
    }
    if let Some(policies) = config
        .get_mut("apps")
        .and_then(|apps| apps.get_mut("tls"))
        .and_then(|tls| tls.get_mut("automation"))
        .and_then(|automation| automation.get_mut("policies"))
        .and_then(serde_json::Value::as_array_mut)
    {
        policies.retain(|policy| {
            policy.get("@id").and_then(serde_json::Value::as_str) != Some(tls_policy_id.as_str())
        });
    }
    crate::deployment::certificates::remove_from_config(config, id, hostname);
    Ok(())
}
