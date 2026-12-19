#!/usr/bin/env bash
# CI and release both use a private rootless socket. Local runs can supply Podman Machine's.
set -euo pipefail
cd "$(dirname "$0")/../api"

if [[ $(uname -s) == Darwin ]]; then
    export PKG_CONFIG_PATH="/opt/homebrew/opt/libxml2/lib/pkgconfig:/opt/homebrew/opt/libxslt/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
    if [[ -z ${PODMAN_SOCKET:-} ]]; then
        socket=$(podman machine inspect --format '{{.ConnectionInfo.PodmanSocket.Path}}')
        export PODMAN_SOCKET="unix://$socket"
    fi
elif [[ -z ${PODMAN_SOCKET:-} ]]; then
    socket=$(mktemp -d)/podman.sock
    export PODMAN_SOCKET="unix://$socket"
    podman system service --time=0 "$PODMAN_SOCKET" &
    service=$!
    trap 'kill "$service" 2>/dev/null || true; wait "$service" || true; rm -f "$socket"; rmdir "${socket%/*}"' EXIT
    for _ in {1..100}; do
        [[ -S $socket ]] && break
        kill -0 "$service"
        sleep 0.1
    done
fi
podman --url "$PODMAN_SOCKET" info >/dev/null

tests=(
    deployment::git::containerfile::tests::local_containerfile_build
    deployment::git::railpack::tests::local_railpack_transfer_rejects_partial_output
    deployment::git::railpack::tests::only_a_successful_builder_can_publish_output
    deployment::queue::tests::cleanup_preserves_active_jobs_through_a_burst_and_worker_cleanup
    deployment::queue::tests::restart_keeps_waiting_runs_queued_and_deletion_protected
    deployment::queue::tests::same_application_jobs_are_claimed_in_fifo_order
    deployment::queue::tests::memory_wait_allows_a_smaller_job_and_can_be_canceled
    volume_backup::run::tests::replacement_requires_a_complete_tar_before_stopping_the_app
    volume_backup::run::tests::local_volume_archive_round_trip
)
# libtest exits successfully when a renamed filter matches zero tests.
cargo test --locked --features saml --bin litepod-api "$@" -- --test-threads=1 --include-ignored --exact "${tests[@]}" |
    awk -v count="${#tests[@]}" '{ print } /test result: ok/ && $4 == count { ok=1 } END { exit !ok }'
