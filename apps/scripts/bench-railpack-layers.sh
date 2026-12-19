#!/usr/bin/env bash
# Run with the same rootless Podman user as Litepod. No application files or network.
set -euo pipefail
image=${RAILPACK_BUILDER_IMAGE:-localhost/litepod-railpack-builder:rootless-v4}
[[ $(podman info --format '{{.Host.Security.Rootless}}') == true ]] || {
    echo 'Requires rootless Podman' >&2
    exit 1
}
for trial in 1 2 3; do
    for driver in native overlayfs auto; do
        echo "trial=$trial requested=$driver"
        podman run --rm --pull=never -i --privileged --network=none -v /litepod-cache \
            --entrypoint /bin/sh "$image" -es "$driver" <<'BUILD'
test ! -e /data && test ! -e /run/podman/podman.sock || exit 1
mkdir /context
cd /context
dd if=/dev/zero of=base bs=1M count=128 2>/dev/null
printf 'test\n' > small
printf 'FROM scratch\nCOPY base /base\nCOPY small /a\nCOPY small /b\nCOPY small /c\n' > Dockerfile
buildkitd --rootless --root /litepod-cache/state --oci-worker-snapshotter="$1" >/tmp/log 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
if ! timeout 30 sh -c 'until buildctl debug workers -v >/tmp/workers 2>/dev/null; do kill -0 "$1" || exit 1; sleep 0.1; done' sh "$pid"; then
    tail -6 /tmp/log
    echo 'exit=1 stage=startup'
    [ "$1" = overlayfs ] && exit 0
    exit 1
fi
awk '/worker.snapshotter:/ {print "selected=" $NF}' /tmp/workers
sync -f /context
written() { awk '{for(i=1;i<=NF;i++) if ($i ~ /^wbytes=/) n+=substr($i,8)} END {printf "%.0f", n}' /sys/fs/cgroup/io.stat; }
before=$(written)
start=$(date +%s%3N)
status=0
buildctl build --progress=plain --frontend=dockerfile.v0 --local context=. --local dockerfile=. \
    --output type=local,dest=/result >/tmp/build.log 2>&1 || status=$?
elapsed=$(($(date +%s%3N) - start))
if [ "$status" = 0 ]; then
    for f in a b c; do cmp small "/result/$f"; done
    cmp base /result/base
else
    tail -4 /tmp/build.log
fi
sync -f /litepod-cache
echo "exit=$status elapsed_ms=$elapsed peak_bytes=$(cat /sys/fs/cgroup/memory.peak) written_bytes=$(($(written) - before)) state_bytes=$(du -sB1 /litepod-cache/state | cut -f1)"
# A forced overlayfs failure is a valid observation on an incompatible host.
[ "$status" = 0 ] || [ "$1" = overlayfs ]
BUILD
    done
done
