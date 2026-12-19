# Installing litepod

This covers first-time setup on a new machine, including Podman resource sizing —
skip to [Resource sizing](#resource-sizing) if Podman is already installed.

## Linux update channels

Use the default stable channel for production releases, or choose next for builds published
ahead of stable:

```bash
curl -fsSL https://litepod.sh/install.sh | bash
curl -fsSL https://litepod.sh/install.sh | bash -s -- --next
```

The corresponding removal script is published at
`https://litepod.sh/uninstall.sh`.

On an existing installation, **System** shows the running version, channel and command
to switch. Run it on the server using the same Podman user, mode and installation
directory as the original install. For an existing rootful installation, run Bash
as root with `LITEPOD_MODE=rootful`. Before starting Next, the installer verifies a
recovery point for the running Stable release. Allow space for a full copy of the
Litepod data volume and temporary database snapshots. The panel pauses briefly.

To return to Stable:

```bash
curl -fsSL https://litepod.sh/install.sh | bash -s -- --stable
```

If Stable supports the current database migrations, the installer keeps the current
state. Otherwise it offers to restore the dated pre-Next recovery point with its
matching release. Review the listed resources before confirming. Restoring rolls back
Litepod configuration and records, including changes to apps and secrets. Application
volumes stay on their servers. Workloads created on Next may need manual reconciliation.

After an interrupted activation, rerun the command with the same account and installation
directory to recover the previous channel. Once it is healthy, repeat the command to try
again. Each switch leaves a private `.channel-point.*` directory with data and secrets.
When reclaiming disk space, keep the points referenced by `.channel-stable` and
`.channel-pending`.

## Enable HTTPS for the panel

On a public self-hosted server, the bundled Caddy can issue and renew a trusted
certificate for your panel domain.

On a new Linux installation, point the domain at the server and open ports 80
and 443 before running the installer. Enter the domain at the HTTPS prompt, or
pass it with `--domain` for unattended installs:

```bash
curl -fsSL https://litepod.sh/install.sh | bash -s -- --domain panel.example.com
```

The installer verifies HTTPS before showing the URL and token for the first account.
If verification times out, correct DNS or firewall settings and rerun the same
installer to resume.

To enable HTTPS from an existing panel:

1. Point the domain's DNS `A` record to the server's public IPv4 address. If the
   domain has an `AAAA` record, it must also reach Caddy over IPv6.
2. Allow inbound TCP on ports 80 and 443 and make sure those connections reach
   Caddy.
3. After signing in as a system administrator, open **System → Instance →
   General → Server domain**. Enter the domain without `https://` and a contact
   email, enable **HTTPS**, choose **Automatic (Caddy)**, and save.
4. Once Caddy validates the domain and issues the certificate, open
   `https://your-domain` to verify that the panel loads over HTTPS.

## macOS / Windows (local development, via Podman Desktop)

1. Install [Podman Desktop](https://podman-desktop.io/). On first launch it creates a
   Podman machine — a Linux VM that actually runs your containers, since Podman has no
   native macOS/Windows runtime.
2. Size the machine before starting the stack (see [Resource sizing](#resource-sizing)
   below). Undersized machines are the main cause of Railpack build failures/timeouts.
3. From `apps/`, follow the [Quick Start](README.md#quick-start-local-development) in
   the README.

## Linux (staging / server)

Native Podman on Linux runs directly on the host — there is no VM, so there is nothing
to size beyond the host itself meeting the recommendations below.

```sh
git clone <repository-url> litepod
cd litepod/apps
sudo bash scripts/install-staging.sh
```

The installer prints detected CPU/RAM and, on small hosts, recommends a
`Max concurrent builds` value for Settings → Build Configuration. See
[README.md](README.md#staging--server-deploy-linux-only) for the full walkthrough.

## Resource sizing

Each Railpack deployment runs its BuildKit worker inside a temporary, isolated
rootless-Podman build container. It has no application-data mount. BuildKit
uses the namespace-scoped privileges needed for nested build cgroups; configure
optional CPU and RAM caps per application in **Advanced → Build resources**.
Those caps apply to that application's Docker or Railpack builds. Concurrent
builds still need enough aggregate host capacity.

| Setup | Minimum | Recommended | Notes |
|---|---|---|---|
| Single build at a time | 2 CPU / 4 GiB | 4 CPU / 4 GiB | Fine for sequential deploys |
| 2+ concurrent Railpack builds | 4 CPU / 4 GiB | **8 CPU / 8 GiB** | What this project's queue defaults to (`max_concurrent_builds = 3`) |

If you can't give the machine/host that much, lower `Max concurrent builds` in
Settings → Build Configuration (down to `1` serializes all builds, which is always
safe — just slower) instead of leaving the default and hitting stalls.

### Resizing the Podman machine (macOS/Windows)

**GUI (Podman Desktop):** Settings (gear icon, bottom-left) → **Resources** tab → find
your machine card → adjust the CPU/Memory sliders → **Update**. Podman Desktop stops
and restarts the machine to apply the change — anything running in it stops briefly.

**CLI:**

```sh
podman machine stop
podman machine set --cpus 8 --memory 8192
podman machine start
```

After a resize, start litepod's infrastructure stack again:

```sh
cd apps
just compose
```

New litepod static, Dockerfile, and Railpack deployments use Podman's
`unless-stopped` restart policy. Once Podman is available again, applications
that were not explicitly stopped return automatically; an application stopped
by the user remains stopped. Existing applications receive this policy on
their next redeploy. Compose applications keep the `restart:` policy declared
in their own Compose YAML.

### Linux

No VM step — just make sure the host itself meets the table above.
`scripts/install-staging.sh` checks this automatically and warns if the host is
undersized. It enables `podman-restart.service` for rootful Podman. Rootless
installs also enable a dedicated `litepod-stack.service` user unit that brings
the complete litepod Compose stack up after a server reboot.

Verify the service with the command matching that scope:

```sh
# Rootful
systemctl is-enabled podman-restart.service

# Rootless (replace deploy with LITEPOD_PODMAN_USER)
deploy_uid=$(id -u deploy)
sudo -u deploy env \
  XDG_RUNTIME_DIR="/run/user/$deploy_uid" \
  DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$deploy_uid/bus" \
  systemctl --user is-enabled podman.socket litepod-stack.service
```

Both rootless units must report `enabled`; rerun `scripts/install.sh` as the
same installation user to repair them.

## Preparing a remote application server

For Direct SSH and Reverse SSH, the **SSH management key type** defaults to
Ed25519. You can also choose ECDSA P-256, ML-DSA-44 + Ed25519, or ML-DSA-87 +
P-384 when the OpenSSH client running inside Litepod supports them. The remote
account must accept the selected type. Litepod tests a new login before setup
and stops if authentication fails. This choice leaves existing keys, the host
fingerprint and the separate reverse tunnel key unchanged.

For **Direct SSH**, remote servers must be directly reachable by SSH from the litepod host, running
Debian, Ubuntu, Fedora, or Arch Linux. Use a dedicated unprivileged deployment user for rootless
Podman. Add the key litepod generates in **Servers** to that user's
`~/.ssh/authorized_keys`; use `chmod 700 ~/.ssh` and `chmod 600
~/.ssh/authorized_keys`. litepod verifies the server's ED25519 fingerprint before
the first command and refuses a changed key until a sysadmin confirms it.

Setup needs non-interactive `sudo` only to install/upgrade Podman prerequisites,
configure subordinate IDs and linger, enable the Podman user socket, and—on a
public-edge server—install/reload the narrow root-owned Caddy route helper. It
does not grant litepod a general remote shell or expose the Podman API over TCP.
Setup also installs `podman-compose` and verifies the selected user's
`podman compose version`; rerun Repair after upgrading an already-registered
server that reports a missing Compose provider.

For **public edge**, configure DNS directly to the remote public IP/hostname
and allow inbound TCP 80/443; native Caddy on that host obtains certificates.
For **private relay**, leave DNS on litepod's central public address and do not
open remote HTTP/S ports: traffic uses a supervised key-only SSH forward to an
application loopback port. Public edge is the lower-overhead choice when a
server can safely receive Internet traffic; private relay is for LAN-only
servers. A **private-only** server cannot receive public domains.

After reboot, litepod reconciles remote Caddy fragments and relays for running
applications. If a route is unhealthy, run Health check then Repair from
Servers. Repair validates Caddy before reload and preserves the old route on
failure. Check the application's loopback listener with a redeploy/start when
the server is healthy but a relay cannot be recreated.

### Reverse SSH for self-hosted Litepod

After updating Litepod, a sysadmin can open **System → Instance → General →
Reverse SSH**, check the DNS name or IPv4 address of the Litepod host (it is
filled in with the address you opened the panel at) and the receiver port, then
enable the receiver. Use a direct DNS record without an HTTP-only proxy.
The port is 7022 by default; receivers saved before it was configurable keep
2222. Pick another one if something on the host already publishes it, such as
Forgejo or Gitea SSH. The host and port can only change while no reverse SSH
server is registered, because their tunnels dial that address.
Allow inbound TCP on that port at the Litepod host and provider firewall. On Podman,
Litepod starts a private, unprivileged gateway container to publish that port
independently of API updates. Native installations listen directly.

This is off by default. No reinstall or manual environment edit is required.
For unattended installation, set `LITEPOD_REVERSE_SSH_HOST=panel.example.com`
when running `scripts/install.sh`. The setting saved in the panel takes
precedence and persists across updates on both channels.

1. In **Servers → Connect server**, select **Reverse SSH**. Choose **Private
   Relay** for public apps or **Private Only** for internal workloads.
2. On the remote Linux server, use the selected SSH account with passwordless
   sudo. It needs Bash, systemd, OpenSSH listening on 127.0.0.1:22 and outbound
   TCP to the receiver port. Run the copied script within ten minutes. Keep it private. If it
   expires before pairing, generate a new one in the wizard.
3. Test the connection, compare the fingerprint with the one printed on the
   remote server, confirm it and continue setup. No inbound firewall rule is
   needed on the remote server.

The script adds the management public key to `~/.ssh/authorized_keys` and
generates a separate tunnel key on the remote. The systemd unit
`litepod-tunnel-<server-id>.service` retries after disconnects and starts at
boot. Use `systemctl status` and `journalctl -u` with that unit for diagnostics.
The receiver only accepts the assigned loopback forward. Keep the Litepod
encryption key stable across updates because it also protects the receiver
identity.

Deleting the server revokes tunnel access. On the remote, disable and stop the
unit with `sudo systemctl disable --now litepod-tunnel-<server-id>.service`,
remove its file from `/etc/systemd/system/`, run `sudo systemctl daemon-reload`,
and remove the corresponding `~/.ssh/litepod-<server-id>` directory and **only**
the matching management key from `authorized_keys`. After removing all reverse SSH servers,
disable the receiver in **System → Instance → General** and close the receiver port.

## Lost your sysadmin password?

Self-hosted installs configure `RESEND_API_KEY` as optional in
`scripts/install.sh`, so the "Forgot password" link on the login page silently
succeeds without sending an email when the variable is unset. The same applies
when the original inbox is gone. litepod ships an operator CLI inside the
`litepod-api` container that talks directly to the local SQLite database
(`/var/lib/litepod/litepod.db`):

```bash
# See who the sysadmins are (id, email, name, 2FA status, created_at).
podman exec litepod-api litepod-api list-sysadmins

# Reset a sysadmin's password. The new password is prompted; sessions are
# revoked, so the operator signs in again immediately.
podman exec -it litepod-api litepod-api reset-password --email admin@example.com

# No TTY? Print a strong random password on stdout.
podman exec litepod-api litepod-api reset-password --email admin@example.com --generate

# Lost access to the authenticator app? Clear 2FA so the next login skips it.
podman exec -it litepod-api litepod-api reset-2fa --email admin@example.com

# The original inbox is dead? Move the account to a new email.
podman exec -it litepod-api litepod-api change-email \
    --email admin@example.com --new-email admin@newdomain.test
```

All four subcommands share the same fail-fast checks as the API process: the
binary refuses to run unless `HASH_SECRET` and `ENCRYPTION_KEY` are set in the
container environment (which they always are on a standard install). The
underlying database update is one transaction per command, so a partially-run
recovery is not possible.

To rehearse the recovery path against a local dev database without touching a
running install, use the `just ops-dev` recipe from the repository root:

```bash
just ops-dev list-sysadmins
just ops-dev reset-password --email admin@example.com --generate
```
