#!/usr/bin/env bash
# Linux con systemd e Incus ya inicializado. No crea ni adopta huéspedes.
set -euo pipefail
cd -- "$(dirname -- "$0")"
[[ $EUID == 0 ]] || { echo 'Ejecuta como root' >&2; exit 1; }
for tool in incus jq blkid systemctl /usr/bin/python3 /usr/lib/systemd/systemd-socket-proxyd; do
    command -v "$tool" >/dev/null || { echo "Falta $tool" >&2; exit 1; }
done
/usr/bin/python3 -I -c 'import sys; sys.exit(sys.version_info < (3, 9))'
incus query 'local:/1.0/storage-pools/lp-vms?project=default' | jq -e '.name == "lp-vms"' >/dev/null
incus query 'local:/1.0/networks/lpbr0?project=default' | jq -e '.managed and .type == "bridge"' >/dev/null
install -D -m755 incus-host.sh /usr/local/libexec/litepod-incus-host
install -m755 litepod-{iso,runner}.py /usr/local/libexec/
install -m644 litepod-iso.service litepod-runner.socket litepod-runner@.service \
    litepod-display@.{socket,service} litepod-report.{service,timer} /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now litepod-iso.service litepod-runner.socket litepod-report.timer
systemctl start litepod-report.service
/usr/bin/python3 -I /usr/local/libexec/litepod-runner.py displays
