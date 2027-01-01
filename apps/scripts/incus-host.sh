#!/usr/bin/env bash
# Local admin only. Requires an initialized Incus daemon, jq, a dedicated
# dir pool (lp-vms) and managed NAT bridge (lpbr0) in the default project.
# Debian 13 minimal: include qemu-system-modules-spice and gdisk.
# report requires write access to /run/litepod-host.
set -euo pipefail
vm=local:forgejo-windows-01
inc() { incus --project default "$@"; }
case ${1:-} in
  attach|eject)
    # Host only. Import verified ISOs into lp-vms before attaching them.
    case ${2:-} in
      windows) volume=lp-windows; priority=10 ;;
      virtio) volume=lp-virtio; priority=0 ;;
      *) echo 'Expected windows or virtio' >&2; exit 2 ;;
    esac
    guest=$(incus query 'local:/1.0/instances/forgejo-windows-01?project=default')
    jq -e '.type == "virtual-machine" and .config["user.litepod"] == "forgejo-windows" and .status == "Stopped"' <<<"$guest" >/dev/null || { echo 'Expected stopped runner VM' >&2; exit 1; }
    if [[ $1 == attach ]]; then
      incus query "local:/1.0/storage-pools/lp-vms/volumes/custom/$volume?project=default" |
        jq -e '.content_type == "iso"' >/dev/null
      inc config device add "$vm" "$volume" disk pool=lp-vms source="$volume" boot.priority="$priority"
    else
      jq -e --arg v "$volume" '.devices[$v] | .type == "disk" and .pool == "lp-vms" and .source == $v' <<<"$guest" >/dev/null
      inc config device remove "$vm" "$volume"
    fi
    ;;
  report)
    version=$(incus query 'local:/1.0?project=default' | jq -er '.environment.server_version | strings')
    dir=/run/litepod-host
    install -d -m 755 "$dir"
    tmp=$(mktemp "$dir/.version.XXXXXX")
    printf '%s\n' "$version" > "$tmp"
    chmod 644 "$tmp"
    mv -f "$tmp" "$dir/incus-version"
    ;;
  create)
    # If disk or TPM setup fails, inspect with info and repair manually;
    # never overwrite or auto-delete a partially configured guest.
    incus query 'local:/1.0/storage-pools/lp-vms?project=default' | jq -e '.driver == "dir"' >/dev/null
    incus query 'local:/1.0/networks/lpbr0?project=default' | jq -e '.managed and .type == "bridge" and .config["ipv4.nat"] == "true"' >/dev/null
    inc init "$vm" --empty --vm --no-profiles --storage lp-vms --network lpbr0 \
      -c limits.cpu=6 -c limits.memory=12GiB -c security.secureboot=true \
      -c user.litepod=forgejo-windows
    inc config device set "$vm" root size=200GiB
    inc config device add "$vm" tpm tpm
    ;;
  start|stop|info|delete)
    [[ $(inc config get "$vm" user.litepod) == forgejo-windows ]] || exit 1
    if [[ $1 == delete ]]; then
      read -rp 'Type DELETE forgejo-windows-01 to permanently remove the VM and its disk: ' answer
      [[ $answer == 'DELETE forgejo-windows-01' ]] || exit 1
    fi
    inc "$1" "$vm"
    ;;
  *) echo 'Usage: bash incus-host.sh report|create|info|start|stop|delete|attach windows|attach virtio|eject windows|eject virtio' >&2; exit 2 ;;
esac
