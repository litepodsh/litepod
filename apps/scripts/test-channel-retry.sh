#!/usr/bin/env bash
# Exercise the actual installer transaction with directories standing in for Podman volumes.
set -euo pipefail
source "$(dirname "$0")/install.sh"
# Defined below the installer's main guard, so sourcing it does not set them.
eval "$(grep -E '^(stable|next)_tag_re=' "$(dirname "$0")/install.sh")"
install_dir="$(mktemp -d)"
trap 'rm -rf -- "${install_dir}"' EXIT
cd "${install_dir}"
env_file="${install_dir}/.env"
podman_mode=rootful
current_channel=next
requested_channel=stable
resolve_litepod_image_tag() {
	if [[ "${requested_channel}" == stable ]]; then litepod_image_tag=v1.0.0
	else litepod_image_tag=v1.0.1-next.1
	fi
}
read_confirmation() { REPLY=RESTORE; }
channel_image_migrations() { cat "${install_dir}/$1.sqls"; }
# The fake deployment below selects its image from .env and has no Compose services.
channel_prepare_compose() { :; }
channel_compose() {
	sed -n 's/^LITEPOD_IMAGE_TAG=//p' "${env_file}" > api-image
	touch running
}
channel_wait_api() {
	[[ "$1" == "$(cat api-image)" && ! -f fail-health && -f running ]]
}
podman_user_run() {
	if [[ "$1" == python3 ]]; then "$@"; return; fi
	case "$*" in
		'podman inspect --format {{.Id}} litepod-api') echo api ;;
		'podman inspect --format {{.Image}} api') cat api-image ;;
		'podman inspect --format {{.State.Running}} api') [[ -f running ]] && echo true || echo false ;;
		'podman info --format {{.Store.GraphRoot}}') echo "${install_dir}/graph" ;;
		'podman container inspect api'|'podman container inspect litepod-api')
			python3 - "${env_file}" "${database_path:-/var/lib/litepod/litepod.db}" "${install_dir}" <<'PY'
import json, pathlib, sys
env = pathlib.Path(sys.argv[1]).read_text().splitlines() + ["DATABASE_PATH=" + sys.argv[2]]
print(json.dumps([{"Config": {"Env": env}, "Mounts": [
    {"Type": "volume", "Destination": "/var/lib/litepod", "Name": "litepod_data"},
    {"Type": "bind", "Destination": "/etc/litepod-stack", "Source": sys.argv[3]}]}]))
PY
			;;
		'podman inspect --format '*'.Mounts'*' api') echo litepod_data ;;
		'podman image inspect --format '* ) local ref="${!#}"; echo "${ref##*:}" ;;
		'podman image exists '*|'podman pull '*) return 0 ;;
		'podman volume inspect --format '*' litepod_data') echo "${install_dir}/data" ;;
		'podman stop api') rm running ;;
		'podman start api') touch running ;;
		'podman volume export litepod_data') tar -cf - -C data . ;;
		'podman container exists litepod-api') [[ -e api-image ]] ;;
		'podman volume exists litepod_data') [[ -d data ]] ;;
		'podman rm -f litepod-api') rm -f api-image running ;;
		'podman volume rm litepod_data') rm -rf data ;;
		'podman volume create litepod_data') mkdir data ;;
		'podman volume import litepod_data -') tar -xf - -C data ;;
		*) echo "unexpected command: $*" >&2; return 125 ;;
	esac
}

mkdir data backup
printf '%064d  0001_init.sql\n' 1 > v1.0.0.sqls
cp v1.0.0.sqls v1.0.1-next.1.sqls
printf '%064d  0002_next.sql\n' 2 >> v1.0.1-next.1.sqls
python3 - <<'PY'
import sqlite3
sqlite3.connect("data/litepod.db").executescript("""
CREATE TABLE _migrations(name TEXT PRIMARY KEY);
INSERT INTO _migrations VALUES('0001_init.sql');
CREATE TABLE applications(id TEXT PRIMARY KEY, name TEXT);
INSERT INTO applications VALUES ('app-id','existing app');
""")
PY
printf 'LITEPOD_IMAGE_TAG=v1.0.0\nLITEPOD_UPDATE_CHANNEL=stable\nENCRYPTION_KEY=test-key\n' > backup/stack.env
echo docker.io/litepod/litepod:v1.0.0 > backup/image
echo v1.0.0 > backup/image-id
echo 2026-01-01 > backup/date
printf '%s\n' "${install_dir}/graph" > backup/storage
cp v1.0.0.sqls backup/migrations
tar -cf backup/data.tar -C data .
(cd backup && sha256sum data.tar image image-id migrations stack.env date storage > SHA256SUMS)
printf 'LITEPOD_IMAGE_TAG=v1.0.1-next.1\nLITEPOD_UPDATE_CHANNEL=next\nENCRYPTION_KEY=test-key\n' > .env
channel_compose
python3 - <<'PY'
import sqlite3
sqlite3.connect("data/litepod.db").executescript("""
INSERT INTO _migrations VALUES ('0002_next.sql');
INSERT INTO applications VALUES ('new-id','next app');
""")
PY
echo 'user data' > app-volume

# Use an unconditional call so Bash keeps errexit inside the transaction.
fails() {
	local status
	set +e
	switch_channel > log 2>&1
	status=$?
	set -e
	[[ "${status}" != 0 ]] || { cat log >&2; return 1; }
}
fails
[[ -f running && ! -e .channel-pending ]]
ln -s "${install_dir}/backup" .channel-stable
database_path=/var/lib/litepod/custom.db
fails
[[ -f running && ! -e .channel-pending && "$(cat api-image)" == v1.0.1-next.1 ]]
unset database_path
echo corrupt >> backup/date
fails
[[ -f running && ! -e .channel-pending ]]
echo 2026-01-01 > backup/date

touch fail-health
fails
grep -q 'next app' log
grep -q '2026-01-01' log
[[ -L .channel-pending && "$(cat api-image)" == v1.0.0 ]]
rm fail-health
switch_channel
[[ ! -L .channel-pending && "$(cat api-image)" == v1.0.1-next.1 ]]
python3 - <<'PY'
import sqlite3
assert sqlite3.connect('data/litepod.db').execute('SELECT count(*) FROM applications').fetchone() == (2,)
PY
switch_channel
[[ ! -L .channel-pending && "$(cat api-image)" == v1.0.0 && "$(cat app-volume)" == 'user data' ]]
grep -qx 'ENCRYPTION_KEY=test-key' .env
python3 - <<'PY'
import sqlite3
assert sqlite3.connect('data/litepod.db').execute('SELECT name FROM applications').fetchall() == [('existing app',)]
PY
# A Next release with the same migrations keeps new Litepod records on return.
cp v1.0.0.sqls v1.0.1-next.1.sqls
current_channel=stable
requested_channel=next
switch_channel
[[ "$(cat api-image)" == v1.0.1-next.1 && -L .channel-stable ]]
python3 - <<'PYCODE'
import sqlite3
sqlite3.connect("data/litepod.db").executescript("INSERT INTO applications VALUES ('new-id','next app');")
PYCODE
current_channel=next
requested_channel=stable
read_confirmation() { echo 'Unexpected restore prompt for a compatible return' >&2; exit 1; }
switch_channel
[[ "$(cat api-image)" == v1.0.0 && "$(cat app-volume)" == 'user data' ]]
python3 - <<'PYCODE'
import sqlite3
assert sqlite3.connect('data/litepod.db').execute('SELECT count(*) FROM applications').fetchone() == (2,)
PYCODE
# Next serves the Stable release when nothing newer is pending.
resolve_litepod_image_tag() { litepod_image_tag=v1.0.0; }
current_channel=stable
requested_channel=next
switch_channel
[[ "$(cat api-image)" == v1.0.0 ]]
grep -qx 'LITEPOD_UPDATE_CHANNEL=next' .env
current_channel=next
requested_channel=stable
switch_channel
[[ "$(cat api-image)" == v1.0.0 ]]
grep -qx 'LITEPOD_UPDATE_CHANNEL=stable' .env
echo 'channel retry tests passed'
