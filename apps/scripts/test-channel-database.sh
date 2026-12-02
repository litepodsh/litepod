#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/install.sh"
work="$(mktemp -d)"
trap 'rm -rf -- "${work}"' EXIT
cd "${work}"
podman_mode=rootful
podman_user_run() { "$@"; }

# Keep a writer open in WAL mode until the installer finishes its online backup.
python3 - <<'PY' &
import pathlib, sqlite3, time
db = sqlite3.connect("live.db")
db.execute("PRAGMA journal_mode=WAL")
db.executescript("""
CREATE TABLE _migrations(name TEXT PRIMARY KEY);
INSERT INTO _migrations VALUES ('0001_init.sql');
CREATE TABLE applications(id TEXT PRIMARY KEY, name TEXT);
INSERT INTO applications VALUES ('app','original');
""")
pathlib.Path("ready").touch()
for _ in range(200):
    if pathlib.Path("backed-up").exists():
        break
    time.sleep(.05)
db.close()
PY
writer=$!
for ((i=0; i<200; i++)); do
	[[ -f ready ]] && break
	sleep .05
done
[[ -f live.db-wal && -f ready ]]
channel_snapshot_database live.db before.db
touch backed-up
wait "${writer}"

python3 - <<'PY'
import hashlib, pathlib, sqlite3
def entry(name, sql):
    return hashlib.sha256(sql.encode()).hexdigest() + "  " + name + "\n"
stable = entry("0001_init.sql", "one")
pathlib.Path("stable").write_text(stable)
pathlib.Path("next").write_text(stable + entry("0002_add.sql", "two"))
pathlib.Path("changed").write_text(entry("0001_init.sql", "edited"))
pathlib.Path("invalid").write_text("")
db = sqlite3.connect("live.db")
db.executescript("""
INSERT INTO applications VALUES ('next-id','next app');
INSERT INTO _migrations VALUES ('0002_add.sql');
""")
PY

expect_status() {
	local want="$1" got=0
	shift
	"$@" || got=$?
	[[ "${got}" == "${want}" ]] || { echo "expected ${want}, got ${got}: $*" >&2; exit 1; }
}

channel_database_check before.db stable stable
channel_database_check before.db stable next
expect_status 2 channel_database_check live.db next stable
expect_status 2 channel_database_check before.db stable changed
expect_status 2 channel_database_check before.db next next
expect_status 1 channel_database_check before.db invalid stable
printf 'corrupt' > corrupt.db
expect_status 1 channel_database_check corrupt.db stable stable
expect_status 1 channel_database_check missing.db stable stable
[[ ! -e missing.db ]]
report="$(channel_database_report live.db before.db)"
[[ "${report}" == "Review Next-created applications: 'next app' ('next-id')" ]]
printf '%s\n' 'channel database tests passed'
