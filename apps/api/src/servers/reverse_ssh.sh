bash <<'LITEPOD_TUNNEL'
set -euo pipefail
umask 077
[[ $(id -un) == '{user}' ]] || {{ echo 'Run as {user}'; exit 1; }}
[[ -d /run/systemd/system && -x /usr/bin/ssh ]] || {{ echo 'Requires systemd and OpenSSH'; exit 1; }}
run_root() {{ if (( EUID )); then sudo -n "$@"; else "$@"; fi; }}
run_root true
dir="$HOME/.ssh/litepod-{id}"
mkdir -p "$dir"
chmod 700 "$HOME/.ssh" "$dir"
touch "$HOME/.ssh/authorized_keys"
chmod 600 "$HOME/.ssh/authorized_keys"
grep -qxF '{key}' "$HOME/.ssh/authorized_keys" || printf '\n%s\n' '{key}' >> "$HOME/.ssh/authorized_keys"
[[ -f "$dir/key" ]] || ssh-keygen -q -t ed25519 -N '' -f "$dir/key"
printf '%s\n' '[{host}]:{receiver_port} {receiver}' > "$dir/known_hosts"
cat > "$dir/config" <<'CONFIG'
Host litepod
    HostName {host}
    Port {receiver_port}
    User {token}
    IdentityFile ~/.ssh/litepod-{id}/key
    IdentitiesOnly yes
    UserKnownHostsFile ~/.ssh/litepod-{id}/known_hosts
    GlobalKnownHostsFile /dev/null
    StrictHostKeyChecking yes
    BatchMode yes
    ExitOnForwardFailure yes
    ConnectTimeout 10
    ServerAliveInterval 15
    ServerAliveCountMax 3
    RemoteForward 127.0.0.1:{port} 127.0.0.1:22
CONFIG
unit=litepod-tunnel-{id}.service
run_root tee "/etc/systemd/system/$unit" >/dev/null <<'UNIT'
[Unit]
Description=Litepod reverse SSH tunnel
After=network-online.target
[Service]
User={user}
WorkingDirectory=~
ExecStart=/usr/bin/ssh -NT -F .ssh/litepod-{id}/config litepod
Restart=always
RestartSec=10
NoNewPrivileges=yes
[Install]
WantedBy=multi-user.target
UNIT
run_root systemctl daemon-reload
run_root systemctl enable "$unit"
run_root systemctl restart "$unit"
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
LITEPOD_TUNNEL
