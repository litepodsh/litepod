bash <<'LITEPOD_TUNNEL'
set -euo pipefail
umask 077
[[ $(id -un) == '{user}' ]] || {{ echo 'Run as {user}'; exit 1; }}
[[ -d /run/systemd/system ]] || {{ echo 'Requires systemd'; exit 1; }}
run_root() {{ if (( EUID )); then sudo -n "$@"; else "$@"; fi; }}
run_root true
# Desktop installs (Omarchy/Arch, Fedora Workstation, Ubuntu Desktop) ship without a running sshd.
if [[ ! -x /usr/bin/ssh ]] || [[ ! -x /usr/sbin/sshd && ! -x /usr/bin/sshd ]]; then
    if command -v apt-get >/dev/null; then
        run_root apt-get update -qq
        run_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq openssh-client openssh-server
    elif command -v dnf >/dev/null; then run_root dnf install -y -q openssh-clients openssh-server
    elif command -v pacman >/dev/null; then run_root pacman -S --needed --noconfirm openssh
    elif command -v zypper >/dev/null; then run_root zypper --non-interactive install openssh
    else echo 'Install the OpenSSH client and server, then run this again'; exit 1
    fi
fi
listening() {{ ss -Hltn 'sport = :22' | grep -q .; }}
if ! listening; then
    run_root ssh-keygen -A
    run_root systemctl enable --now sshd.service 2>/dev/null || run_root systemctl enable --now ssh.service
    sleep 2
    listening || {{ echo 'OpenSSH server is not listening on port 22'; exit 1; }}
fi
dir="$HOME/.ssh/litepod-{id}"
mkdir -p "$dir"
chmod 700 "$HOME/.ssh" "$dir"
touch "$HOME/.ssh/authorized_keys"
chmod 600 "$HOME/.ssh/authorized_keys"
while IFS= read -r key; do
    grep -qxF "$key" "$HOME/.ssh/authorized_keys" || printf '\n%s\n' "$key" >> "$HOME/.ssh/authorized_keys"
done <<'KEYS'
{key}
KEYS
if [[ ! -f "$dir/key" ]]; then
    policy=$(ssh -G -p {receiver_port} {host} 2>/dev/null)
    if ! grep -E '^pubkeyaccepted(algorithms|keytypes) ' <<< "$policy" | grep -Eq '[ ,]ssh-ed25519(,|$)' ||
       ! ssh-keygen -q -t ed25519 -N '' -f "$dir/key"; then
        ssh-keygen -q -t ecdsa -b 256 -N '' -f "$dir/key"
    fi
fi
printf '%s' '{receiver}' > "$dir/known_hosts"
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
Wants=network-online.target
After=network-online.target
[Service]
User={user}
WorkingDirectory=~
# SELinux on Fedora denies systemd executing ssh directly; env runs it in the service domain.
ExecStart=/usr/bin/env /usr/bin/ssh -NT -F .ssh/litepod-{id}/config litepod
Restart=always
RestartSec=10
NoNewPrivileges=yes
[Install]
WantedBy=multi-user.target
UNIT
run_root systemctl daemon-reload
run_root systemctl enable "$unit"
run_root systemctl restart "$unit"
for key in /etc/ssh/ssh_host_{{ed25519,ecdsa}}_key.pub; do
    if [[ -f "$key" ]]; then ssh-keygen -lf "$key"; fi
done
LITEPOD_TUNNEL
