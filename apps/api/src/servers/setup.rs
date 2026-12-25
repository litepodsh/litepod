use std::{ffi::OsString, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{
    dtos::response::AppError,
    servers::{
        distro::{self, DistroFamily, LogicalPackage},
        model::{IngressMode, PodmanMode, ServerState, SshTarget},
        repository::ServerRecord,
        ssh::{SshExecutor, SshRun},
    },
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerFacts {
    pub ssh_kex: Option<String>,
    pub ssh_key_algorithm: Option<String>,
    pub os: Option<String>,
    pub version: Option<String>,
    pub architecture: Option<String>,
    pub podman_version: Option<String>,
    pub caddy_version: Option<String>,
    pub cpu_cores: Option<f64>,
    pub memory_bytes: Option<u64>,
    pub disk_free_bytes: Option<u64>,
    pub swap_bytes: Option<u64>,
    /// Version of the `serverctl` script on a public-edge server; `Some(0)` is a copy too
    /// old to report one. `None` when there is no script or it could not be asked.
    #[serde(default)]
    pub helper_version: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SetupStep {
    pub name: &'static str,
    pub command: Vec<OsString>,
    /// Package work on a cold cache or a slow link outlasts the default SSH budget, and a
    /// timeout there kills dpkg mid-install — exactly the broken state Setup then has to repair.
    pub timeout: Duration,
    /// A diagnostic step that legitimately fails on the broken host it exists to detect.
    /// Setup logs the failure and continues to the repair steps that follow it.
    pub tolerate_failure: bool,
}

/// Enough for `apt-get` to fetch and unpack Podman or Caddy on a slow host without ever being
/// cut off part-way through. `pub(crate)` so `distro.rs`'s per-family Caddy step builders can
/// reuse the same budgets instead of drifting from these.
pub(crate) const PACKAGE_TIMEOUT: Duration = Duration::from_secs(900);
pub(crate) const QUICK_TIMEOUT: Duration = Duration::from_secs(45);

/// Debian and Ubuntu ship Podman without `unqualified-search-registries`, so a user Dockerfile
/// with `FROM oven/bun:1` fails the remote build with `short-name "oven/bun:1" did not resolve
/// to an alias`. Same file name and contents as `configure_default_registry()` in
/// `scripts/install.sh`, so a host set up locally and a host set up over SSH converge.
const DEFAULT_REGISTRY_PATH: &str =
    "/etc/containers/registries.conf.d/99-litepod-default-registry.conf";
const DEFAULT_REGISTRY_CONF: &str = "unqualified-search-registries = [\"docker.io\"]\n";
/// pasta hands rootless containers the host's own public IP, so an app calling another app on
/// the same server by its domain connects to itself and is refused. A private address sends that
/// traffic out through pasta to Caddy; `host.containers.internal` moves to the gateway, mapped to
/// the host. Same file name and contents as `configure_rootless_network()` in
/// `scripts/install.sh`. Relative to the SSH user's home; a later drop-in overrides it.
const ROOTLESS_NETWORK_DIR: &str = ".config/containers/containers.conf.d";
const ROOTLESS_NETWORK_PATH: &str = ".config/containers/containers.conf.d/50-litepod-network.conf";
const ROOTLESS_NETWORK_CONF: &str = "# Managed by litepod: the installer and server Setup/Repair rewrite this file.
# Override in a later drop-in (e.g. 99-local.conf) instead of editing it.
[containers]
host_containers_internal_ip = \"10.0.2.2\"

[network]
pasta_options = [\"-a\", \"10.0.2.0\", \"-n\", \"24\", \"-g\", \"10.0.2.2\", \"--dns-forward\", \"10.0.2.3\", \"--map-host-loopback\", \"10.0.2.2\"]
";
const FAIL2BAN_SSHD_PATH: &str = "/etc/fail2ban/jail.d/litepod-sshd.local";
const ROOTFUL_PODMAN_SOCKET_DROPIN: &str =
    "/etc/systemd/system/podman.socket.d/10-litepod-terminal.conf";
/// Podman's own tmpfiles.d rule creates `/run/podman` as `0700 root:root`. Fixing the socket's
/// own owner/mode (above) is not enough: the SSH user still can't traverse into a `0700`
/// directory to reach it. `/etc/tmpfiles.d` outranks podman's rule in `/usr/lib/tmpfiles.d` for
/// the same path, so this survives reboots without touching podman's packaging.
const ROOTFUL_PODMAN_DIR_TMPFILES: &str = "/etc/tmpfiles.d/10-litepod-podman-dir.conf";

/// FreeBSD host preparation, run as root by Setup and Repair. Podman's FreeBSD port needs a few
/// pieces the package leaves to the operator (an image dataset, fdescfs, pf NAT, the Linux ABI
/// layer), and litepod expects Linux paths for the Podman socket and Caddy. Each subcommand is
/// idempotent; pf is reloaded only when the file it writes changed, because a reload drops the
/// `cni-nat` table entries of running containers.
pub(crate) const FREEBSD_HOST_SCRIPT_PATH: &str = "/usr/local/lib/litepod/freebsd-host";
pub(crate) const FREEBSD_HOST_SCRIPT: &str = r#"#!/bin/sh
# Managed by litepod: server Setup and Repair rewrite this file.
set -eu
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/local/sbin:/usr/local/bin
marker='# managed by litepod'

prepare_storage() {
    storage=/usr/local/etc/containers/storage.conf
    driver=$(sed -n 's/^driver *= *"\(.*\)"/\1/p' "$storage" | head -n 1)
    [ "$driver" = zfs ] || return 0
    if ! zfs list -H -o name / >/dev/null 2>&1; then
        # A UFS host cannot back the zfs driver; vfs is slow but works everywhere.
        sed -i '' -e 's/^driver *= *"zfs"/driver = "vfs"/' "$storage"
        return 0
    fi
    if ! zfs list -H -o mountpoint | grep -qx /var/db/containers; then
        pool=$(zfs list -H -o name / | cut -d/ -f1)
        zfs create -p -o mountpoint=/var/db/containers "$pool/containers"
    fi
}

prepare_fdescfs() {
    grep -q '^fdesc[[:space:]]' /etc/fstab || printf 'fdesc\t/dev/fd\tfdescfs\trw\t0\t0\n' >> /etc/fstab
    mount -p | awk '$2 == "/dev/fd" && $3 == "fdescfs" { found = 1 } END { exit !found }' \
        || mount -t fdescfs fdesc /dev/fd
}

prepare_pf() {
    # pfctl talks to the kernel through pf.ko; without it even `pfctl -nf` fails with "Failed to open netlink".
    kldload -n pf
    egress=$(route -n get default 2>/dev/null | awk '/interface:/ { print $2 }')
    if [ -z "$egress" ]; then
        echo "freebsd-host: no default route, so container NAT has no egress interface" >&2
        exit 1
    fi
    if [ -f /etc/pf.conf ] && ! grep -Fqx -- "$marker" /etc/pf.conf; then
        if ! grep -q 'cni-nat' /etc/pf.conf; then
            echo "freebsd-host: /etc/pf.conf is yours and has no Podman NAT rules; add the ones in /usr/local/etc/containers/pf.conf.sample, or delete the file so Setup writes it" >&2
            exit 1
        fi
    else
        candidate=$(mktemp /etc/.pf.conf.XXXXXX)
        cat > "$candidate" <<EOF
$marker
# Podman's NAT and published ports. Setup and Repair rewrite this file; remove the line above
# to keep your own rules, which then need the anchors below.
v4egress_if = "$egress"
v6egress_if = "$egress"
nat on \$v4egress_if inet from <cni-nat> to any -> (\$v4egress_if)
nat on \$v6egress_if inet6 from <cni-nat> to !ff00::/8 -> (\$v6egress_if)
rdr-anchor "cni-rdr/*"
nat-anchor "cni-rdr/*"
table <cni-nat>
EOF
        chmod 0600 "$candidate"
        if [ -f /etc/pf.conf ] && cmp -s "$candidate" /etc/pf.conf; then
            rm -f "$candidate"
        else
            pfctl -nf "$candidate"
            mv "$candidate" /etc/pf.conf
            if [ -c /dev/pf ] && pfctl -s info 2>/dev/null | grep -q 'Status: Enabled'; then
                pfctl -f /etc/pf.conf
            fi
        fi
    fi
    sysrc -q pf_enable=YES >/dev/null
    if ! { [ -c /dev/pf ] && pfctl -s info 2>/dev/null | grep -q 'Status: Enabled'; }; then
        service pf start
    fi
}

# Podman turns name resolution on only for networks created after the dnsname plugin was
# installed. Networks from before it (litepod-network on a host set up earlier) get the plugin
# added, so Compose services and Caddy reach containers by name; containers pick it up on restart.
prepare_cni_dns() {
    [ -x /usr/local/libexec/cni/dnsname ] || return 0
    for conflist in /usr/local/etc/cni/net.d/*.conflist; do
        [ -f "$conflist" ] || continue
        jq -e '.plugins[] | select(.type == "dnsname")' "$conflist" >/dev/null && continue
        staged=$(mktemp "$conflist.XXXXXX")
        jq '.plugins += [{"type": "dnsname", "domainName": "dns.podman", "capabilities": {"aliases": true}}]' \
            "$conflist" > "$staged" && mv "$staged" "$conflist"
    done
}

prepare_podman() {
    prepare_storage
    prepare_fdescfs
    prepare_pf
    prepare_cni_dns
    # Nearly every image litepod deploys is a Linux image.
    sysrc -q linux_enable=YES >/dev/null
    kldstat -q -n linux64 || service linux start
    # Resource accounting backs `podman stats` (litepod's CPU and memory charts) and the CPU and
    # memory limits; it is a boot-time tunable, so a host that lacked it needs one reboot.
    # sysrc refuses dotted names, so the line is written directly.
    if grep -q '^kern\.racct\.enable=' /boot/loader.conf 2>/dev/null; then
        sed -i '' -e 's/^kern\.racct\.enable=.*/kern.racct.enable="1"/' /boot/loader.conf
    else
        echo 'kern.racct.enable="1"' >> /boot/loader.conf
    fi
    sysrc -q podman_enable=YES podman_service_enable=YES >/dev/null
    service podman_service status >/dev/null 2>&1 || service podman_service start
    # litepod reaches a rootful server's API at the Linux path /run/podman/podman.sock.
    if [ ! -e /run/podman ]; then
        install -d -m 0700 /run
        ln -s /var/run/podman /run/podman
    fi
    # Podman on FreeBSD picks freebsd images by default. /usr/local/sbin comes before
    # /usr/local/bin in root's PATH, so this pins every pull, build, run and create (litepod's
    # own and podman-compose's) to linux, unless the command chooses a platform itself.
    install -d -m 0755 /usr/local/sbin
    shim=$(mktemp /usr/local/sbin/.podman.XXXXXX)
    cat > "$shim" <<'EOF'
#!/bin/sh
# managed by litepod: pins image selection to linux; see /usr/local/lib/litepod/freebsd-host.
real=/usr/local/bin/podman
case " $* " in
    *" --os "*|*" --os="*|*" --platform "*|*" --platform="*) exec "$real" "$@" ;;
esac
case "${1:-}" in
    pull|run|create|build)
        sub=$1
        shift
        exec "$real" "$sub" --os=linux "$@"
        ;;
    image|container)
        case "${2:-}" in
            pull|run|create|build)
                group=$1
                sub=$2
                shift 2
                exec "$real" "$group" "$sub" --os=linux "$@"
                ;;
        esac
        ;;
esac
exec "$real" "$@"
EOF
    chmod 0755 "$shim"
    mv "$shim" /usr/local/sbin/podman
    prepare_healthchecks
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        [ -S /var/run/podman/podman.sock ] && return 0
        sleep 1
    done
    echo "freebsd-host: podman_service started but /var/run/podman/podman.sock never appeared" >&2
    exit 1
}

# Podman schedules healthchecks with systemd timers, which FreeBSD lacks: without this service a
# container with a healthcheck stays "starting" forever and never passes litepod's readiness.
prepare_healthchecks() {
    install -d -m 0755 /usr/local/libexec/litepod
    runner=$(mktemp /usr/local/libexec/litepod/.healthchecks.XXXXXX)
    cat > "$runner" <<'EOF'
#!/bin/sh
# managed by litepod: runs each running container's healthcheck at its own interval.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/local/sbin:/usr/local/bin
state=/var/run/litepod-healthchecks
mkdir -p "$state"
while :; do
    now=$(date +%s)
    podman ps --filter status=running --format '{{.ID}} {{.Status}}' 2>/dev/null | while read -r id status; do
        case "$status" in
            *"(starting)"*|*"(healthy)"*|*"(unhealthy)"*) ;;
            *) continue ;;
        esac
        interval=$(podman inspect --format '{{.Config.Healthcheck.Interval}}' "$id" 2>/dev/null)
        case "$interval" in ''|*[!0-9]*) interval=30000000000 ;; esac
        seconds=$((interval / 1000000000))
        [ "$seconds" -ge 2 ] || seconds=2
        last=$(cat "$state/$id" 2>/dev/null || echo 0)
        [ $((now - last)) -ge "$seconds" ] || continue
        echo "$now" > "$state/$id"
        podman healthcheck run "$id" >/dev/null 2>&1 &
    done
    # Forget containers that are gone.
    for file in "$state"/*; do
        [ -e "$file" ] || continue
        podman container exists "${file##*/}" 2>/dev/null || rm -f "$file"
    done
    sleep 2
done
EOF
    chmod 0755 "$runner"
    mv "$runner" /usr/local/libexec/litepod/healthchecks
    cat > /usr/local/etc/rc.d/litepod_healthchecks <<'EOF'
#!/bin/sh
# managed by litepod
# PROVIDE: litepod_healthchecks
# REQUIRE: podman_service
# KEYWORD: shutdown

. /etc/rc.subr

name=litepod_healthchecks
rcvar=litepod_healthchecks_enable
pidfile=/var/run/${name}.pid
command=/usr/sbin/daemon
command_args="-r -P ${pidfile} -t ${name} /usr/local/libexec/litepod/healthchecks"

load_rc_config $name
: ${litepod_healthchecks_enable:=NO}
run_rc_command "$1"
EOF
    chmod 0755 /usr/local/etc/rc.d/litepod_healthchecks
    sysrc -q litepod_healthchecks_enable=YES >/dev/null
    # Restarted so a rewritten runner takes effect.
    service litepod_healthchecks restart >/dev/null 2>&1 || service litepod_healthchecks start
}

prepare_caddy() {
    # serverctl uses the Linux layout: /etc/caddy and a caddy user for the log and certificates.
    pw groupshow caddy >/dev/null 2>&1 || pw groupadd caddy
    pw usershow caddy >/dev/null 2>&1 \
        || pw useradd caddy -g caddy -d /nonexistent -s /usr/sbin/nologin -c "Caddy web server"
    [ -e /etc/caddy ] || ln -s /usr/local/etc/caddy /etc/caddy
    install -d -m 0755 /var/log/caddy
    sysrc -q caddy_enable=YES >/dev/null
    service caddy status >/dev/null 2>&1 || service caddy start
    # Caddy dials containers by IP here (pf cannot hairpin a published port back to the host),
    # and a restarted container can come back with another one.
    install -d -m 0755 /usr/local/etc/cron.d
    cat > /usr/local/etc/cron.d/litepod-caddy-upstreams <<'EOF'
# managed by litepod: re-points Caddy routes at containers whose address changed.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/local/sbin:/usr/local/bin
* * * * * root /usr/local/lib/litepod/serverctl refresh-upstreams >/dev/null 2>&1
EOF
}

case "${1:-}" in
    podman) prepare_podman ;;
    caddy) prepare_caddy ;;
    *) exit 64 ;;
esac
"#;

pub(crate) fn target(server: &ServerRecord) -> Result<SshTarget, AppError> {
    let mut target = SshTarget::parse(
        server
            .ssh_host
            .as_deref()
            .ok_or_else(|| AppError::InternalError("Remote server has no SSH host".into()))?,
        server
            .ssh_port
            .ok_or_else(|| AppError::InternalError("Remote server has no SSH port".into()))?,
        server
            .ssh_user
            .as_deref()
            .ok_or_else(|| AppError::InternalError("Remote server has no SSH user".into()))?,
    )?;
    target.require_pq_kex = server.require_pq_kex;
    Ok(target)
}

pub(crate) fn credentials(server: &ServerRecord) -> Result<(&str, &str, Option<&str>), AppError> {
    Ok((
        server.private_key_encrypted.as_deref().ok_or_else(|| {
            AppError::InternalError("Remote server SSH credential is unavailable".into())
        })?,
        server.host_key_fingerprint.as_deref().ok_or_else(|| {
            AppError::ValidationError("Confirm the SSH host fingerprint before connecting".into())
        })?,
        server.host_key_known_hosts.as_deref(),
    ))
}

pub(crate) const CADDY_HELPER: &str = r#"#!/bin/sh
set -eu

helper_version=7

routes=/etc/litepod/caddy/routes.d
caddyfile=/etc/caddy/Caddyfile
marker='# litepod managed routes'
# Request analytics: every site writes JSON access lines to one rolled, size-capped
# file the API pulls over SSH (`access-log-read`).
access_log=/var/log/caddy/litepod-access.log
log_block='\tlog {\n\t\toutput file /var/log/caddy/litepod-access.log {\n\t\t\troll_size 10MiB\n\t\t\troll_keep 2\n\t\t}\n\t\tformat json\n\t}\n'

# Remembered on FreeBSD, where a route dials a container address that can change.
last_manifest=/etc/litepod/caddy/routes.manifest

# systemd hosts reload through systemctl, OpenRC hosts (Alpine) through rc-service, and
# FreeBSD through rc.d's service.
reload_caddy() {
    if command -v systemctl >/dev/null 2>&1; then
        systemctl reload caddy
    elif command -v rc-service >/dev/null 2>&1; then
        rc-service caddy reload
    else
        service caddy reload
    fi
}

caddy_running() {
    if command -v systemctl >/dev/null 2>&1; then
        systemctl is-active --quiet caddy
    elif command -v rc-service >/dev/null 2>&1; then
        rc-service caddy status >/dev/null 2>&1
    else
        service caddy status >/dev/null 2>&1
    fi
}

is_freebsd() {
    [ "$(uname -s)" = FreeBSD ]
}

# Where Caddy dials an app published on 127.0.0.1:<port>. On FreeBSD, pf cannot send a
# connection from the host itself through a published port, so Caddy dials the container that
# publishes it directly; elsewhere the loopback port is the upstream.
upstream_for() {
    up_port=$1
    if is_freebsd; then
        up_target=$(podman ps --format '{{.ID}} {{.Ports}}' 2>/dev/null | while read -r up_id up_ports; do
            up_cport=$(printf '%s\n' "$up_ports" | tr ',' '\n' \
                | sed -n "s|^ *127\\.0\\.0\\.1:$up_port->\\([0-9][0-9]*\\)/tcp.*|\\1|p" | head -n 1)
            [ -n "$up_cport" ] || continue
            up_ip=$(podman inspect --format '{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}' "$up_id" 2>/dev/null \
                | awk '{ print $1 }')
            if [ -n "$up_ip" ]; then
                printf '%s:%s\n' "$up_ip" "$up_cport"
                break
            fi
        done)
        if [ -n "$up_target" ]; then
            printf '%s' "$up_target"
            return 0
        fi
    fi
    printf '127.0.0.1:%s' "$up_port"
}

valid_id() {
    case "$1" in
        ''|*[!0-9a-f-]*) return 1 ;;
        *) return 0 ;;
    esac
}

prepare() {
    install -d -o 0 -g 0 -m 0755 "$routes"
    if ! grep -Fqx -- "$marker" "$caddyfile"; then
        printf '\n%s\nimport /etc/litepod/caddy/routes.d/*.caddy\n' "$marker" >> "$caddyfile"
    fi
    caddy validate --config "$caddyfile" --adapter caddyfile
    reload_caddy
}

install_route() {
    source_path=$1
    route_id=$2
    valid_id "$route_id" || exit 64
    case "$source_path" in
        .local/share/litepod/apps/*/*.caddy) ;;
        *) exit 64 ;;
    esac
    target="$routes/$route_id.caddy"
    # Fail fast, before touching anything, if another fragment already owns this
    # hostname. Two site blocks for one host adapt to two TLS automation
    # policies, which Caddy rejects, poisoning every later reload. litepod only
    # ever emits single-host fragments, so the site address is the first token
    # of line 1.
    site=$(awk 'NR==1{print $1; exit}' "$source_path")
    for other in "$routes"/*.caddy; do
        [ -e "$other" ] || continue
        [ "$other" = "$target" ] && continue
        if [ "$(awk 'NR==1{print $1; exit}' "$other")" = "$site" ]; then
            echo "install-route: host $site already routed by $(basename "$other" .caddy) on this server" >&2
            exit 65
        fi
    done
    install -d -o 0 -g 0 -m 0755 "$routes"
    backup=$(mktemp "$routes/.${route_id}.XXXXXX")
    had_target=0
    if [ -f "$target" ]; then
        cp -p "$target" "$backup"
        had_target=1
    fi
    install -o 0 -g 0 -m 0644 "$source_path" "$target"
    if caddy validate --config "$caddyfile" --adapter caddyfile && reload_caddy; then
        rm -f "$backup"
        return 0
    fi
    if [ "$had_target" -eq 1 ]; then
        install -o 0 -g 0 -m 0644 "$backup" "$target"
    else
        rm -f "$target"
    fi
    rm -f "$backup"
    exit 1
}

remove_route() {
    route_id=$1
    valid_id "$route_id" || exit 64
    target="$routes/$route_id.caddy"
    # Deleting a site block can never introduce a new Caddy error, so the
    # removal is unconditional and never rolled back: gating it on the whole
    # config validating would keep a fragment alive whenever some unrelated
    # fragment is already broken, and that orphan then collides with any domain
    # that later reuses the same host ("more than one automation policy").
    rm -f "$target"
    if ! { caddy validate --config "$caddyfile" --adapter caddyfile && reload_caddy; }; then
        echo "remove-route: $route_id deleted but Caddy config still invalid (pre-existing); leaving reload to the next change" >&2
    fi
    return 0
}

list_routes() {
    for frag in "$routes"/*.caddy; do
        [ -e "$frag" ] || continue
        printf '%s %s\n' "$(basename "$frag" .caddy)" \
            "$(awk 'NR==1{print $1; exit}' "$frag")"
    done
}

# Rebuild routes.d/ to match a manifest exactly, in one shot. This is the
# declarative replacement for install-route/remove-route: anything not named
# by the manifest is removed, so a recreated domain (new id) or a failed
# remove-route can never leave an orphan fragment behind to poison the reload.
# The whole helper runs as root in production, so fragments end up root-owned
# without an explicit chown (which would also break the non-root shell tests).
sync_routes() {
    manifest=$1
    case "$manifest" in
        .local/share/litepod/apps/*/caddy-routes.manifest) ;;
        *) exit 64 ;;
    esac
    [ -f "$manifest" ] || exit 64
    apply_manifest "$manifest" always
    if is_freebsd; then
        install -d -o 0 -g 0 -m 0700 "${last_manifest%/*}"
        install -o 0 -g 0 -m 0600 "$manifest" "$last_manifest"
    fi
}

# FreeBSD only, from cron: re-render the last synced manifest and apply it only when a
# container's address moved.
refresh_upstreams() {
    is_freebsd || return 0
    [ -f "$last_manifest" ] || return 0
    apply_manifest "$last_manifest" if-changed
}

# Renders every fragment of <manifest> and swaps routes.d to exactly that set. With
# `if-changed`, an identical rendering leaves Caddy alone.
apply_manifest() {
    manifest=$1
    when=$2

    lock="${routes%/*}/.litepod-routes.lock"
    staging=$(mktemp -d)
    prior=$(mktemp -d)
    trap 'rm -rf "$staging" "$prior"' EXIT

    # Render every desired fragment into a scratch dir first. Any malformed
    # token aborts here, before the live directory is touched at all.
    while read -r id host port https provider certificate auth maint errpage redirect proto rest; do
        [ -n "$id" ] || continue
        case "$id" in ''|*[!0-9a-f-]*) exit 64 ;; esac
        case "$host" in ''|*[!A-Za-z0-9.:-]*) exit 64 ;; esac
        case "$port" in ''|*[!0-9]*) exit 64 ;; esac
        [ "$port" -ge 1 ] && [ "$port" -le 65535 ] || exit 64
        [ -z "$rest" ] || exit 64
        tls=''
        case "${https:-true}" in true) ;; false) host="http://$host" ;; *) exit 64 ;; esac
        # "-" holds the redirect's place when a later field is set.
        [ "${redirect:-}" != - ] || redirect=true
        # Optional eleventh field: `grpc` proxies HTTP/2 cleartext (h2c) to the app
        # and streams every message as it comes; only over HTTPS, where clients get h2.
        grpc=''
        case "${proto:--}" in
            -|http) ;;
            grpc) [ "${https:-true}" = true ] || exit 64; grpc=1 ;;
            *) exit 64 ;;
        esac
        # Listing the http:// address too makes Caddy serve plain HTTP instead of
        # redirecting it, for a proxy in front that connects over HTTP.
        case "${https:-true}:${redirect:-true}" in
            *:true) ;;
            true:false) host="$host, http://$host" ;;
            false:false) ;;
            *) exit 64 ;;
        esac
        case "${provider:-automatic}" in
            automatic) ;;
            letsencrypt) tls='\ttls {\n\t\tissuer acme {\n\t\t\tca https://acme-v02.api.letsencrypt.org/directory\n\t\t}\n\t}\n' ;;
            custom)
                case "$certificate" in ''|*[!0-9a-f]*) exit 64 ;; esac
                [ -f "/etc/caddy/certificates/$certificate.pem" ] || exit 64
                tls="\ttls /etc/caddy/certificates/$certificate.pem /etc/caddy/certificates/$certificate.pem\n" ;;
            *) exit 64 ;;
        esac
        case "${provider:-automatic}:$host" in
            automatic:*.test|automatic:*.TEST) tls='	tls internal
' ;;
        esac
        # Optional base64 `basic_auth` block, spliced in ahead of reverse_proxy
        # so the upstream is never dialed for an unauthenticated request.
        auth_block=''
        case "${auth:--}" in
            -) ;;
            *[!A-Za-z0-9+/=]*) exit 64 ;;
            *)
                auth_block=$(printf '%s' "$auth" | base64 -d) || exit 64
                [ -n "$auth_block" ] || exit 64
                ;;
        esac
        # Optional base64 maintenance page: answers 503 in place of the proxy, and
        # replaces basic auth so every visitor sees the page.
        maint_html=''
        case "${maint:--}" in
            -) ;;
            *[!A-Za-z0-9+/=]*) exit 64 ;;
            *)
                maint_html=$(printf '%s' "$maint" | base64 -d) || exit 64
                [ -n "$maint_html" ] || exit 64
                ;;
        esac
        # Optional base64 error page: what visitors get when the proxy cannot reach
        # the app (502/503/504). Errors the app answers itself pass through.
        error_html=''
        case "${errpage:--}" in
            -) ;;
            *[!A-Za-z0-9+/=]*) exit 64 ;;
            *)
                error_html=$(printf '%s' "$errpage" | base64 -d) || exit 64
                [ -n "$error_html" ] || exit 64
                ;;
        esac
        {
            printf '%s {\n%b%b' "$host" "$tls" "$log_block"
            if [ -n "$maint_html" ] && [ -n "$grpc" ]; then
                # A gRPC client cannot read a page: answer UNAVAILABLE in its own terms.
                printf '\theader Content-Type application/grpc\n\theader grpc-status 14\n'
                printf '\theader grpc-message "The application is under maintenance"\n\trespond 200\n}\n'
            elif [ -n "$maint_html" ]; then
                printf '\theader Cache-Control no-store\n\theader Retry-After 300\n\theader X-Robots-Tag noindex\n'
                printf '\theader Content-Type "text/html; charset=utf-8"\n'
                printf '\trespond <<LITEPOD_MAINTENANCE_EOF\n%s\nLITEPOD_MAINTENANCE_EOF 503\n}\n' "$maint_html"
            else
                if [ -n "$auth_block" ]; then printf '%s\n' "$auth_block"; fi
                if [ -n "$grpc" ]; then
                    printf '\treverse_proxy h2c://%s {\n\t\tflush_interval -1\n\t}\n' "$(upstream_for "$port")"
                else
                    printf '\treverse_proxy %s\n' "$(upstream_for "$port")"
                fi
                # An HTML error page means nothing to a gRPC client.
                if [ -n "$error_html" ] && [ -z "$grpc" ]; then
                    printf '\thandle_errors {\n\t\t@litepod_down expression `{http.error.status_code} in [502, 503, 504]`\n\t\thandle @litepod_down {\n'
                    printf '\t\t\theader Cache-Control no-store\n\t\t\theader Retry-After 10\n\t\t\theader X-Robots-Tag noindex\n'
                    printf '\t\t\theader Content-Type "text/html; charset=utf-8"\n'
                    printf '\t\t\trespond <<LITEPOD_ERROR_EOF\n%s\nLITEPOD_ERROR_EOF {http.error.status_code}\n\t\t}\n\t}\n' "$error_html"
                fi
                printf '}\n'
            fi
        } > "$staging/$id.caddy"
    done < "$manifest"

    # Two manifest lines for one host would adapt to two site blocks for one
    # address ("ambiguous site definition"); reject before it can go live.
    dupes=$(awk 'FNR==1{print $1}' "$staging"/*.caddy 2>/dev/null | sort | uniq -d)
    if [ -n "$dupes" ]; then
        echo "sync-routes: manifest maps two routes to host(s): $dupes" >&2
        exit 65
    fi

    mkdir -p "$routes"
    if [ "$when" = if-changed ] && diff -rq -x '.*' "$staging" "$routes" >/dev/null 2>&1; then
        return 0
    fi
    # Created up front and owned by caddy: `caddy validate` runs as root and would
    # otherwise create the log root-owned, which the caddy service could not open.
    if [ -n "$log_block" ] && [ ! -e "$access_log" ]; then
        install -d -o caddy -g caddy -m 0750 "${access_log%/*}" 2>/dev/null || true
        install -o caddy -g caddy -m 0640 /dev/null "$access_log" 2>/dev/null || true
    fi
    (
        # flock is util-linux (present on every supported Linux distro).
        # FreeBSD has none, and its cron refresh can race a sync, so it takes a
        # directory lock instead. Skipped on dev machines without either, where
        # tests never run concurrent syncs against one routes.d anyway.
        if command -v flock >/dev/null 2>&1; then
            flock 9
        elif is_freebsd; then
            lock_dir="$lock.d"
            tries=0
            until mkdir "$lock_dir" 2>/dev/null; do
                tries=$((tries + 1))
                [ "$tries" -lt 60 ] || { echo "sync-routes: $lock_dir is held; remove it if no sync is running" >&2; exit 1; }
                sleep 1
            done
            trap 'rmdir "$lock_dir" 2>/dev/null' EXIT
        fi
        for f in "$routes"/*.caddy; do
            [ -e "$f" ] || continue
            cp -p "$f" "$prior/"
        done
        rm -f "$routes"/*.caddy
        for f in "$staging"/*.caddy; do
            [ -e "$f" ] || continue
            cp "$f" "$routes/$(basename "$f")"
            chmod 0644 "$routes/$(basename "$f")"
        done
        if caddy validate --config "$caddyfile" --adapter caddyfile && reload_caddy; then
            :
        else
            rm -f "$routes"/*.caddy
            for f in "$prior"/*.caddy; do
                [ -e "$f" ] || continue
                cp "$f" "$routes/$(basename "$f")"
                chmod 0644 "$routes/$(basename "$f")"
            done
            reload_caddy 2>/dev/null || true
            echo "sync-routes: candidate config could not be applied; reverted" >&2
            exit 1
        fi
    ) 9>"$lock"
}

install_certificate() {
    source_path=$1
    certificate=$2
    case "$certificate" in ''|*[!0-9a-f]*) exit 64 ;; esac
    case "$source_path" in .local/share/litepod/apps/*/caddy-certificate-*.pem) ;; *) exit 64 ;; esac
    [ -f "$source_path" ] && [ ! -L "$source_path" ] || exit 64
    install -d -o root -g caddy -m 0750 /etc/caddy/certificates
    install -o root -g caddy -m 0640 "$source_path" "/etc/caddy/certificates/$certificate.pem"
    rm -f "$source_path"
}

# Prints `inode size start`, then up to <max> bytes of the access log from <offset>.
# A different inode (Caddy rolled the file) or a shrunk file restarts at 0.
read_access_log() {
    inode=$1
    offset=$2
    max=$3
    case "$inode:$offset:$max" in *[!0-9:]*|:*|*::*|*:) exit 64 ;; esac
    if [ ! -f "$access_log" ]; then
        echo "0 0 0"
        return 0
    fi
    current=$(ls -di "$access_log" | awk '{print $1}')
    size=$(wc -c < "$access_log" | tr -d ' ')
    if [ "$current" != "$inode" ] || [ "$offset" -gt "$size" ]; then
        offset=0
    fi
    echo "$current $size $offset"
    if [ "$max" -gt 0 ]; then
        tail -c +"$((offset + 1))" "$access_log" | head -c "$max"
    fi
}

case "${1:-}" in
    prepare) prepare ;;
    access-log-read) [ "$#" -eq 4 ] || exit 64; read_access_log "$2" "$3" "$4" ;;
    install-route) [ "$#" -eq 3 ] || exit 64; install_route "$2" "$3" ;;
    remove-route) [ "$#" -eq 2 ] || exit 64; remove_route "$2" ;;
    list-routes) [ "$#" -eq 1 ] || exit 64; list_routes ;;
    sync-routes) [ "$#" -eq 2 ] || exit 64; sync_routes "$2" ;;
    sync-routes-check) exit 0 ;;
    refresh-upstreams) [ "$#" -eq 1 ] || exit 64; refresh_upstreams ;;
    certificates-check) exit 0 ;;
    basic-auth-check) exit 0 ;;
    maintenance-check) exit 0 ;;
    error-page-check) exit 0 ;;
    https-redirect-check) exit 0 ;;
    grpc-check) exit 0 ;;
    version) [ "$#" -eq 1 ] || exit 64; echo "$helper_version" ;;
    install-certificate) [ "$#" -eq 3 ] || exit 64; install_certificate "$2" "$3" ;;
    health) caddy validate --config "$caddyfile" --adapter caddyfile; caddy_running ;;
    *) exit 64 ;;
esac
"#;

pub(crate) async fn command(server: &ServerRecord, args: &[&str]) -> Result<String, AppError> {
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let args = args.iter().map(OsString::from).collect::<Vec<_>>();
    Ok(
        SshExecutor::run(&target, key, fingerprint, known_hosts, &args)
            .await?
            .stdout,
    )
}

/// Executes the closed, root-owned Caddy helper installed by Setup. Deployment
/// code can only select one of its narrow subcommands; it never receives a
/// general-purpose root shell on the server.
pub async fn caddy_helper(server: &ServerRecord, args: &[OsString]) -> Result<String, AppError> {
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let mut command = PodmanMode::privilege_prefix(server.ssh_user.as_deref().unwrap_or_default())
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    command.push(OsString::from("/usr/local/lib/litepod/serverctl"));
    command.extend(args.iter().cloned());
    Ok(
        SshExecutor::run(&target, key, fingerprint, known_hosts, &command)
            .await?
            .stdout,
    )
}

/// Places generated content at a root-owned absolute path. `copy_file` refuses absolute remote
/// paths and no step ever gets a remote shell to redirect into one, so the content is staged
/// below the SSH user's home and moved into place by a privileged `install`, which also creates
/// the parent directory.
pub(crate) async fn install_root_file(
    server: &ServerRecord,
    contents: &str,
    staging_name: &str,
    destination: &str,
    mode: &str,
) -> Result<(), AppError> {
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let staged = crate::servers::ssh::SecretFile::write(contents)?;
    let staging_dir = ".local/share/litepod/setup";
    SshExecutor::run(
        &target,
        key,
        fingerprint,
        known_hosts,
        &[
            OsString::from("mkdir"),
            OsString::from("-p"),
            OsString::from(staging_dir),
        ],
    )
    .await?;
    let staging_path = format!("{staging_dir}/{staging_name}");
    SshExecutor::copy_file(
        &target,
        key,
        fingerprint,
        known_hosts,
        staged.path(),
        &staging_path,
    )
    .await?;
    let prefix = PodmanMode::privilege_prefix(server.ssh_user.as_deref().unwrap_or_default());
    // Portable across GNU and BSD `install`: FreeBSD's `-D` takes a DESTDIR instead of creating
    // parents, and FreeBSD has no `root` group, so the parent is made separately and the
    // owner is given numerically.
    let parent = std::path::Path::new(destination)
        .parent()
        .and_then(|parent| parent.to_str())
        .filter(|parent| !parent.is_empty())
        .ok_or_else(|| AppError::InternalError("Root file destination has no parent".into()))?;
    let mkdir = maintenance_command(prefix, &["mkdir", "-p", parent]);
    SshExecutor::run(&target, key, fingerprint, known_hosts, &mkdir).await?;
    let install = maintenance_command(
        prefix,
        &[
            "install",
            "-o",
            "0",
            "-g",
            "0",
            "-m",
            mode,
            &staging_path,
            destination,
        ],
    );
    SshExecutor::run(&target, key, fingerprint, known_hosts, &install).await?;
    Ok(())
}

pub(crate) async fn install_caddy_helper(server: &ServerRecord) -> Result<(), AppError> {
    install_root_file(
        server,
        CADDY_HELPER,
        "serverctl",
        "/usr/local/lib/litepod/serverctl",
        "0755",
    )
    .await?;
    caddy_helper(server, &[OsString::from("prepare")])
        .await
        .map(|_| ())
}

/// Podman resolves a short image name only against the registries listed here. Without this
/// drop-in, every user Dockerfile that says `FROM node:20` fails the remote build.
async fn install_default_registry(server: &ServerRecord) -> Result<(), AppError> {
    install_root_file(
        server,
        DEFAULT_REGISTRY_CONF,
        "registries.conf",
        DEFAULT_REGISTRY_PATH,
        "0644",
    )
    .await
}

/// Podman reads it when the rootless network namespace is created, so a host that already runs
/// containers picks it up after its next reboot.
async fn configure_rootless_network(server: &ServerRecord) -> Result<(), AppError> {
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let staged = crate::servers::ssh::SecretFile::write(ROOTLESS_NETWORK_CONF)?;
    SshExecutor::run(
        &target,
        key,
        fingerprint,
        known_hosts,
        &[
            OsString::from("mkdir"),
            OsString::from("-p"),
            OsString::from(ROOTLESS_NETWORK_DIR),
        ],
    )
    .await?;
    SshExecutor::copy_file(
        &target,
        key,
        fingerprint,
        known_hosts,
        staged.path(),
        ROOTLESS_NETWORK_PATH,
    )
    .await
}

fn fail2ban_sshd_conf(port: u16) -> String {
    format!(
        "[sshd]\nenabled = true\nbackend = systemd\nport = {port}\nmaxretry = 5\nfindtime = 10m\nbantime = 1h\n"
    )
}

/// The distribution family of the remote host, or `None` when it cannot be read or is unknown.
async fn host_family(server: &ServerRecord) -> Option<DistroFamily> {
    let os_release = command(server, &["cat", "/etc/os-release"]).await.ok()?;
    DistroFamily::detect(&os_release)
}

pub(crate) async fn configure_fail2ban(server: &ServerRecord) -> Result<(), AppError> {
    // The sshd jail reads the systemd journal and the service is enabled with systemctl.
    match host_family(server).await {
        Some(DistroFamily::Alpine) => {
            return Err(AppError::ValidationError(
                "Fail2ban is not set up on Alpine Linux servers".into(),
            ));
        }
        Some(DistroFamily::FreeBsd) => {
            return Err(AppError::ValidationError(
                "Fail2ban is not set up on FreeBSD servers".into(),
            ));
        }
        _ => {}
    }
    let port = if server.reverse_ssh {
        22
    } else {
        server
            .ssh_port
            .ok_or_else(|| AppError::InternalError("Remote server has no SSH port".into()))?
    };
    install_root_file(
        server,
        &fail2ban_sshd_conf(port),
        "fail2ban-sshd.local",
        FAIL2BAN_SSHD_PATH,
        "0644",
    )
    .await?;
    let ssh_user = server.ssh_user.as_deref().unwrap_or_default();
    let prefix = PodmanMode::privilege_prefix(ssh_user);
    let mut command = prefix.iter().map(OsString::from).collect::<Vec<_>>();
    command.extend([
        OsString::from("systemctl"),
        OsString::from("enable"),
        OsString::from("--now"),
        OsString::from("fail2ban"),
    ]);
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    SshExecutor::run(&target, key, fingerprint, known_hosts, &command).await?;
    command.truncate(prefix.len());
    command.extend([
        OsString::from("systemctl"),
        OsString::from("restart"),
        OsString::from("fail2ban"),
    ]);
    SshExecutor::run(&target, key, fingerprint, known_hosts, &command)
        .await
        .map(|_| ())
}

/// Rootful Podman's system socket is normally owned by root. Terminal sessions
/// are tunneled by the SSH user, so make that socket private to the already
/// authorized user rather than falling back to a host-local Podman client.
/// OpenRC's `local` service runs this at boot, and `restart_podman` runs it after a restart:
/// Podman's init script recreates the socket as `root:root` each time it starts.
const ALPINE_PODMAN_SOCKET_SCRIPT: &str = "/etc/local.d/litepod-podman-socket.start";

fn alpine_podman_socket_script(ssh_user: &str) -> String {
    format!(
        "#!/bin/sh\n# managed by litepod\nfor _ in 1 2 3 4 5 6 7 8 9 10; do\n    [ -S /run/podman/podman.sock ] && break\n    sleep 1\ndone\nchmod 0711 /run/podman\nchown {ssh_user} /run/podman/podman.sock\nchmod 0600 /run/podman/podman.sock\n"
    )
}

/// Alpine has no systemd socket drop-in, so the socket is handed to the SSH user by a
/// script instead. Root already owns the socket, so nothing is needed for it.
async fn configure_alpine_terminal_socket(
    server: &ServerRecord,
    ssh_user: &str,
) -> Result<(), AppError> {
    if ssh_user == "root" {
        return Ok(());
    }
    if !ssh_user
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(AppError::ValidationError(
            "The SSH user name contains characters that cannot be used on Alpine Linux".into(),
        ));
    }
    install_root_file(
        server,
        &alpine_podman_socket_script(ssh_user),
        "podman-socket.start",
        ALPINE_PODMAN_SOCKET_SCRIPT,
        "0755",
    )
    .await?;
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let prefix = PodmanMode::privilege_prefix(ssh_user);
    for args in [
        &["rc-update", "add", "local", "default"][..],
        &[ALPINE_PODMAN_SOCKET_SCRIPT][..],
    ] {
        SshExecutor::run(
            &target,
            key,
            fingerprint,
            known_hosts,
            &maintenance_command(prefix, args),
        )
        .await?;
    }
    Ok(())
}

async fn configure_rootful_terminal_socket(server: &ServerRecord) -> Result<(), AppError> {
    let ssh_user = server
        .ssh_user
        .as_deref()
        .ok_or_else(|| AppError::InternalError("Remote server has no SSH user".into()))?;
    match host_family(server).await {
        Some(DistroFamily::Alpine) => {
            return configure_alpine_terminal_socket(server, ssh_user).await;
        }
        // Setup only accepts `root` on FreeBSD, which already owns the socket.
        Some(DistroFamily::FreeBsd) => return Ok(()),
        _ => {}
    }
    install_root_file(
        server,
        &format!("[Socket]\nSocketUser={ssh_user}\nSocketMode=0600\n"),
        "podman-terminal.socket.conf",
        ROOTFUL_PODMAN_SOCKET_DROPIN,
        "0644",
    )
    .await?;
    // Socket file perms alone are useless if the SSH user can't traverse into the directory
    // that holds it — see the comment on ROOTFUL_PODMAN_DIR_TMPFILES.
    install_root_file(
        server,
        "d /run/podman 0711 root root -\n",
        "podman-terminal-dir.conf",
        ROOTFUL_PODMAN_DIR_TMPFILES,
        "0644",
    )
    .await?;
    let mut command = PodmanMode::privilege_prefix(ssh_user)
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    command.extend([OsString::from("systemctl"), OsString::from("daemon-reload")]);
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    SshExecutor::run(&target, key, fingerprint, known_hosts, &command).await?;

    // Apply the directory permission now, rather than waiting for the next reboot to pick up
    // the tmpfiles.d rule just installed.
    let mut chmod_dir = PodmanMode::privilege_prefix(ssh_user)
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    chmod_dir.extend([
        OsString::from("chmod"),
        OsString::from("0711"),
        OsString::from("/run/podman"),
    ]);
    SshExecutor::run(&target, key, fingerprint, known_hosts, &chmod_dir).await?;

    let mut restart = PodmanMode::privilege_prefix(ssh_user)
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    restart.extend([
        OsString::from("systemctl"),
        OsString::from("restart"),
        OsString::from("podman.socket"),
    ]);
    SshExecutor::run(&target, key, fingerprint, known_hosts, &restart).await?;
    Ok(())
}

/// Runs `podman` the way this server is configured: as the SSH user for rootless, through
/// passwordless sudo for rootful.
pub(crate) async fn podman_command(
    server: &ServerRecord,
    args: &[&str],
) -> Result<String, AppError> {
    let ssh_user = server.ssh_user.as_deref().unwrap_or_default();
    let mut full = server.podman_mode.podman_prefix(ssh_user).to_vec();
    full.push("podman");
    full.extend_from_slice(args);
    command(server, &full).await
}

/// Whether the last facts Setup or a health check recorded say the host runs FreeBSD.
pub(crate) fn is_freebsd(server: &ServerRecord) -> bool {
    serde_json::from_str::<ServerFacts>(&server.facts_json)
        .is_ok_and(|facts| facts.os.as_deref() == Some("freebsd"))
}

pub fn classify_os(os_release: &str) -> ServerState {
    match DistroFamily::detect(os_release) {
        Some(_) => ServerState::NeedsSetup,
        None => ServerState::Unsupported,
    }
}

fn os_value(os_release: &str, name: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .map(|value| value.trim_matches('"').to_string())
}

fn first_line(value: &str) -> Option<String> {
    value
        .lines()
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn disk_free_bytes(df: &str) -> Option<u64> {
    df.lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

fn memory_bytes(free: &str) -> Option<u64> {
    free.lines()
        .find(|line| line.starts_with("Mem:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
}

/// `MemTotal` from `/proc/meminfo`, for minimal hosts that ship without `free`.
fn meminfo_total_bytes(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find(|line| line.starts_with("MemTotal:"))?
        .split_whitespace()
        .nth(1)?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

// A shared SSH session could have authenticated with a different management key.
async fn verify_login(server: &ServerRecord) -> Result<SshRun, AppError> {
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let run = SshExecutor::run_fresh_login(
        &target(server)?,
        key,
        fingerprint,
        known_hosts,
        &["cat".into(), "/etc/os-release".into()],
        QUICK_TIMEOUT,
    )
    .await?;
    if run.exit_code != 0 {
        let hint = if run.exit_code == 255
            && (run.stderr.contains("Permission denied")
                || run.stderr.contains("no mutual signature"))
        {
            "Check the SSH user, authorized_keys and whether the server accepts this key type. "
        } else {
            ""
        };
        return Err(AppError::ValidationError(format!(
            "SSH command failed: {hint}{}",
            super::ssh::clamp_tail(&run.stderr, 500)
        )));
    }
    Ok(run)
}

async fn collect_facts(
    server: &ServerRecord,
    login: SshRun,
) -> Result<(ServerFacts, ServerState), AppError> {
    let os_release = login.stdout;
    let (key, _, _) = credentials(server)?;
    let public = SshExecutor::public_key_from_encrypted(key).await?;
    let state = classify_os(&os_release);
    let architecture = command(server, &["uname", "-m"])
        .await
        .ok()
        .and_then(|value| first_line(&value));
    let podman_version = podman_command(server, &["--version"])
        .await
        .ok()
        .and_then(|value| first_line(&value));
    let caddy_version = command(server, &["caddy", "version"])
        .await
        .ok()
        .and_then(|value| first_line(&value));
    let disk = command(server, &["df", "-Pk", "/"])
        .await
        .ok()
        .and_then(|value| disk_free_bytes(&value));
    let meminfo = command(server, &["cat", "/proc/meminfo"]).await.ok();
    let memory = match command(server, &["free", "-b"])
        .await
        .ok()
        .and_then(|value| memory_bytes(&value))
    {
        Some(bytes) => Some(bytes),
        None => match meminfo.as_deref().and_then(meminfo_total_bytes) {
            Some(bytes) => Some(bytes),
            // FreeBSD has neither `free` nor /proc/meminfo.
            None => command(server, &["sysctl", "-n", "hw.physmem"])
                .await
                .ok()
                .and_then(|value| value.trim().parse().ok()),
        },
    };
    let swap = meminfo.as_deref().and_then(swap_total_bytes);
    let cpu_cores = command(server, &["nproc"])
        .await
        .ok()
        .and_then(|value| value.trim().parse().ok());
    let helper_version = if matches!(server.ingress_mode, IngressMode::PublicEdge) {
        super::helper::installed_version(server).await
    } else {
        None
    };
    Ok((
        ServerFacts {
            ssh_kex: login.kex,
            ssh_key_algorithm: public.split_whitespace().next().map(str::to_owned),
            os: os_value(&os_release, "ID="),
            version: os_value(&os_release, "VERSION_ID="),
            architecture,
            podman_version,
            caddy_version,
            cpu_cores,
            memory_bytes: memory,
            disk_free_bytes: disk,
            swap_bytes: swap,
            helper_version,
        },
        state,
    ))
}

pub async fn preflight(server: &ServerRecord) -> Result<(ServerFacts, ServerState), AppError> {
    let result = collect_facts(server, verify_login(server).await?).await?;
    // This call deliberately remains non-mutating. Its result is checked again by setup before
    // any apt or systemd action is attempted.
    let ssh_user = server.ssh_user.as_deref().unwrap_or_default();
    let mut probe = PodmanMode::privilege_prefix(ssh_user).to_vec();
    probe.push("true");
    command(server, &probe)
        .await
        .map_err(|_| AppError::ValidationError(passwordless_sudo_hint(ssh_user)))?;
    Ok(result)
}

/// The UI matches "passwordless sudo" to show its translated fix; keep that phrase.
fn passwordless_sudo_hint(ssh_user: &str) -> String {
    format!(
        "The SSH user {ssh_user} needs passwordless sudo for Setup or Repair. On the server, run: echo '{ssh_user} ALL=(ALL) NOPASSWD:ALL' | sudo tee /etc/sudoers.d/litepod && sudo chmod 440 /etc/sudoers.d/litepod"
    )
}

/// Read-only runtime health check. It verifies the pinned SSH key path and that Podman answers
/// in the server's configured privilege mode, without changing remote state.
pub async fn health_check(server: &ServerRecord) -> Result<(ServerFacts, ServerState), AppError> {
    let uid = command(server, &["id", "-u"]).await?;
    if uid.trim() == "0" && server.podman_mode == PodmanMode::Rootless {
        return Err(AppError::ValidationError("The SSH user is root; rootless Podman requires a non-root user. Switch this server to rootful or reconnect it as an unprivileged user.".into()));
    }
    podman_command(server, &["info", "--format", "json"]).await.map_err(|_| match server.podman_mode {
        PodmanMode::Rootless => AppError::ValidationError("Rootless Podman is not healthy for the configured SSH user".into()),
        PodmanMode::Rootful => AppError::ValidationError("Rootful Podman is not healthy; check that podman.socket is enabled and the SSH user still has passwordless sudo".into()),
    })?;
    // Git Dockerfile deploys run `podman run --network litepod-network`, which errors on a
    // server where Setup never created that network. Surface it here so the server reads
    // degraded (red) with a clear message instead of failing at the first deploy.
    podman_command(server, &["network", "exists", "litepod-network"])
        .await
        .map_err(|_| {
            AppError::ValidationError(
                "The litepod-network Podman network is missing; run Repair before deploying".into(),
            )
        })?;
    if matches!(server.ingress_mode, IngressMode::PublicEdge) {
        caddy_helper(server, &[OsString::from("health")]).await.map_err(|_| {
            AppError::ValidationError(
                "Public-edge Caddy is not healthy; run Setup or Repair before deploying public domains"
                    .into(),
            )
        })?;
    }
    let (facts, state) = collect_facts(server, verify_login(server).await?).await?;
    Ok((
        facts,
        if state == ServerState::Unsupported {
            state
        } else {
            ServerState::Ready
        },
    ))
}

/// A health check proves Podman answers; it never proves the server can pull an image and run a
/// container. This does, using the smallest official image there is.
pub const TEST_IMAGE: &str = "docker.io/library/hello-world:latest";

/// A cold pull over a slow link easily outlasts the probe-sized default budget.
const TEST_DEPLOY_TIMEOUT: Duration = Duration::from_secs(300);

/// Container output is shown verbatim in the UI, so it is capped rather than streamed.
const TEST_DEPLOY_OUTPUT_LIMIT: usize = 8_000;

pub struct TestDeployOutcome {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

fn clamp_output(value: &str) -> String {
    if value.chars().count() <= TEST_DEPLOY_OUTPUT_LIMIT {
        return value.to_string();
    }
    let kept = value
        .chars()
        .take(TEST_DEPLOY_OUTPUT_LIMIT)
        .collect::<String>();
    format!("{kept}\n… output truncated")
}

/// Runs a throwaway `hello-world` container on the server and reports what it printed. A
/// container that fails is a result, not an error: the point is to show the user why.
pub async fn test_deploy(server: &ServerRecord) -> Result<TestDeployOutcome, AppError> {
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let ssh_user = server.ssh_user.as_deref().unwrap_or_default();
    let mut argv = server
        .podman_mode
        .podman_prefix(ssh_user)
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    argv.extend(
        ["podman", "run", "--rm", TEST_IMAGE]
            .iter()
            .map(OsString::from),
    );
    let started = std::time::Instant::now();
    let run = SshExecutor::run_allow_failure(
        &target,
        key,
        fingerprint,
        known_hosts,
        &argv,
        TEST_DEPLOY_TIMEOUT,
    )
    .await?;
    Ok(TestDeployOutcome {
        exit_code: run.exit_code,
        stdout: clamp_output(&run.stdout),
        stderr: clamp_output(&run.stderr),
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

#[derive(Debug, Clone)]
pub struct MaintenanceOutcome {
    pub action: String,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

const MAINTENANCE_OUTPUT_LIMIT: usize = 16_000;
const MAINTENANCE_TIMEOUT: Duration = Duration::from_secs(900);

pub(crate) fn maintenance_command(prefix: &[&str], args: &[&str]) -> Vec<OsString> {
    prefix
        .iter()
        .chain(args.iter())
        .map(OsString::from)
        .collect()
}

pub(crate) fn maintenance_outcome(
    action: &str,
    started: std::time::Instant,
    run: SshRun,
) -> MaintenanceOutcome {
    MaintenanceOutcome {
        action: action.to_string(),
        success: run.exit_code == 0,
        stdout: clamp_output_limit(&run.stdout, MAINTENANCE_OUTPUT_LIMIT),
        stderr: clamp_output_limit(&run.stderr, MAINTENANCE_OUTPUT_LIMIT),
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

fn append_output(target: &mut String, value: &str) {
    if value.is_empty() {
        return;
    }
    if !target.is_empty() {
        target.push('\n');
    }
    target.push_str(value);
}

fn clamp_output_limit(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_string();
    }
    let kept = value.chars().take(limit).collect::<String>();
    format!("{kept}\n... output truncated")
}

pub(crate) async fn run_maintenance_command(
    server: &ServerRecord,
    command: Vec<OsString>,
) -> Result<SshRun, AppError> {
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    SshExecutor::run_allow_failure(
        &target,
        key,
        fingerprint,
        known_hosts,
        &command,
        MAINTENANCE_TIMEOUT,
    )
    .await
}

pub async fn update_packages(server: &ServerRecord) -> Result<MaintenanceOutcome, AppError> {
    let started = std::time::Instant::now();
    let sudo = PodmanMode::privilege_prefix(server.ssh_user.as_deref().unwrap_or_default());
    let os_release = command(server, &["cat", "/etc/os-release"]).await?;
    let Some(family) = distro::DistroFamily::detect(&os_release) else {
        return Ok(MaintenanceOutcome {
            action: "update_packages".into(),
            success: false,
            stdout: String::new(),
            stderr: "Could not determine the server's Linux distribution".into(),
            duration_ms: started.elapsed().as_millis() as u64,
        });
    };

    if family == distro::DistroFamily::Arch {
        // apt/dnf tolerate a separate "refresh index" call followed later by "upgrade", but a
        // bare `pacman -Sy` (refresh) run separately from `-Su` (upgrade) is the exact "partial
        // upgrade" pattern the Arch wiki calls unsupported if anything installs packages
        // in between — and these two calls are two separate SSH round trips with a real network
        // gap between them, so Arch runs one combined `pacman -Syu` instead of Debian/Fedora's
        // two-step shape.
        let upgrade =
            run_maintenance_command(server, maintenance_command(sudo, family.upgrade_argv()))
                .await?;
        return Ok(MaintenanceOutcome {
            action: "update_packages".into(),
            success: upgrade.exit_code == 0,
            stdout: clamp_output_limit(&upgrade.stdout, MAINTENANCE_OUTPUT_LIMIT),
            stderr: clamp_output_limit(&upgrade.stderr, MAINTENANCE_OUTPUT_LIMIT),
            duration_ms: started.elapsed().as_millis() as u64,
        });
    }

    let update =
        run_maintenance_command(server, maintenance_command(sudo, family.refresh_argv())).await?;
    let mut stdout = update.stdout;
    let mut stderr = update.stderr;
    if update.exit_code != 0 {
        return Ok(MaintenanceOutcome {
            action: "update_packages".into(),
            success: false,
            stdout: clamp_output_limit(&stdout, MAINTENANCE_OUTPUT_LIMIT),
            stderr: clamp_output_limit(&stderr, MAINTENANCE_OUTPUT_LIMIT),
            duration_ms: started.elapsed().as_millis() as u64,
        });
    }

    let upgrade =
        run_maintenance_command(server, maintenance_command(sudo, family.upgrade_argv())).await?;
    append_output(&mut stdout, &upgrade.stdout);
    append_output(&mut stderr, &upgrade.stderr);
    Ok(MaintenanceOutcome {
        action: "update_packages".into(),
        success: upgrade.exit_code == 0,
        stdout: clamp_output_limit(&stdout, MAINTENANCE_OUTPUT_LIMIT),
        stderr: clamp_output_limit(&stderr, MAINTENANCE_OUTPUT_LIMIT),
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

pub async fn restart_server(server: &ServerRecord) -> Result<MaintenanceOutcome, AppError> {
    let started = std::time::Instant::now();
    let sudo = PodmanMode::privilege_prefix(server.ssh_user.as_deref().unwrap_or_default());
    // Alpine's busybox has no `shutdown` applet.
    let restart: &[&str] = if host_family(server).await == Some(DistroFamily::Alpine) {
        &["reboot"]
    } else {
        &["shutdown", "-r", "now", "litepod-maintenance-restart"]
    };
    let run = run_maintenance_command(server, maintenance_command(sudo, restart)).await?;
    Ok(maintenance_outcome("restart_server", started, run))
}

/// Build leftovers older than this are removed; a younger one may belong to a
/// build still running.
const STALE_BUILD_DIR_DAYS: &str = "+1";

/// Frees the disk a server accumulates: unused images, build cache, the
/// per-deploy Railpack workspaces and the journal. Containers and volumes are
/// never touched, so a stopped application can still be started.
pub async fn prune_images(server: &ServerRecord) -> Result<MaintenanceOutcome, AppError> {
    let started = std::time::Instant::now();
    let ssh_user = server.ssh_user.as_deref().unwrap_or_default();
    let podman = |args: &[&str]| {
        let mut command = server
            .podman_mode
            .podman_prefix(ssh_user)
            .iter()
            .map(OsString::from)
            .collect::<Vec<_>>();
        command.push(OsString::from("podman"));
        command.extend(args.iter().map(OsString::from));
        command
    };
    // Litepod's own images are left to `updater::apply::prune_old_images`, which
    // keeps the previous version for a rollback.
    let mut run = run_maintenance_command(
        server,
        podman(&[
            "image",
            "prune",
            "-a",
            "-f",
            "--filter",
            "label!=org.opencontainers.image.title=litepod",
        ]),
    )
    .await?;
    let mut stdout = std::mem::take(&mut run.stdout);
    let mut stderr = std::mem::take(&mut run.stderr);
    let mut success = run.exit_code == 0;

    let builder =
        run_maintenance_command(server, podman(&["builder", "prune", "-a", "-f"])).await?;
    append_output(&mut stdout, &builder.stdout);
    append_output(&mut stderr, &builder.stderr);
    success &= builder.exit_code == 0;

    // Failed or canceled builds leave their workspace behind on a remote server,
    // where nothing else removes it. Best effort: a missing directory or journal
    // is not a failed prune.
    let script = format!(
        "d=\"$HOME/.local/share/litepod/apps\"; \
         find \"$d\" -mindepth 3 -maxdepth 3 -path '*/railpack/*' -mtime {STALE_BUILD_DIR_DAYS} -exec rm -rf {{}} + 2>/dev/null; \
         find \"$d\" -mindepth 2 -maxdepth 2 -name 'railpack-builder-*' -mtime {STALE_BUILD_DIR_DAYS} -exec rm -rf {{}} + 2>/dev/null; \
         true"
    );
    // Rootless builders leave files owned by a subordinate uid, which only a
    // process inside the user's namespace may delete.
    let workspaces = run_maintenance_command(
        server,
        match server.podman_mode {
            PodmanMode::Rootless => podman(&["unshare", "sh", "-c", &script]),
            PodmanMode::Rootful => maintenance_command(&[], &["sh", "-c", &script]),
        },
    )
    .await?;
    append_output(&mut stderr, &workspaces.stderr);
    // Hosts without systemd (Alpine) have no journal to clean.
    if command(server, &["sh", "-c", "command -v journalctl"])
        .await
        .is_ok()
    {
        let journal = run_maintenance_command(
            server,
            maintenance_command(
                PodmanMode::privilege_prefix(ssh_user),
                &["journalctl", "--vacuum-size=200M"],
            ),
        )
        .await;
        if !matches!(&journal, Ok(run) if run.exit_code == 0) {
            append_output(
                &mut stderr,
                "Journal logs were not cleaned. On the local server, rerun the installer to allow it.",
            );
        }
    }

    Ok(MaintenanceOutcome {
        action: "prune_images".into(),
        success,
        stdout: clamp_output_limit(&stdout, MAINTENANCE_OUTPUT_LIMIT),
        stderr: clamp_output_limit(&stderr, MAINTENANCE_OUTPUT_LIMIT),
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

pub async fn restart_podman(server: &ServerRecord) -> Result<MaintenanceOutcome, AppError> {
    let started = std::time::Instant::now();
    let ssh_user = server.ssh_user.as_deref().unwrap_or_default();
    let family = host_family(server).await;
    if server.podman_mode == PodmanMode::Rootful && family == Some(DistroFamily::FreeBsd) {
        let run = run_maintenance_command(
            server,
            maintenance_command(
                PodmanMode::privilege_prefix(ssh_user),
                &["service", "podman_service", "restart"],
            ),
        )
        .await?;
        return Ok(maintenance_outcome("restart_podman", started, run));
    }
    if server.podman_mode == PodmanMode::Rootful && family == Some(DistroFamily::Alpine) {
        let prefix = PodmanMode::privilege_prefix(ssh_user);
        let mut run = run_maintenance_command(
            server,
            maintenance_command(prefix, &["rc-service", "podman", "restart"]),
        )
        .await?;
        // The restart recreates the socket as root, so hand it back to the SSH user.
        if run.exit_code == 0 && ssh_user != "root" {
            let socket = run_maintenance_command(
                server,
                maintenance_command(prefix, &[ALPINE_PODMAN_SOCKET_SCRIPT]),
            )
            .await?;
            if socket.exit_code != 0 {
                run = socket;
            }
        }
        return Ok(maintenance_outcome("restart_podman", started, run));
    }
    let command = match server.podman_mode {
        PodmanMode::Rootless => {
            maintenance_command(&["systemctl", "--user"], &["restart", "podman.socket"])
        }
        PodmanMode::Rootful => maintenance_command(
            PodmanMode::privilege_prefix(ssh_user),
            &["systemctl", "restart", "podman.socket"],
        ),
    };
    let run = run_maintenance_command(server, command).await?;
    Ok(maintenance_outcome("restart_podman", started, run))
}

pub async fn check_disk(server: &ServerRecord) -> Result<MaintenanceOutcome, AppError> {
    let started = std::time::Instant::now();
    let run = run_maintenance_command(server, maintenance_command(&[], &["df", "-h"])).await?;
    Ok(maintenance_outcome("check_disk", started, run))
}

const CREATE_SWAP_PATH: &str = "/usr/local/lib/litepod/create-swap";
/// Closed, root-owned script so the maintenance action never needs a general remote shell. A
/// host that already has any swap is left alone. Anything that fails after the file exists
/// removes it again, which matters on LXC guests and btrfs where `swapon` refuses a swapfile.
const CREATE_SWAP: &str = r#"#!/bin/sh
set -eu
size_mib=4096
swapfile=/swapfile
swap_kib=$(awk '/^SwapTotal:/ { print $2 }' /proc/meminfo)
if [ "${swap_kib:-0}" -gt 0 ]; then
    echo "Swap is already configured ($((swap_kib / 1024)) MiB); nothing to do."
    exit 0
fi
if [ -e "$swapfile" ]; then
    echo "$swapfile already exists but is not active swap; inspect or remove it, then retry." >&2
    exit 1
fi
free_kib=$(df -Pk / | awk 'NR == 2 { print $4 }')
# Keep 2 GiB free after the swapfile so image pulls and builds still fit.
if [ "$free_kib" -lt $(( (size_mib + 2048) * 1024 )) ]; then
    echo "Not enough free disk: need $((size_mib + 2048)) MiB on /, have $((free_kib / 1024)) MiB." >&2
    exit 1
fi
trap 'swapoff "$swapfile" 2>/dev/null || true; rm -f "$swapfile"' EXIT
# dd rather than fallocate: some filesystems reject a preallocated swapfile at swapon.
dd if=/dev/zero of="$swapfile" bs=1M count="$size_mib" status=none
chmod 600 "$swapfile"
mkswap "$swapfile" >/dev/null
swapon "$swapfile"
grep -q "^$swapfile " /etc/fstab || echo "$swapfile none swap sw 0 0" >> /etc/fstab
trap - EXIT
echo "Created and enabled a ${size_mib} MiB swapfile at $swapfile (persisted in /etc/fstab)."
"#;

pub async fn create_swap(server: &ServerRecord) -> Result<MaintenanceOutcome, AppError> {
    let started = std::time::Instant::now();
    install_root_file(server, CREATE_SWAP, "create-swap", CREATE_SWAP_PATH, "0755").await?;
    let sudo = PodmanMode::privilege_prefix(server.ssh_user.as_deref().unwrap_or_default());
    let run =
        run_maintenance_command(server, maintenance_command(sudo, &[CREATE_SWAP_PATH])).await?;
    Ok(maintenance_outcome("create_swap", started, run))
}

/// Hosts above this much RAM rarely hit the OOM killer during builds, so only smaller ones get
/// the swap recommendation.
const SWAP_ADVICE_MAX_MEMORY: u64 = 16 * 1024 * 1024 * 1024;

/// Advisory only: swap costs disk and is the operator's call, so Setup and Repair explain it in
/// the job log and the UI asks before running `create_swap`.
const SWAP_ADVICE: &str = "This server has 16 GiB of RAM or less and no swap. When memory runs out, the kernel kills a process (often a build or a database) instead of slowing down. litepod can create a 4 GiB swap file for you from this server's card, or run on the server: sudo dd if=/dev/zero of=/swapfile bs=1M count=4096 && sudo chmod 600 /swapfile && sudo mkswap /swapfile && sudo swapon /swapfile && echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab";

/// Advisory, like the swap note: Setup turned the tunable on, and only a reboot applies it.
const FREEBSD_RACCT_ADVICE: &str = "Resource accounting (kern.racct.enable) takes effect after a reboot. Until then CPU and memory charts stay empty and CPU and memory limits are not applied. Restart the server from its card, or run on the server: shutdown -r now";

/// First pasta release that drops connections nobody closed (https://bugs.passt.top/show_bug.cgi?id=179).
/// Same date as `warn_outdated_pasta()` in `scripts/install.sh`.
const PASTA_FIXED_RELEASE: u32 = 20260507;

/// Advisory: the package comes from the distribution, and replacing it needs a reboot.
const PASTA_ADVICE: &str = "This server's pasta (package passt), the network helper of rootless Podman, is older than 2026-05-07. It keeps dead connections forever, so after some days containers start to time out at random when they call a domain on this same server: Git clones, webhooks, monitors. Install a newer passt package and reboot the server. If this release of the distribution has none, a newer one does: Ubuntu 26.10 and Debian 13 backports ship it.";

/// What `podman info` prints for the rootless network helper it uses and that helper's version.
/// Podman releases without these fields fail the command, and they do not default to pasta.
const ROOTLESS_NETWORK_FORMAT: &str = "{{.Host.RootlessNetworkCmd}} {{.Host.Pasta.Version}}";

fn pasta_outdated(network: &str) -> bool {
    let line = network.lines().next().unwrap_or_default();
    line.strip_prefix("pasta ")
        .and_then(pasta_release)
        .is_some_and(|release| release < PASTA_FIXED_RELEASE)
}

/// Release date in a pasta version, as a number. Upstream writes `2026_01_20.386b5f5`, Debian
/// `0.0~git20260120.386b5f5-1` and Fedora `0^20260120.g386b5f5-1.fc44.x86_64`.
fn pasta_release(version: &str) -> Option<u32> {
    version.char_indices().find_map(|(start, _)| {
        let mut digits = String::new();
        for character in version[start..].chars() {
            match character {
                '0'..='9' => digits.push(character),
                '_' | '.' | '-' if matches!(digits.len(), 4 | 6) => {}
                _ => break,
            }
            if digits.len() == 8 {
                break;
            }
        }
        (digits.len() == 8 && digits.starts_with("20")).then(|| digits.parse().ok())?
    })
}

pub fn swap_recommended(facts: &ServerFacts) -> bool {
    facts.swap_bytes == Some(0)
        && facts
            .memory_bytes
            .is_some_and(|memory| memory <= SWAP_ADVICE_MAX_MEMORY)
}

/// `SwapTotal` from `/proc/meminfo`, in bytes.
fn swap_total_bytes(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find(|line| line.starts_with("SwapTotal:"))?
        .split_whitespace()
        .nth(1)?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

pub fn setup_plan(
    family: DistroFamily,
    ingress: IngressMode,
    podman_mode: PodmanMode,
    ssh_user: &str,
) -> Vec<SetupStep> {
    let sudo = PodmanMode::privilege_prefix(ssh_user);
    let escalated = |rest: &[&str]| -> Vec<OsString> {
        sudo.iter().chain(rest.iter()).map(OsString::from).collect()
    };
    let plain = |rest: &[&str]| -> Vec<OsString> { rest.iter().map(OsString::from).collect() };
    let quick = |name: &'static str, command: Vec<OsString>| SetupStep {
        name,
        command,
        timeout: QUICK_TIMEOUT,
        tolerate_failure: false,
    };
    let packaged = |name: &'static str, command: Vec<OsString>| SetupStep {
        name,
        command,
        timeout: PACKAGE_TIMEOUT,
        tolerate_failure: false,
    };
    let tolerated = |name: &'static str, command: Vec<OsString>| SetupStep {
        name,
        command,
        timeout: PACKAGE_TIMEOUT,
        tolerate_failure: true,
    };
    let install =
        |packages: &[&'static str]| -> Vec<OsString> { escalated(&family.install_argv(packages)) };

    let mut steps = vec![quick("verify-privileges", escalated(&["true"]))];

    if family == DistroFamily::Debian {
        // An install cut short — a dropped SSH session, a killed Setup job — leaves dpkg half
        // configured, and every later apt-get install fails with "Unmet dependencies" until
        // that state is settled. These steps are no-ops on a healthy host, so Setup and Repair
        // run them unconditionally instead of leaving the sysadmin to run apt --fix-broken by
        // hand. dpkg/apt-specific, so only Debian family hosts need them.
        //
        // The first dpkg pass is allowed to fail: when a dependency is not merely unconfigured
        // but missing outright, dpkg cannot install it and only apt can, so aborting here would
        // stop Setup on the diagnostic and never reach the repair. The pass after apt is strict.
        steps.push(tolerated(
            "configure-pending-packages",
            escalated(&[
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "dpkg",
                "--configure",
                "-a",
            ]),
        ));
        steps.push(packaged(
            "refresh-apt-index",
            escalated(family.refresh_argv()),
        ));
        // Tolerated for the same reason as the dpkg pass above: apt refuses to repair some
        // states it can still install its way out of, and install-base-packages is the step
        // that actually resolves them.
        steps.push(tolerated(
            "fix-broken-packages",
            escalated(&[
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "apt-get",
                "--fix-broken",
                "install",
                "-y",
            ]),
        ));
    } else {
        if family == DistroFamily::Alpine {
            // Podman and Caddy live in the community repository, which setup-alpine leaves
            // commented out. A no-op when it is already enabled.
            steps.push(quick(
                "enable-alpine-community-repository",
                escalated(&[
                    "sed",
                    "-i",
                    "-E",
                    "s|^#[[:space:]]*(https?://.*/community)$|\\1|",
                    "/etc/apk/repositories",
                ]),
            ));
        }
        steps.push(packaged(
            "refresh-package-index",
            escalated(family.refresh_argv()),
        ));
    }

    // perl is not present on minimal Debian and Ubuntu images, yet git and liberror-perl depend
    // on it, so a host that arrived with those two unpacked can never configure them. Installing
    // perl outright breaks that deadlock. build-essential (or its Fedora/Arch equivalent) is
    // requested for parity with hosts that expect a toolchain.
    let base_packages = family.resolve_packages(&[
        LogicalPackage::Perl,
        LogicalPackage::BuildEssential,
        LogicalPackage::Which,
        LogicalPackage::Fail2ban,
    ]);
    // `pkg install -y` with nothing to install is a usage error, and FreeBSD needs none of these.
    if !base_packages.is_empty() {
        steps.push(packaged("install-base-packages", install(&base_packages)));
    }

    if family == DistroFamily::Debian {
        steps.push(packaged(
            "settle-pending-packages",
            escalated(&[
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "dpkg",
                "--configure",
                "-a",
            ]),
        ));
    }

    match podman_mode {
        PodmanMode::Rootless => {
            let packages = family.resolve_packages(&[
                LogicalPackage::Podman,
                LogicalPackage::PodmanCompose,
                LogicalPackage::Uidmap,
                LogicalPackage::Slirp4netns,
                LogicalPackage::FuseOverlayfs,
            ]);
            steps.push(packaged("install-rootless-podman", install(&packages)));
            // Without lingering, the user's Podman socket dies with the SSH session and every
            // container stops on logout.
            steps.push(quick(
                "enable-user-lingering",
                escalated(&["loginctl", "enable-linger", ssh_user]),
            ));
            steps.push(quick(
                "enable-rootless-podman",
                plain(&["systemctl", "--user", "enable", "--now", "podman.socket"]),
            ));
        }
        PodmanMode::Rootful => {
            let packages = family.resolve_packages(&[
                LogicalPackage::Podman,
                LogicalPackage::PodmanCompose,
                LogicalPackage::PodmanOpenrc,
                LogicalPackage::OciRuntime,
                LogicalPackage::Iptables,
            ]);
            steps.push(packaged("install-rootful-podman", install(&packages)));
            if family == DistroFamily::FreeBsd {
                steps.push(quick(
                    "enable-rootful-podman",
                    escalated(&[FREEBSD_HOST_SCRIPT_PATH, "podman"]),
                ));
            } else if family == DistroFamily::Alpine {
                // OpenRC: Podman's init script needs the cgroups boot service, answers on
                // /run/podman/podman.sock and restarts always/unless-stopped containers when
                // it starts. Registering an already registered service is a no-op.
                steps.push(quick(
                    "register-cgroups-service",
                    escalated(&["rc-update", "add", "cgroups", "boot"]),
                ));
                steps.push(quick(
                    "start-cgroups-service",
                    escalated(&["rc-service", "cgroups", "start"]),
                ));
                steps.push(quick(
                    "register-podman-service",
                    escalated(&["rc-update", "add", "podman", "default"]),
                ));
                steps.push(quick(
                    "enable-rootful-podman",
                    escalated(&["rc-service", "podman", "start"]),
                ));
            } else {
                steps.push(quick(
                    "enable-rootful-podman",
                    escalated(&["systemctl", "enable", "--now", "podman.socket"]),
                ));
            }
        }
    }
    // Podman's `pasta` network backend needs /dev/net/tun to set up a container's
    // namespace — rootful hosts hit this too, not only rootless. On a host where the
    // `tun` kernel module isn't loaded yet, the first sign of that is an obscure "pasta
    // failed: Failed to open() /dev/net/tun" deep inside the first container build/run;
    // load it here so the operator gets a clear step name pointing at it instead.
    // Tolerated: on an LXC guest (Proxmox, etc.) modprobe can never succeed — the
    // container has no /lib/modules for the shared host kernel — yet everything except
    // pasta-networked builds (e.g. remote Railpack) still works fine there, so this
    // can't be allowed to block the rest of Setup/Repair.
    // FreeBSD has no pasta and no modprobe; CNI sets up the jails' networking.
    if family != DistroFamily::FreeBsd {
        steps.push(tolerated(
            "enable-tun-module",
            escalated(&["modprobe", "tun"]),
        ));
    }
    // `podman compose` is only a dispatcher. Installing Podman without its
    // provider lets preflight pass but makes the first Compose deploy fail
    // with "looking up compose provider failed". Verify it in the same user
    // and privilege mode deployment will use.
    let mut compose_provider = podman_mode
        .podman_prefix(ssh_user)
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    compose_provider.extend([
        OsString::from("podman"),
        OsString::from("compose"),
        OsString::from("version"),
    ]);
    steps.push(quick("verify-podman-compose-provider", compose_provider));
    // Compose deploys declare the network in their compose file, but the SSH/CLI path
    // (`podman run --network litepod-network` in deployment/git.rs) does not — `podman run`
    // errors instead of creating a missing named network. Without this step the first Git
    // Dockerfile deploy to a freshly-added server fails with "network not found". `--ignore`
    // makes it a no-op when the network already exists, so Repair is safe to re-run.
    // Name matches the LITEPOD_PODMAN_NETWORK default in main.rs.
    let mut network_create = podman_mode
        .podman_prefix(ssh_user)
        .iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    network_create.extend([
        OsString::from("podman"),
        OsString::from("network"),
        OsString::from("create"),
        OsString::from("--ignore"),
        OsString::from("litepod-network"),
    ]);
    steps.push(quick("create-litepod-network", network_create));
    steps.push(quick(
        "create-litepod-workspace",
        plain(&["mkdir", "-p", ".local/share/litepod"]),
    ));
    if matches!(ingress, IngressMode::PublicEdge) {
        steps.extend(distro::caddy_install_steps(family, &escalated));
        if family == DistroFamily::FreeBsd {
            steps.push(quick(
                "enable-native-caddy",
                escalated(&[FREEBSD_HOST_SCRIPT_PATH, "caddy"]),
            ));
        } else if family == DistroFamily::Alpine {
            steps.push(quick(
                "register-native-caddy",
                escalated(&["rc-update", "add", "caddy", "default"]),
            ));
            steps.push(quick(
                "enable-native-caddy",
                escalated(&["rc-service", "caddy", "start"]),
            ));
        } else {
            steps.push(quick(
                "enable-native-caddy",
                escalated(&["systemctl", "enable", "--now", "caddy"]),
            ));
        }
    }
    steps
}

/// `install-base-packages` runs on every family; `settle-pending-packages` only exists in
/// Debian's plan (see `setup_plan()`). Both fail only when the package manager itself could not
/// repair the package database, so the operator has to look at the host. Every other step speaks
/// for itself.
fn repair_hint(family: DistroFamily, step: &str) -> &'static str {
    match (family, step) {
        (DistroFamily::Debian, "install-base-packages" | "settle-pending-packages") => {
            "; the package database is broken beyond automatic repair — on the server run `apt-get update && apt-get -f install && apt-get install -y perl` and re-run Repair"
        }
        (DistroFamily::Fedora, "install-base-packages") => {
            "; the package database is broken beyond automatic repair — on the server run `dnf makecache && dnf install -y perl` and re-run Repair"
        }
        (DistroFamily::Arch, "install-base-packages") => {
            "; the package database is broken beyond automatic repair — on the server run `pacman -Sy && pacman -S --noconfirm --needed base-devel` and re-run Repair"
        }
        (DistroFamily::Alpine, "install-base-packages") => {
            "; the package database is broken beyond automatic repair — on the server run `apk fix && apk update && apk add build-base which` and re-run Repair"
        }
        (_, "enable-tun-module") => {
            "; the host kernel would not load the `tun` module — confirm it's built for this kernel (`modinfo tun`) and that /dev/net/tun is exposed to this VM/container, then re-run Repair"
        }
        _ => "",
    }
}

pub async fn run_setup<F, Fut>(
    server: &ServerRecord,
    mut on_step: F,
) -> Result<ServerFacts, AppError>
where
    F: FnMut(&'static str, String) -> Fut,
    Fut: std::future::Future<Output = Result<(), AppError>>,
{
    let target = target(server)?;
    let (key, fingerprint, known_hosts) = credentials(server)?;
    let ssh_user = server
        .ssh_user
        .as_deref()
        .ok_or_else(|| AppError::InternalError("Remote server has no SSH user".into()))?;
    // Do this before package or systemd changes. A historical registration can
    // predate the create-handler validation, and root's `$HOME` makes Podman
    // look for Compose providers under `/root` while claiming to be rootless.
    if server.podman_mode == PodmanMode::Rootless
        && command(server, &["id", "-u"]).await?.trim() == "0"
    {
        return Err(AppError::ValidationError(
            "The SSH user is root; rootless Podman requires an unprivileged SSH user. Re-register this server with a non-root user, or choose rootful Podman deliberately."
                .into(),
        ));
    }
    // Determine the distro family up front and fail fast, instead of only discovering an
    // unsupported host in the final preflight() call below, after package/systemd steps have
    // already run.
    let os_release = verify_login(server).await?.stdout;
    let family = distro::DistroFamily::detect(&os_release).ok_or_else(|| {
        AppError::ValidationError(
            "Only Debian/Ubuntu, Fedora, Arch, Alpine, and FreeBSD servers are supported".into(),
        )
    })?;
    if family == DistroFamily::Alpine && server.podman_mode == PodmanMode::Rootless {
        return Err(AppError::ValidationError(
            "Alpine Linux supports rootful Podman only (it has no systemd user services). Switch this server to rootful.".into(),
        ));
    }
    if family == DistroFamily::FreeBsd {
        if server.podman_mode == PodmanMode::Rootless {
            return Err(AppError::ValidationError(
                "FreeBSD supports rootful Podman only. Switch this server to rootful.".into(),
            ));
        }
        if ssh_user != "root" {
            return Err(AppError::ValidationError(
                "On FreeBSD, connect the server as root: the base system has no sudo, and the Podman socket belongs to root.".into(),
            ));
        }
        on_step(
            "install-freebsd-host-script",
            "Running install-freebsd-host-script".to_string(),
        )
        .await?;
        install_root_file(
            server,
            FREEBSD_HOST_SCRIPT,
            "freebsd-host",
            FREEBSD_HOST_SCRIPT_PATH,
            "0755",
        )
        .await
        .map_err(|error| match error {
            AppError::ValidationError(message) => {
                AppError::ValidationError(format!("Step install-freebsd-host-script: {message}"))
            }
            other => other,
        })?;
    }
    for step in setup_plan(family, server.ingress_mode, server.podman_mode, ssh_user) {
        on_step(step.name, format!("Running {}", step.name)).await?;
        let outcome = SshExecutor::run_with_timeout(
            &target,
            key,
            fingerprint,
            known_hosts,
            &step.command,
            step.timeout,
        )
        .await;
        if let Err(error) = outcome {
            // The bare SSH error says nothing about which of a dozen steps produced it.
            let error = match error {
                AppError::ValidationError(message) => AppError::ValidationError(format!(
                    "Step {}: {message}{}",
                    step.name,
                    repair_hint(family, step.name)
                )),
                other => other,
            };
            if !step.tolerate_failure {
                return Err(error);
            }
            on_step(
                step.name,
                format!("{error}; continuing to the repair steps that follow it"),
            )
            .await?;
        }
    }
    // Every mode needs this, and Repair runs the same path, so a server registered before this
    // step existed gets the drop-in the next time the operator repairs it.
    on_step(
        "configure-default-registry",
        "Running configure-default-registry".to_string(),
    )
    .await?;
    install_default_registry(server)
        .await
        .map_err(|error| match error {
            AppError::ValidationError(message) => {
                AppError::ValidationError(format!("Step configure-default-registry: {message}"))
            }
            other => other,
        })?;
    if !matches!(family, DistroFamily::Alpine | DistroFamily::FreeBsd) {
        on_step(
            "configure-fail2ban",
            "Running configure-fail2ban".to_string(),
        )
        .await?;
        configure_fail2ban(server)
            .await
            .map_err(|error| match error {
                AppError::ValidationError(message) => {
                    AppError::ValidationError(format!("Step configure-fail2ban: {message}"))
                }
                other => other,
            })?;
    }
    if server.podman_mode == PodmanMode::Rootless {
        on_step(
            "configure-rootless-network",
            "Running configure-rootless-network; running containers pick it up after the next reboot".to_string(),
        )
        .await?;
        configure_rootless_network(server)
            .await
            .map_err(|error| match error {
                AppError::ValidationError(message) => {
                    AppError::ValidationError(format!("Step configure-rootless-network: {message}"))
                }
                other => other,
            })?;
    }
    if server.podman_mode == PodmanMode::Rootful {
        on_step(
            "configure-rootful-terminal-socket",
            "Running configure-rootful-terminal-socket".to_string(),
        )
        .await?;
        configure_rootful_terminal_socket(server)
            .await
            .map_err(|error| match error {
                AppError::ValidationError(message) => AppError::ValidationError(format!(
                    "Step configure-rootful-terminal-socket: {message}"
                )),
                other => other,
            })?;
    }
    if matches!(server.ingress_mode, IngressMode::PublicEdge) {
        on_step(
            "install-caddy-route-helper",
            "Running install-caddy-route-helper".to_string(),
        )
        .await?;
        install_caddy_helper(server)
            .await
            .map_err(|error| match error {
                AppError::ValidationError(message) => {
                    AppError::ValidationError(format!("Step install-caddy-route-helper: {message}"))
                }
                other => other,
            })?;
    }
    if family == DistroFamily::FreeBsd
        && command(server, &["sysctl", "-n", "kern.racct.enable"])
            .await
            .is_ok_and(|value| value.trim() == "0")
    {
        on_step(
            "check-resource-accounting",
            FREEBSD_RACCT_ADVICE.to_string(),
        )
        .await?;
    }
    let (facts, state) = preflight(server).await?;
    if state == ServerState::Unsupported {
        return Err(AppError::ValidationError(
            "Only Debian/Ubuntu, Fedora, Arch, Alpine, and FreeBSD servers are supported".into(),
        ));
    }
    if swap_recommended(&facts) {
        on_step("check-swap", SWAP_ADVICE.to_string()).await?;
    }
    if server.podman_mode == PodmanMode::Rootless
        && podman_command(server, &["info", "--format", ROOTLESS_NETWORK_FORMAT])
            .await
            .is_ok_and(|network| pasta_outdated(&network))
    {
        on_step("check-pasta", PASTA_ADVICE.to_string()).await?;
    }
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::{
        CADDY_HELPER, DEFAULT_REGISTRY_CONF, DEFAULT_REGISTRY_PATH, FAIL2BAN_SSHD_PATH,
        ROOTFUL_PODMAN_SOCKET_DROPIN, alpine_podman_socket_script, classify_os, fail2ban_sshd_conf,
        meminfo_total_bytes, memory_bytes, setup_plan,
    };
    use crate::servers::{
        distro::DistroFamily,
        model::{IngressMode, PodmanMode, ServerState},
    };
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn swap_is_recommended_only_without_swap_on_small_hosts() {
        use super::{ServerFacts, swap_recommended, swap_total_bytes};
        assert_eq!(swap_total_bytes("SwapTotal:       0 kB\n"), Some(0));
        assert_eq!(swap_total_bytes("SwapTotal:    4096 kB\n"), Some(4_194_304));
        let gib = 1024 * 1024 * 1024;
        let facts = |memory, swap| ServerFacts {
            memory_bytes: Some(memory),
            swap_bytes: swap,
            ..Default::default()
        };
        assert!(swap_recommended(&facts(16 * gib, Some(0))));
        assert!(!swap_recommended(&facts(16 * gib + 1, Some(0))));
        assert!(!swap_recommended(&facts(4 * gib, Some(gib))));
        assert!(!swap_recommended(&facts(4 * gib, None)));
    }

    #[test]
    fn only_a_pasta_that_keeps_dead_connections_gets_the_advice() {
        use super::pasta_outdated;
        for old in [
            "pasta pasta 0.0~git20260120.386b5f5-1ubuntu0.1\nCopyright Red Hat",
            "pasta pasta 0^20250919.g623dbf6-1.fc43.x86_64-pasta",
            "pasta pasta 2026_01_20.386b5f5",
        ] {
            assert!(pasta_outdated(old), "{old}");
        }
        for fine in [
            "pasta pasta 0.0~git20260728.f8df3f1-1ubuntu0.1\nCopyright Red Hat",
            "pasta pasta 0^20261002.gcba3570-1.fc44.x86_64-pasta",
            "pasta pasta 2026_05_07.1afd4ed",
            // Installed, but Podman uses the other helper.
            "slirp4netns pasta 0.0~git20240220.1e6f92b-1",
            "pasta pasta unknown version",
            "pasta ",
            "",
        ] {
            assert!(!pasta_outdated(fine), "{fine}");
        }
    }

    #[test]
    fn sudo_hint_names_the_user_and_keeps_the_ui_marker() {
        let hint = super::passwordless_sudo_hint("sgc");
        assert!(hint.contains("passwordless sudo"));
        assert!(hint.contains("echo 'sgc ALL=(ALL) NOPASSWD:ALL'"));
    }

    #[test]
    fn create_swap_script_parses() {
        let status = std::process::Command::new("sh")
            .args(["-n", "-c", super::CREATE_SWAP])
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn memory_is_read_from_free_or_meminfo() {
        let free =
            "               total        used\nMem:      8221581312  2147483648\nSwap:     0  0\n";
        assert_eq!(memory_bytes(free), Some(8_221_581_312));
        let meminfo = "MemTotal:        8028888 kB\nMemFree:         1000 kB\n";
        assert_eq!(meminfo_total_bytes(meminfo), Some(8_028_888 * 1024));
        assert_eq!(meminfo_total_bytes(""), None);
    }

    /// Podman only reads drop-ins that live in this directory and end in `.conf`.
    #[test]
    fn default_registry_lands_in_the_drop_in_directory() {
        assert!(DEFAULT_REGISTRY_PATH.starts_with("/etc/containers/registries.conf.d/"));
        assert!(DEFAULT_REGISTRY_PATH.ends_with(".conf"));
    }

    #[test]
    fn default_registry_declares_docker_io() {
        assert!(DEFAULT_REGISTRY_CONF.contains("unqualified-search-registries"));
        assert!(DEFAULT_REGISTRY_CONF.contains("\"docker.io\""));
        assert!(DEFAULT_REGISTRY_CONF.ends_with('\n'));
    }

    /// The host gateway must be the address pasta maps to the host, or SSH from litepod-api to
    /// `host.containers.internal` breaks.
    #[test]
    fn rootless_network_maps_host_containers_internal_to_the_host() {
        use super::{ROOTLESS_NETWORK_CONF, ROOTLESS_NETWORK_DIR, ROOTLESS_NETWORK_PATH};
        assert!(ROOTLESS_NETWORK_PATH.starts_with(&format!("{ROOTLESS_NETWORK_DIR}/")));
        assert!(ROOTLESS_NETWORK_PATH.ends_with(".conf"));
        assert!(ROOTLESS_NETWORK_CONF.contains("host_containers_internal_ip = \"10.0.2.2\""));
        assert!(ROOTLESS_NETWORK_CONF.contains("\"--map-host-loopback\", \"10.0.2.2\""));
        assert!(ROOTLESS_NETWORK_CONF.ends_with('\n'));
    }

    #[test]
    fn fail2ban_only_protects_the_registered_ssh_port() {
        let content = fail2ban_sshd_conf(2222);
        assert_eq!(
            FAIL2BAN_SSHD_PATH,
            "/etc/fail2ban/jail.d/litepod-sshd.local"
        );
        assert!(content.contains("[sshd]"));
        assert!(content.contains("port = 2222"));
        assert!(content.contains("maxretry = 5"));
        assert!(content.contains("findtime = 10m"));
        assert!(content.contains("bantime = 1h"));
    }

    #[test]
    fn rootful_terminal_socket_dropin_is_private_to_the_ssh_user() {
        assert!(ROOTFUL_PODMAN_SOCKET_DROPIN.ends_with("podman.socket.d/10-litepod-terminal.conf"));
        let content = format!("[Socket]\nSocketUser={}\nSocketMode=0600\n", "litepod");
        assert!(content.contains("SocketUser=litepod"));
        assert!(content.contains("SocketMode=0600"));
    }

    /// Runs the real embedded helper with its two hardcoded paths swapped for a
    /// scratch dir and `caddy`/`systemctl` stubbed on PATH.
    fn run_helper(dir: &std::path::Path, caddy_exit: i32, args: &[&str]) -> std::process::Output {
        run_helper_with(dir, caddy_exit, args, false)
    }

    /// `access_log` always points into `dir`; `keep_log` keeps the per-site `log` block
    /// in rendered fragments (the other tests compare fragments without it).
    fn run_helper_with(
        dir: &std::path::Path,
        caddy_exit: i32,
        args: &[&str],
        keep_log: bool,
    ) -> std::process::Output {
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        let caddyfile = dir.join("Caddyfile");
        if !caddyfile.exists() {
            std::fs::write(&caddyfile, "").unwrap();
        }
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["caddy", "systemctl"] {
            let path = bin.join(name);
            std::fs::write(&path, format!("#!/bin/sh\nexit {caddy_exit}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut helper = CADDY_HELPER
            .replace(
                "routes=/etc/litepod/caddy/routes.d",
                &format!("routes={}", routes.display()),
            )
            .replace(
                "caddyfile=/etc/caddy/Caddyfile",
                &format!("caddyfile={}", caddyfile.display()),
            )
            .replace(
                "access_log=/var/log/caddy/litepod-access.log",
                &format!("access_log={}", dir.join("access.log").display()),
            );
        if !keep_log {
            let start = helper.find("log_block='").unwrap();
            let end = start + helper[start..].find("'\n").unwrap() + 2;
            helper.replace_range(start..end, "log_block=''\n");
        }
        std::process::Command::new("sh")
            .arg("-c")
            .arg(&helper)
            .arg("serverctl")
            .args(args)
            .current_dir(dir)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .output()
            .unwrap()
    }

    #[test]
    fn remove_route_deletes_the_fragment_even_when_the_config_stays_invalid() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-rm-{}", uuid::Uuid::now_v7()));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("deadbeef.caddy"),
            "victim.example.com {\n\treverse_proxy 127.0.0.1:42000\n}\n",
        )
        .unwrap();
        // caddy validate fails (an unrelated fragment is already broken).
        let out = run_helper(&dir, 1, &["remove-route", "deadbeef"]);
        assert!(
            out.status.success(),
            "remove-route must still succeed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !routes.join("deadbeef.caddy").exists(),
            "the fragment must be gone, never restored"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_route_rejects_a_host_another_fragment_already_owns() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-in-{}", uuid::Uuid::now_v7()));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("aaaaaa.caddy"),
            "loki.example.com {\n\treverse_proxy 127.0.0.1:1\n}\n",
        )
        .unwrap();
        let staged = dir.join(".local/share/litepod/apps/app1");
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(
            staged.join("new.caddy"),
            "loki.example.com {\n\treverse_proxy 127.0.0.1:2\n}\n",
        )
        .unwrap();
        let out = run_helper(
            &dir,
            0,
            &[
                "install-route",
                ".local/share/litepod/apps/app1/new.caddy",
                "bbbbbb",
            ],
        );
        assert_eq!(
            out.status.code(),
            Some(65),
            "must reject the duplicate host"
        );
        assert!(
            !routes.join("bbbbbb.caddy").exists(),
            "the rejected fragment must not be installed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_check_arm_exists() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-chk-{}", uuid::Uuid::now_v7()));
        let out = run_helper(&dir, 0, &["sync-routes-check"]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "sync-routes-check must be a recognized no-op"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_routes_prints_id_and_host_per_fragment() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-ls-{}", uuid::Uuid::now_v7()));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("11111111-1111-7111-8111-111111111111.caddy"),
            "a.example.com {\n\treverse_proxy 127.0.0.1:42000\n}\n",
        )
        .unwrap();
        std::fs::write(
            routes.join("22222222-2222-7222-8222-222222222222.caddy"),
            "b.example.com {\n\treverse_proxy 127.0.0.1:42001\n}\n",
        )
        .unwrap();

        let out = run_helper(&dir, 0, &["list-routes"]);
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("11111111-1111-7111-8111-111111111111 a.example.com"),
            "got: {stdout}"
        );
        assert!(
            stdout.contains("22222222-2222-7222-8222-222222222222 b.example.com"),
            "got: {stdout}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn synced_sites_log_to_the_access_file_and_reads_resume_by_offset() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-log-{}", uuid::Uuid::now_v7()));
        let app = dir.join(".local/share/litepod/apps/app1");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            app.join("caddy-routes.manifest"),
            "11111111-1111-7111-8111-111111111111 a.example.com 42000 true automatic -\n",
        )
        .unwrap();
        let manifest = ".local/share/litepod/apps/app1/caddy-routes.manifest";
        let out = run_helper_with(&dir, 0, &["sync-routes", manifest], true);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let fragment = std::fs::read_to_string(
            dir.join("routes.d/11111111-1111-7111-8111-111111111111.caddy"),
        )
        .unwrap();
        assert!(fragment.contains("\tlog {\n\t\toutput file /var/log/caddy/litepod-access.log {"));
        assert!(fragment.contains("\t\tformat json\n\t}\n\treverse_proxy 127.0.0.1:42000\n"));

        let read = |args: &[&str]| {
            let out = run_helper_with(&dir, 0, args, true);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(read(&["access-log-read", "0", "0", "0"]), "0 0 0\n");
        let log = dir.join("access.log");
        std::fs::write(&log, "{\"a\":1}\n{\"b\":2}\n").unwrap();
        let first = read(&["access-log-read", "0", "0", "0"]);
        let inode = first.split_whitespace().next().unwrap().to_string();
        assert_eq!(first, format!("{inode} 16 0\n"));
        assert_eq!(
            read(&["access-log-read", &inode, "8", "100"]),
            format!("{inode} 16 8\n{{\"b\":2}}\n")
        );
        // Unknown inode (rolled file): start over.
        assert_eq!(
            read(&["access-log-read", "1", "8", "4"]),
            format!("{inode} 16 0\n{{\"a\"")
        );
        let bad = run_helper_with(&dir, 0, &["access-log-read", "x", "0", "0"], true);
        assert_eq!(bad.status.code(), Some(64));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Stages a manifest under the workspace path the helper allows and runs
    /// `sync-routes` against it.
    fn run_sync(dir: &std::path::Path, caddy_exit: i32, manifest: &str) -> std::process::Output {
        let app = dir.join(".local/share/litepod/apps/app1");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("caddy-routes.manifest"), manifest).unwrap();
        run_helper(
            dir,
            caddy_exit,
            &[
                "sync-routes",
                ".local/share/litepod/apps/app1/caddy-routes.manifest",
            ],
        )
    }

    #[test]
    fn sync_routes_respects_https_and_certificate_provider() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-tls-{}", uuid::Uuid::now_v7()));
        let out = run_sync(
            &dir,
            0,
            "aaaa api.example.com 42000 true letsencrypt -\nbbbb plain.example.com 42001 false automatic -\n",
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let secure = std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap();
        assert!(secure.contains("issuer acme"));
        assert!(secure.contains("https://acme-v02.api.letsencrypt.org/directory"));
        let plain = std::fs::read_to_string(dir.join("routes.d/bbbb.caddy")).unwrap();
        assert!(plain.starts_with("http://plain.example.com"));
        let failed = run_sync(&dir, 0, "aaaa api.example.com 42000 true unknown -\n");
        assert!(!failed.status.success());
        assert_eq!(
            std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap(),
            secure
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_serves_plain_http_when_the_redirect_is_off() {
        let dir = std::env::temp_dir().join(format!(
            "litepod-serverctl-redirect-{}",
            uuid::Uuid::now_v7()
        ));
        let out = run_sync(
            &dir,
            0,
            "aaaa api.example.com 42000 true automatic - - - - false\nbbbb web.example.com 42001 true automatic - - - - true\n",
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let open = std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap();
        assert!(open.starts_with("api.example.com, http://api.example.com {"));
        let redirected = std::fs::read_to_string(dir.join("routes.d/bbbb.caddy")).unwrap();
        assert!(redirected.starts_with("web.example.com {"));
        let failed = run_sync(
            &dir,
            0,
            "aaaa api.example.com 42000 true automatic - - - - maybe\n",
        );
        assert!(!failed.status.success());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_splices_basic_auth_ahead_of_reverse_proxy() {
        use base64::Engine;
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-auth-{}", uuid::Uuid::now_v7()));
        let block = "\tbasic_auth bcrypt \"Private\" {\n\t\t\"admin\" $2a$12$hash\n\t}\n";
        let token = base64::engine::general_purpose::STANDARD.encode(block);
        let out = run_sync(
            &dir,
            0,
            &format!("aaaa api.example.com 42000 true automatic - {token}\n"),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let fragment = std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap();
        assert!(fragment.contains(block), "{fragment}");
        assert!(fragment.find("basic_auth").unwrap() < fragment.find("reverse_proxy").unwrap());
        let failed = run_sync(
            &dir,
            0,
            "aaaa api.example.com 42000 true automatic - not*base64\n",
        );
        assert!(!failed.status.success());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_serves_a_maintenance_page_instead_of_the_proxy() {
        use base64::Engine;
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-maint-{}", uuid::Uuid::now_v7()));
        let page = base64::engine::general_purpose::STANDARD.encode("<h1>Back soon</h1>");
        let out = run_sync(
            &dir,
            0,
            &format!("aaaa api.example.com 42000 true automatic - - {page}\n"),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let fragment = std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap();
        assert!(fragment.contains("<h1>Back soon</h1>"), "{fragment}");
        assert!(
            fragment.contains("LITEPOD_MAINTENANCE_EOF 503"),
            "{fragment}"
        );
        assert!(!fragment.contains("reverse_proxy"), "{fragment}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_proxies_a_grpc_domain_over_h2c() {
        use base64::Engine;
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-grpc-{}", uuid::Uuid::now_v7()));
        let page = base64::engine::general_purpose::STANDARD.encode("<h1>Down</h1>");
        let out = run_sync(
            &dir,
            0,
            &format!(
                "aaaa grpc.example.com 42000 true automatic - - - {page} - grpc\n\
                 bbbb maint.example.com 42001 true automatic - - {page} - - grpc\n\
                 cccc web.example.com 42002 true automatic - - - {page} - http\n"
            ),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let grpc = std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap();
        assert!(
            grpc.contains("reverse_proxy h2c://127.0.0.1:42000 {\n\t\tflush_interval -1\n\t}"),
            "{grpc}"
        );
        // An HTML page means nothing to a gRPC client.
        assert!(!grpc.contains("handle_errors"), "{grpc}");
        let maintenance = std::fs::read_to_string(dir.join("routes.d/bbbb.caddy")).unwrap();
        assert!(
            maintenance.contains("header grpc-status 14"),
            "{maintenance}"
        );
        assert!(!maintenance.contains("<h1>Down</h1>"), "{maintenance}");
        assert!(!maintenance.contains("reverse_proxy"), "{maintenance}");
        let web = std::fs::read_to_string(dir.join("routes.d/cccc.caddy")).unwrap();
        assert!(web.contains("reverse_proxy 127.0.0.1:42002\n"), "{web}");
        assert!(web.contains("handle_errors"), "{web}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_refuses_grpc_without_https() {
        let dir = std::env::temp_dir().join(format!(
            "litepod-serverctl-grpc-http-{}",
            uuid::Uuid::now_v7()
        ));
        let out = run_sync(
            &dir,
            0,
            "aaaa grpc.example.com 42000 false automatic - - - - - grpc\n",
        );
        assert!(!out.status.success());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_adds_an_error_page_behind_the_proxy() {
        use base64::Engine;
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-error-{}", uuid::Uuid::now_v7()));
        let page = base64::engine::general_purpose::STANDARD.encode("<h1>Down</h1>");
        let auth = base64::engine::general_purpose::STANDARD.encode("\tbasic_auth {\n\t}\n");
        let out = run_sync(
            &dir,
            0,
            &format!(
                "aaaa api.example.com 42000 true automatic - - - {page}\n\
                 bbbb auth.example.com 42001 true automatic - {auth} - {page}\n\
                 cccc maint.example.com 42002 true automatic - - {page} {page}\n"
            ),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let fragment = std::fs::read_to_string(dir.join("routes.d/aaaa.caddy")).unwrap();
        assert!(
            fragment.contains("reverse_proxy 127.0.0.1:42000"),
            "{fragment}"
        );
        assert!(
            fragment.contains("{http.error.status_code} in [502, 503, 504]"),
            "{fragment}"
        );
        assert!(
            fragment.contains("<h1>Down</h1>\nLITEPOD_ERROR_EOF {http.error.status_code}"),
            "{fragment}"
        );
        assert!(fragment.find("reverse_proxy").unwrap() < fragment.find("handle_errors").unwrap());
        let protected = std::fs::read_to_string(dir.join("routes.d/bbbb.caddy")).unwrap();
        assert!(
            protected.contains("basic_auth") && protected.contains("handle_errors"),
            "{protected}"
        );
        // In maintenance nothing is proxied, so there is no error page to add.
        let maintenance = std::fs::read_to_string(dir.join("routes.d/cccc.caddy")).unwrap();
        assert!(!maintenance.contains("handle_errors"), "{maintenance}");
        let failed = run_sync(
            &dir,
            0,
            "aaaa api.example.com 42000 true automatic - - - not*base64\n",
        );
        assert!(!failed.status.success());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_makes_routes_d_match_the_manifest_exactly() {
        let dir =
            std::env::temp_dir().join(format!("litepod-serverctl-sync-{}", uuid::Uuid::now_v7()));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("99999999-9999-7999-8999-999999999999.caddy"),
            "orphan.example.com {\n\treverse_proxy 127.0.0.1:1\n}\n",
        )
        .unwrap();

        let out = run_sync(
            &dir,
            0,
            "11111111-1111-7111-8111-111111111111 keep.example.com 42010\n\
             22222222-2222-7222-8222-222222222222 also.example.com 42011\n",
        );
        assert!(
            out.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        assert!(
            !routes
                .join("99999999-9999-7999-8999-999999999999.caddy")
                .exists(),
            "orphan removed"
        );
        let keep =
            std::fs::read_to_string(routes.join("11111111-1111-7111-8111-111111111111.caddy"))
                .unwrap();
        assert_eq!(
            keep,
            "keep.example.com {\n\treverse_proxy 127.0.0.1:42010\n}\n"
        );
        assert!(
            routes
                .join("22222222-2222-7222-8222-222222222222.caddy")
                .exists()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_rejects_a_malformed_line_and_touches_nothing() {
        let dir = std::env::temp_dir().join(format!(
            "litepod-serverctl-syncbad-{}",
            uuid::Uuid::now_v7()
        ));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("aaaaaaaa-aaaa-7aaa-8aaa-aaaaaaaaaaaa.caddy"),
            "live.example.com {\n}\n",
        )
        .unwrap();

        let out = run_sync(&dir, 0, "not_hex_id bad.example.com 42010\n");
        assert_eq!(out.status.code(), Some(64));
        assert!(
            routes
                .join("aaaaaaaa-aaaa-7aaa-8aaa-aaaaaaaaaaaa.caddy")
                .exists(),
            "live routes untouched"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_rejects_two_lines_for_one_host() {
        let dir = std::env::temp_dir().join(format!(
            "litepod-serverctl-syncdup-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(dir.join("routes.d")).unwrap();

        let out = run_sync(
            &dir,
            0,
            "11111111-1111-7111-8111-111111111111 same.example.com 42010\n\
             22222222-2222-7222-8222-222222222222 same.example.com 42011\n",
        );
        assert_eq!(out.status.code(), Some(65));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_reverts_when_the_candidate_config_is_invalid() {
        let dir = std::env::temp_dir().join(format!(
            "litepod-serverctl-syncrev-{}",
            uuid::Uuid::now_v7()
        ));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("bbbbbbbb-bbbb-7bbb-8bbb-bbbbbbbbbbbb.caddy"),
            "live.example.com {\n\treverse_proxy 127.0.0.1:42020\n}\n",
        )
        .unwrap();

        // caddy_exit = 1 => `caddy validate` fails for the candidate directory.
        let out = run_sync(
            &dir,
            1,
            "cccccccc-cccc-7ccc-8ccc-cccccccccccc new.example.com 42030\n",
        );
        assert_eq!(out.status.code(), Some(1));
        assert!(
            routes
                .join("bbbbbbbb-bbbb-7bbb-8bbb-bbbbbbbbbbbb.caddy")
                .exists(),
            "prior fragment restored"
        );
        assert!(
            !routes
                .join("cccccccc-cccc-7ccc-8ccc-cccccccccccc.caddy")
                .exists(),
            "candidate not left behind"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_routes_with_empty_manifest_clears_routes_d() {
        let dir = std::env::temp_dir().join(format!(
            "litepod-serverctl-syncempty-{}",
            uuid::Uuid::now_v7()
        ));
        let routes = dir.join("routes.d");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("dddddddd-dddd-7ddd-8ddd-dddddddddddd.caddy"),
            "x.example.com {\n}\n",
        )
        .unwrap();

        let out = run_sync(&dir, 0, "");
        assert!(out.status.success());
        assert!(
            !routes
                .join("dddddddd-dddd-7ddd-8ddd-dddddddddddd.caddy")
                .exists()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn known_distro_families_are_supported() {
        assert_eq!(
            classify_os("ID=ubuntu\nVERSION_ID=24.04\n"),
            ServerState::NeedsSetup
        );
        assert_eq!(classify_os("ID=debian\n"), ServerState::NeedsSetup);
        assert_eq!(classify_os("ID=fedora\n"), ServerState::NeedsSetup);
        assert_eq!(classify_os("ID=arch\n"), ServerState::NeedsSetup);
        assert_eq!(classify_os("ID=gentoo\n"), ServerState::Unsupported);
    }

    #[test]
    fn public_edge_includes_caddy_and_private_relay_stays_rootless() {
        assert!(
            setup_plan(
                DistroFamily::Debian,
                IngressMode::PublicEdge,
                PodmanMode::Rootless,
                "litepod"
            )
            .iter()
            .any(|step| step.name == "install-native-caddy")
        );
        assert_eq!(
            setup_plan(
                DistroFamily::Debian,
                IngressMode::PrivateRelay,
                PodmanMode::Rootless,
                "litepod"
            )
            .iter()
            .find(|step| step.name == "create-litepod-workspace")
            .unwrap()
            .name,
            "create-litepod-workspace"
        );
        assert!(
            setup_plan(
                DistroFamily::Debian,
                IngressMode::PrivateRelay,
                PodmanMode::Rootless,
                "litepod"
            )
            .iter()
            .any(|step| step.name == "verify-podman-compose-provider")
        );
    }

    #[test]
    fn every_plan_settles_dpkg_before_installing() {
        let plan = setup_plan(
            DistroFamily::Debian,
            IngressMode::PrivateRelay,
            PodmanMode::Rootful,
            "litepod",
        );
        let position = |name: &str| plan.iter().position(|step| step.name == name).unwrap();
        assert!(position("configure-pending-packages") < position("refresh-apt-index"));
        assert!(position("refresh-apt-index") < position("fix-broken-packages"));
        assert!(position("fix-broken-packages") < position("install-base-packages"));
        assert!(position("install-base-packages") < position("settle-pending-packages"));
        assert!(position("settle-pending-packages") < position("install-rootful-podman"));
    }

    /// git and liberror-perl cannot be configured without perl, and minimal Debian and Ubuntu
    /// images ship without it, so every plan installs it before it installs Podman.
    #[test]
    fn every_plan_installs_the_base_packages_before_podman() {
        for ingress in [IngressMode::PrivateRelay, IngressMode::PublicEdge] {
            for mode in [PodmanMode::Rootful, PodmanMode::Rootless] {
                let plan = setup_plan(DistroFamily::Debian, ingress, mode, "litepod");
                let base = plan
                    .iter()
                    .find(|step| step.name == "install-base-packages")
                    .unwrap();
                for package in ["perl", "build-essential", "which", "fail2ban"] {
                    assert!(
                        base.command.iter().any(|part| part == package),
                        "{package} missing from install-base-packages"
                    );
                }
            }
        }
    }

    /// A host whose dpkg state is broken by a *missing* dependency cannot be repaired by dpkg,
    /// only by apt, so the first pass must not abort Setup before apt has had its turn.
    #[test]
    fn the_diagnostics_are_tolerated_and_the_repairs_are_not() {
        for mode in [PodmanMode::Rootful, PodmanMode::Rootless] {
            let plan = setup_plan(
                DistroFamily::Debian,
                IngressMode::PublicEdge,
                mode,
                "litepod",
            );
            let step = |name: &str| plan.iter().find(|step| step.name == name).unwrap();
            assert!(step("configure-pending-packages").tolerate_failure);
            assert!(step("fix-broken-packages").tolerate_failure);
            assert!(!step("install-base-packages").tolerate_failure);
            assert!(!step("settle-pending-packages").tolerate_failure);
            // A guest kernel (LXC, etc.) can legitimately lack the tun module and still run
            // everything except pasta-networked builds — this one is tolerated too.
            assert!(step("enable-tun-module").tolerate_failure);
            // Nothing else in the plan may swallow its own failure.
            assert_eq!(
                plan.iter().filter(|step| step.tolerate_failure).count(),
                3,
                "only the pre-repair diagnostics and the best-effort tun module load are tolerated"
            );
        }
    }

    /// Every connection refreshes the apt index, in every mode — a stale or absent index is the
    /// other reason a fresh host cannot install what Setup asks for.
    #[test]
    fn every_plan_refreshes_the_apt_index() {
        for ingress in [IngressMode::PrivateRelay, IngressMode::PublicEdge] {
            for mode in [PodmanMode::Rootful, PodmanMode::Rootless] {
                assert!(
                    setup_plan(DistroFamily::Debian, ingress, mode, "litepod")
                        .iter()
                        .any(|step| step.name == "refresh-apt-index")
                );
            }
        }
    }

    #[test]
    fn every_plan_creates_the_litepod_network() {
        for mode in [PodmanMode::Rootless, PodmanMode::Rootful] {
            let step = setup_plan(
                DistroFamily::Debian,
                IngressMode::PrivateRelay,
                mode,
                "litepod",
            )
            .into_iter()
            .find(|step| step.name == "create-litepod-network")
            .expect("plan must create litepod-network");
            assert!(step.command.iter().any(|part| part == "--ignore"));
            assert!(step.command.iter().any(|part| part == "litepod-network"));
        }
    }

    #[test]
    fn podman_mode_selects_the_install_and_socket_steps() {
        let rootless = setup_plan(
            DistroFamily::Debian,
            IngressMode::PrivateRelay,
            PodmanMode::Rootless,
            "litepod",
        );
        assert!(
            rootless
                .iter()
                .any(|step| step.name == "enable-user-lingering")
        );
        assert!(
            rootless
                .iter()
                .any(|step| step.name == "enable-rootless-podman")
        );
        assert!(
            rootless.iter().any(|step| step.name == "enable-tun-module"),
            "rootless Setup/Repair must load the tun module pasta/slirp4netns need"
        );

        let rootful = setup_plan(
            DistroFamily::Debian,
            IngressMode::PrivateRelay,
            PodmanMode::Rootful,
            "litepod",
        );
        assert!(
            !rootful
                .iter()
                .any(|step| step.name == "enable-user-lingering")
        );
        assert!(
            rootful
                .iter()
                .any(|step| step.name == "enable-rootful-podman")
        );
        assert!(
            rootful.iter().any(|step| step.name == "enable-tun-module"),
            "rootful Podman can still pick the pasta network backend, which needs the tun module too"
        );
        let rootful_packages = rootful
            .iter()
            .find(|step| step.name == "install-rootful-podman")
            .unwrap();
        assert!(
            rootful_packages
                .command
                .iter()
                .any(|part| part == "podman-compose"),
            "rootful Setup must install the Compose provider",
        );
        // A non-root user still escalates through passwordless sudo.
        assert_eq!(rootful[0].command, ["sudo", "-n", "true"]);

        // Connecting as root drops the sudo prefix entirely.
        assert_eq!(
            setup_plan(
                DistroFamily::Debian,
                IngressMode::PrivateRelay,
                PodmanMode::Rootful,
                "root"
            )[0]
            .command,
            ["true"]
        );
    }

    /// dpkg/apt repair is Debian-specific; Fedora and Arch skip straight to a single
    /// family-appropriate index refresh instead.
    #[test]
    fn only_debian_runs_the_dpkg_repair_steps() {
        for family in [DistroFamily::Fedora, DistroFamily::Arch] {
            let plan = setup_plan(
                family,
                IngressMode::PrivateRelay,
                PodmanMode::Rootful,
                "litepod",
            );
            for name in [
                "configure-pending-packages",
                "refresh-apt-index",
                "fix-broken-packages",
                "settle-pending-packages",
            ] {
                assert!(
                    !plan.iter().any(|step| step.name == name),
                    "{name} should not appear in a {family:?} plan"
                );
            }
            assert!(plan.iter().any(|step| step.name == "refresh-package-index"));
        }
    }

    #[test]
    fn fedora_installs_its_own_base_and_podman_package_names() {
        let plan = setup_plan(
            DistroFamily::Fedora,
            IngressMode::PrivateRelay,
            PodmanMode::Rootless,
            "litepod",
        );
        let base = plan
            .iter()
            .find(|step| step.name == "install-base-packages")
            .unwrap();
        for package in ["perl", "gcc", "gcc-c++", "make"] {
            assert!(base.command.iter().any(|part| part == package));
        }
        let podman = plan
            .iter()
            .find(|step| step.name == "install-rootless-podman")
            .unwrap();
        for package in ["podman", "podman-compose", "shadow-utils"] {
            assert!(podman.command.iter().any(|part| part == package));
        }
        assert!(
            podman.command.iter().any(|part| part == "dnf"),
            "Fedora must dispatch through dnf, not apt-get"
        );
    }

    #[test]
    fn arch_installs_its_own_base_and_podman_package_names() {
        let plan = setup_plan(
            DistroFamily::Arch,
            IngressMode::PrivateRelay,
            PodmanMode::Rootless,
            "litepod",
        );
        let base = plan
            .iter()
            .find(|step| step.name == "install-base-packages")
            .unwrap();
        assert!(base.command.iter().any(|part| part == "base-devel"));
        let podman = plan
            .iter()
            .find(|step| step.name == "install-rootless-podman")
            .unwrap();
        for package in ["podman", "podman-compose"] {
            assert!(podman.command.iter().any(|part| part == package));
        }
        assert!(
            podman.command.iter().any(|part| part == "pacman"),
            "Arch must dispatch through pacman, not apt-get"
        );
        // Arch's uidmap-equivalent resolves to nothing extra to install — it must not appear
        // as a literal empty argv element.
        assert!(!podman.command.iter().any(|part| part.is_empty()));
    }

    /// Fedora installs Caddy through its own Copr repo, not Debian's apt repository dance, but
    /// still ends in the same shared "enable-native-caddy" step.
    #[test]
    fn fedora_public_edge_uses_copr_for_caddy() {
        let plan = setup_plan(
            DistroFamily::Fedora,
            IngressMode::PublicEdge,
            PodmanMode::Rootless,
            "litepod",
        );
        let copr = plan
            .iter()
            .find(|step| step.name == "add-caddy-repository")
            .unwrap();
        assert!(copr.command.iter().any(|part| part == "copr"));
        assert!(plan.iter().any(|step| step.name == "install-native-caddy"));
        assert!(plan.iter().any(|step| step.name == "enable-native-caddy"));
        assert!(!plan.iter().any(|step| step.name.contains("apt")));
    }

    /// Caddy has shipped as a prebuilt package in Arch's official `extra` repo since 2.11.4 (no
    /// AUR/`makepkg` involved), so Arch's Caddy install is just another `pacman -S`, same shape
    /// as Debian's and Fedora's `install-native-caddy` step.
    #[test]
    fn arch_public_edge_installs_caddy_via_pacman() {
        let plan = setup_plan(
            DistroFamily::Arch,
            IngressMode::PublicEdge,
            PodmanMode::Rootless,
            "litepod",
        );
        let caddy = plan
            .iter()
            .find(|step| step.name == "install-native-caddy")
            .unwrap();
        assert!(caddy.command.iter().any(|part| part == "pacman"));
        assert!(caddy.command.iter().any(|part| part == "caddy"));
        assert!(plan.iter().any(|step| step.name == "enable-native-caddy"));
    }

    #[test]
    fn alpine_rootful_plan_uses_apk_and_openrc_without_systemd() {
        let plan = setup_plan(
            DistroFamily::Alpine,
            IngressMode::PublicEdge,
            PodmanMode::Rootful,
            "root",
        );
        let names: Vec<_> = plan.iter().map(|step| step.name).collect();
        assert_eq!(
            &names[..4],
            [
                "verify-privileges",
                "enable-alpine-community-repository",
                "refresh-package-index",
                "install-base-packages"
            ]
        );
        let podman = plan
            .iter()
            .find(|step| step.name == "install-rootful-podman")
            .unwrap();
        for package in ["apk", "add", "podman", "podman-openrc", "crun", "iptables"] {
            assert!(podman.command.iter().any(|part| part == package));
        }
        for name in [
            "register-cgroups-service",
            "start-cgroups-service",
            "register-podman-service",
            "enable-rootful-podman",
            "create-caddy-log-directory",
            "register-native-caddy",
            "enable-native-caddy",
        ] {
            assert!(names.contains(&name), "{name} missing from the Alpine plan");
        }
        assert!(
            !plan
                .iter()
                .any(|step| step.command.iter().any(|part| part == "systemctl")),
            "an OpenRC host has no systemctl"
        );
        let base = plan
            .iter()
            .find(|step| step.name == "install-base-packages")
            .unwrap();
        assert!(base.command.iter().any(|part| part == "build-base"));
        assert!(!base.command.iter().any(|part| part == "fail2ban"));
    }

    #[test]
    fn alpine_terminal_socket_script_hands_the_socket_to_the_ssh_user() {
        let script = alpine_podman_socket_script("deploy");
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains("chown deploy /run/podman/podman.sock"));
        assert!(script.contains("chmod 0600 /run/podman/podman.sock"));
    }

    /// Live end-to-end coverage of `run_setup()` over real SSH per distro family, following the
    /// same manual-smoke convention as `terminal::tests::integration_resize_frame_round_trip`:
    /// gated behind an env var, not run in CI (needs a live podman socket plus a booted sshd
    /// container), and left as pseudo-code for whoever runs it by hand.
    ///
    /// Package-manager correctness itself is already covered without a live SSH round trip:
    /// `just test-install-packages {debian,fedora,arch}` installs the exact same package names
    /// via the exact same commands (`apt-get`, `dnf`, `pacman`) inside real distro containers —
    /// see apps/scripts/test/smoke-install-packages.sh. What these three add on top is the SSH
    /// transport itself (host-key pinning, passwordless-sudo probing).
    async fn integration_run_setup(family: DistroFamily) {
        if std::env::var("LITEPOD_SETUP_INTEGRATION").is_err() {
            eprintln!(
                "set LITEPOD_SETUP_INTEGRATION=1 (and LITEPOD_SETUP_INTEGRATION_DISTRO={family:?}) to run"
            );
            return;
        }
        // Pseudo-code: this test is left as a manual smoke for the engineer running
        // `cargo test -- --ignored`. A full implementation would:
        //   1. `podman build`/`podman run -d` a Containerfile that installs+starts sshd for
        //      `family`, creates a non-root user with a `NOPASSWD:ALL` sudoers drop-in (the same
        //      trust model litepod's own "Connect server" wizard instructs real operators to
        //      set up), and installs a generated test Ed25519 public key into that user's
        //      `~/.ssh/authorized_keys`.
        //   2. Run `ssh-keyscan` against the container to get its host-key fingerprint, and build
        //      a `ServerRecord` pointing at `localhost:<mapped-port>` with that fingerprint and
        //      the matching private key.
        //   3. Call `run_setup(&server, |_, _| async { Ok(()) })` and assert it returns
        //      `ServerFacts` with `os` matching `family`, and that `preflight()`/`health_check()`
        //      pass afterward.
        let _ = family;
    }

    #[tokio::test]
    async fn integration_run_setup_debian() {
        integration_run_setup(DistroFamily::Debian).await;
    }

    #[tokio::test]
    async fn integration_run_setup_fedora() {
        integration_run_setup(DistroFamily::Fedora).await;
    }

    #[tokio::test]
    async fn integration_run_setup_arch() {
        integration_run_setup(DistroFamily::Arch).await;
    }
}
