#!/bin/sh
# Runs in the isolated, non-root Railpack build container. The API transfers
# only the prepared build inputs into this container; it never mounts /data.
set -eu

: "${IMAGE_TAG:?IMAGE_TAG is required}"
: "${CONTEXT_DIR:?CONTEXT_DIR is required}"
: "${PLAN_DIR:?PLAN_DIR is required}"
: "${OUT_DIR:?OUT_DIR is required}"

RAILPACK_FRONTEND="${RAILPACK_FRONTEND:-ghcr.io/railwayapp/railpack-frontend}"
BUILDKIT_ADDR="unix:///tmp/buildkit-runtime/buildkitd.sock"
BUILDKIT_LOG="$OUT_DIR/buildkitd.log"

# Decide before exporting application variables. A clean builder has no cache mount.
ENV_FILE="$PLAN_DIR/build-env"
set --
if [ "${RAILPACK_CLEAN_BUILD:-true}" = false ] && [ -d /litepod-cache ]; then
    # BuildKit does not invalidate cached steps when secret values change.
    scope=$(printf '%s\n' "$RAILPACK_CACHE_SCOPE" "$(uname -m)" | cat - "$ENV_FILE" | sha256sum)
    if [ "$(cat /litepod-cache/scope 2>/dev/null || true)" != "$scope" ]; then
        rm -rf /litepod-cache/state
        printf '%s\n' "$scope" > /litepod-cache/scope
    fi
    root=/litepod-cache/state
    echo "==> Persistent application cache enabled"
else
    root=/tmp/buildkit
    set -- "$@" --no-cache
    echo "==> Clean build: no cache read or written"
fi

export XDG_RUNTIME_DIR=/tmp/buildkit-runtime
mkdir -p "$XDG_RUNTIME_DIR"
buildkitd --rootless --addr "$BUILDKIT_ADDR" --root "$root" \
    --oci-worker-snapshotter=auto --oci-worker-gc >"$BUILDKIT_LOG" 2>&1 &
BUILDKIT_PID=$!
cleanup_buildkit() {
    if [ -n "${MONITOR_PID:-}" ]; then
        kill "$MONITOR_PID" 2>/dev/null || true
    fi
    kill "$BUILDKIT_PID" 2>/dev/null || true
    wait "$BUILDKIT_PID" 2>/dev/null || true
}
trap cleanup_buildkit EXIT INT TERM

attempt=0
until buildctl --addr "$BUILDKIT_ADDR" debug workers -v >"$OUT_DIR/workers" 2>/dev/null; do
    attempt=$((attempt + 1))
    if ! kill -0 "$BUILDKIT_PID" 2>/dev/null || [ "$attempt" -ge 300 ]; then
        echo "BuildKit failed to become ready" >&2
        cat "$BUILDKIT_LOG" >&2 || true
        exit 1
    fi
    sleep 0.1
done

awk '/worker.snapshotter:/ { print "==> BuildKit snapshotter: " $NF }' "$OUT_DIR/workers"

# Build-time environment. The API writes one KEY=VALUE per line so values never
# appear in argv (visible to anything that can read the process table).
KEYS=""
if [ -f "$ENV_FILE" ]; then
    KEYS=$(cut -d= -f1 < "$ENV_FILE" | grep -v '^$' || true)
fi
if [ -n "$KEYS" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
        [ -z "$line" ] && continue
        export "$line"
    done < "$ENV_FILE"
fi

# Railpack compiles those variables into BuildKit secret references, so every
# one of them has to be handed to buildctl as a secret or the build aborts with
# "secret NAME: not found". Only the names go through argv; buildctl reads the
# values from the environment exported above.
for key in $KEYS; do
    set -- "$@" --secret "id=$key,env=$key"
done

# Report sustained cgroup stalls once, without affecting buildctl's exit code.
monitor_pressure() {
    while sleep 15; do
        if awk '/^full / { split($2, a, "="); high = a[2]+0 >= 10 } END { exit !high }' /sys/fs/cgroup/memory.pressure; then
            echo 'Warning: high build memory pressure. Increase build RAM or reduce parallelism.' >&2
            return
        fi
    done
}
MONITOR_PID=""
if [ -r /sys/fs/cgroup/memory.pressure ]; then
    monitor_pressure &
    MONITOR_PID=$!
fi

echo "==> Building image $IMAGE_TAG"
buildctl --addr "$BUILDKIT_ADDR" build \
    --progress plain \
    --local "context=$CONTEXT_DIR" \
    --local "dockerfile=$PLAN_DIR" \
    --frontend=gateway.v0 \
    --opt "source=$RAILPACK_FRONTEND" \
    --opt filename=railpack-plan.json \
    "$@" \
    --output "type=docker,name=$IMAGE_TAG,dest=$OUT_DIR/image.tar"

if [ "$root" = /litepod-cache/state ]; then
    buildctl --addr "$BUILDKIT_ADDR" prune --keep-storage 4096 >/dev/null ||
        echo "Warning: could not trim the build cache" >&2
fi
echo "==> Build finished"
