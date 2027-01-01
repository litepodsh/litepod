#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=install.sh
source "${script_dir}/install.sh"

assert_eq() {
	local expected="$1" actual="$2"
	if [[ "${expected}" != "${actual}" ]]; then
		printf 'expected %q, got %q\n' "${expected}" "${actual}" >&2
		exit 1
	fi
}

assert_fails() {
	if "$@"; then
		printf 'expected command to fail: %q\n' "$*" >&2
		exit 1
	fi
}

wipe_called=false
fake_wipe() {
	wipe_called=true
}

fake_manifest_ok() {
	return 0
}

fake_manifest_fails() {
	return 1
}

assert_eq stable "$(parse_channel)"
assert_eq stable "$(parse_channel --stable)"
assert_fails parse_channel --stable --wipe
assert_fails parse_channel --next --stable
assert_eq next "$(parse_channel --next)"
assert_eq stable "$(parse_channel --wipe)"
# Exercise dispatch without touching Podman or the filesystem.
(
    uname() { echo Linux; }
    wipe_only() { echo removed; }
    print_install_intro() { exit 91; }
    assert_eq removed "$(main --wipe)"
    wipe_only() { return 42; }
    status=0
    main --wipe || status=$?
    assert_eq 42 "$status"
)
assert_eq next "$(parse_channel --next --wipe)"
assert_eq next "$(parse_channel --wipe --next)"
has_wipe_flag --wipe
has_wipe_flag --next --wipe
assert_fails has_wipe_flag --next
can_change_channel stable stable false
can_change_channel stable next true
can_change_channel stable next false
can_change_channel next stable false
assert_fails can_change_channel next stable true
assert_fails parse_channel --unknown
help_text="$(bash "${script_dir}/install.sh" --help)"
assert_eq "${help_text}" "$(bash -s -- --help < "${script_dir}/install.sh")"
assert_eq 'Usage: bash install.sh [--next | --stable] [--wipe] [--domain DOMAIN]' "${help_text%%$'\n'*}"
[[ "$help_text" == *LITEPOD_PUBLIC_IP=*LITEPOD_HTTPS_DOMAIN=*LITEPOD_HOST_USER* ]]
should_run_installer_main '' bash
should_run_installer_main scripts/install.sh scripts/install.sh
assert_fails should_run_installer_main scripts/install.sh bash

parse_install_options --domain panel.example.com --next
assert_eq panel.example.com "${install_domain_arg}"
assert_eq next "$(parse_channel "${install_channel_args[@]}")"
assert_fails parse_install_options --domain
assert_fails parse_install_options --domain --next
assert_fails parse_install_options --domain a.example.com --domain b.example.com
assert_eq '' "$(LITEPOD_HTTPS_DOMAIN= read_install_https_domain 127.0.0.1)"
LITEPOD_HTTPS_DOMAIN=https://example.com assert_fails read_install_https_domain 127.0.0.1
for sockets in false true; do
	write_install_https_config panel.example.com "${sockets}" | python3 -c '
import json, sys
servers = json.load(sys.stdin)["apps"]["http"]["servers"]
https, http = servers["srv0"], servers["litepod_http"]
assert https["routes"][0]["@id"] == "litepod-server-domain"
assert https["routes"][0]["handle"][0]["upstreams"] == [{"dial": "litepod-api:6001"}]
assert [route["handle"][0]["status_code"] for route in http["routes"]] == [308, 404]
if sys.argv[1] == "true":
    assert http["listen"] == ["fd/3"] and https["listen"] == ["fd/4", "fdgram/5"]
else:
    assert http["listen"] == [":80"] and https["listen"] == [":443"]
' "${sockets}"
done
# Versions come only from version.json: the installer keeps no pinned copy.
if grep -q 'FALLBACK_' "${script_dir}/install.sh"; then echo "install.sh pins a fallback version" >&2; exit 1; fi

manifest_env="$(mktemp)"
trap 'rm -f -- "${manifest_env}"' EXIT
printf '%s\n' 'LITEPOD_VERSION_MANIFEST_URL=https://existing.test/litepod/version.json' > "${manifest_env}"
assert_eq 'https://existing.test/litepod/version.json' \
	"$(LITEPOD_VERSION_MANIFEST_URL= select_manifest_url "${manifest_env}")"
assert_eq 'https://override.test/litepod/version.json' \
	"$(LITEPOD_VERSION_MANIFEST_URL=https://override.test/litepod/version.json select_manifest_url "${manifest_env}")"
assert_eq 'https://litepod.sh/version.json' \
	"$(LITEPOD_VERSION_MANIFEST_URL= select_manifest_url /tmp/litepod-no-such-env)"
assert_fails confirm_channel_wipe stable next fake_wipe stdin <<<'no'
assert_eq false "${wipe_called}"

# The explicit test-only source exercises the same stdin fallback used when
# curl | bash has no usable controlling TTY.
confirm_channel_wipe stable next fake_wipe stdin <<<$'yes\nWIPE stable TO INSTALL next'
assert_eq true "${wipe_called}"

wipe_called=false
assert_fails resolve_then_confirm_channel_wipe stable next fake_manifest_fails fake_wipe stdin <<<$'yes\nWIPE stable TO INSTALL next'
assert_eq false "${wipe_called}"

resolve_then_confirm_channel_wipe stable next fake_manifest_ok fake_wipe stdin <<<$'yes\nWIPE stable TO INSTALL next'
assert_eq true "${wipe_called}"

declare -a fake_podman_calls=()
fake_exists_status=1
podman_user_run() {
	fake_podman_calls+=("$*")
	if [[ "$1:$2:$3" == podman:container:exists || "$1:$2:$3" == podman:volume:exists ]]; then
		return "${fake_exists_status}"
	fi
	return 0
}

assert_eq 0 "$(podman_object_is_absent volume missing; printf '%s' "$?")"
fake_exists_status=0
assert_fails podman_object_is_absent volume present
fake_exists_status=125
assert_fails podman_object_is_absent volume unknown

fake_exists_status=1
podman_user_run() {
	fake_podman_calls+=("$*")
	if [[ "$1" == podman-compose ]]; then
		return 2
	fi
	if [[ "$1:$2:$3" == podman:container:exists || "$1:$2:$3" == podman:volume:exists ]]; then
		return 1
	fi
	return 0
}
compose_file=/tmp/not-used
cleanup_compose_stack

podman_user_run() {
	if [[ "$1" == podman-compose ]]; then
		return 2
	fi
	if [[ "$1:$2:$3" == podman:container:exists && "$4" == litepod-api ]]; then
		return 0
	fi
	return 1
}
assert_fails cleanup_compose_stack

fake_workload_container_present=true
fake_workload_volume_present=true
podman_user_run() {
	if [[ "$1:$2" == podman:ps ]]; then
		[[ "${fake_workload_container_present}" == true ]] && printf '%s\n' litepod-workload
		return 0
	fi
	if [[ "$1:$2:$3" == podman:container:exists ]]; then
		[[ "${fake_workload_container_present}" == true ]] && return 0 || return 1
	fi
	if [[ "$1:$2" == podman:inspect ]]; then
		if [[ "$*" == *'.Mounts'* ]]; then
			[[ "${fake_workload_volume_present}" == true ]] && printf '%s\n' litepod-managed-test
		else
			printf '%s\n' '<no value>'
		fi
		return 0
	fi
	if [[ "$1:$2:$3" == podman:volume:ls ]]; then
		[[ "${fake_workload_volume_present}" == true ]] && printf '%s\n' litepod-managed-test
		return 0
	fi
	if [[ "$1:$2:$3" == podman:volume:inspect ]]; then
		printf '%s\n' '<no value>'
		return 0
	fi
	if [[ "$1:$2:$3" == podman:volume:exists ]]; then
		[[ "${fake_workload_volume_present}" == true ]] && return 0 || return 1
	fi
	if [[ "$1:$2:$3" == podman:rm:-f ]]; then
		fake_workload_container_present=false
		return 0
	fi
	if [[ "$1:$2:$3" == podman:volume:rm ]]; then
		fake_workload_volume_present=false
		return 0
	fi
	return 2
}
cleanup_deployed_workloads
assert_eq false "${fake_workload_container_present}"
assert_eq false "${fake_workload_volume_present}"

podman_user_run() {
	if [[ "$1:$2" == podman:ps ]]; then
		printf '%s\n' litepod-workload
		return 0
	fi
	if [[ "$1:$2:$3" == podman:container:exists ]]; then
		return 0
	fi
	if [[ "$1:$2" == podman:inspect ]]; then
		[[ "$*" == *'.Mounts'* ]] || printf '%s\n' '<no value>'
		return 0
	fi
	if [[ "$1:$2:$3" == podman:volume:ls ]]; then
		return 0
	fi
	if [[ "$1:$2:$3" == podman:rm:-f ]]; then
		return 2
	fi
	return 1
}
assert_fails cleanup_deployed_workloads

for old_pasta in 'pasta pasta 0.0~git20260120.386b5f5-1ubuntu0.1'$'\n''Copyright Red Hat' \
	'pasta pasta 0^20250919.g623dbf6-1.fc43.x86_64-pasta' 'pasta pasta 2026_01_20.386b5f5'; do
	[[ "$(warn_outdated_pasta "${old_pasta}" 2>&1)" == *'older than 2026-05-07'* ]]
done
for fine_pasta in 'pasta pasta 0.0~git20260728.f8df3f1-1ubuntu0.1' 'pasta pasta 2026_05_07.1afd4ed' \
	'slirp4netns pasta 0.0~git20240220.1e6f92b-1' 'pasta pasta unknown version' ''; do
	assert_eq '' "$(warn_outdated_pasta "${fine_pasta}" 2>&1)"
done

# The API only enforces the token if the generated compose hands it over.
grep -q '^      SETUP_TOKEN: \\${SETUP_TOKEN:-}$' "${script_dir}/install.sh"

printf '%s\n' 'install channel tests passed'
