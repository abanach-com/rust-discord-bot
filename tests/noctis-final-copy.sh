#!/usr/bin/env bash
set -euo pipefail
umask 077

# This fixture uses a local Docker daemon and preloaded images.
unset DOCKER_CONTEXT
export DOCKER_HOST=unix:///var/run/docker.sock
image=mariadb:11.8.10
export MARIADB_ROOT_PASSWORD
MARIADB_ROOT_PASSWORD=$(openssl rand -hex 24)
work=$(mktemp -d)
source_db=
restored_db=
cleanup() {
    for container in "$source_db" "$restored_db"; do
        if [[ -n "$container" ]]; then docker rm -f "$container" >/dev/null; fi
    done
    rm -rf -- "$work"
}
trap cleanup EXIT

start_database() {
    docker run --detach --rm --pull never --network none \
        --tmpfs /var/lib/mysql:rw,nosuid,nodev,size=384m \
        --env MARIADB_ROOT_PASSWORD --env MARIADB_DATABASE=fixture \
        "$image" --skip-networking --skip-log-bin --event-scheduler=OFF --local-infile=0
}

root_sql() {
    local container=$1
    shift
    docker exec -i "$container" sh -ec '
        MYSQL_PWD=${MARIADB_ROOT_PASSWORD} exec mariadb \
            --batch --skip-column-names --binary-mode --local-infile=0 "$@"
    ' sh "$@"
}

ready() {
    for ((attempt=0; attempt<60; attempt++)); do
        if root_sql "$1" fixture --execute 'SELECT 1' </dev/null >/dev/null 2>&1; then
            return
        fi
        sleep 1
    done
    echo 'Isolated MariaDB fixture did not become ready' >&2
    return 1
}

writer_sql() {
    local login=$1
    shift
    docker exec --user mysql "$source_db" mariadb --no-defaults \
        --user "$login" --batch --skip-column-names fixture "$@"
}

records() {
    root_sql "$1" fixture --execute \
        'SELECT id, subject, name, declared_bytes FROM archive ORDER BY id' </dev/null
}

manifest() (
    cd -- "$1"
    export LC_ALL=C
    find . -type f -print0 | sort -z | xargs -0r sha256sum --
)

source_db=$(start_database)
restored_db=$(start_database)
ready "$source_db"
ready "$restored_db"
root_sql "$source_db" fixture <<'SQL'
CREATE TABLE archive (
    id int PRIMARY KEY,
    subject int NOT NULL,
    name varchar(30) NOT NULL,
    declared_bytes int NOT NULL
) ENGINE=InnoDB;
INSERT INTO archive VALUES
    (1, 1, 'before', 6), (2, 2, 'retire', 6), (3, 3, 'erase-before', 6), (4, 4, 'erase-after', 6);
CREATE USER 'fixture_api'@'localhost' IDENTIFIED VIA unix_socket AS 'mysql';
CREATE USER 'fixture_job'@'localhost' IDENTIFIED VIA unix_socket AS 'mysql';
GRANT SELECT, INSERT, UPDATE, DELETE ON fixture.* TO 'fixture_api'@'localhost', 'fixture_job'@'localhost';
SQL

media="$work/source-media"
staged="$work/staged-media"
journal="$work/erasure-journal"
mkdir -- "$media" "$staged"
printf before > "$media/1"
printf retire > "$media/2"
printf 'erase!' > "$media/3"
printf 'erase!' > "$media/4"
rsync -rltc -- "$media/" "$staged/"

writer_sql fixture_api --execute \
    "UPDATE archive SET name='after!' WHERE id=1; INSERT INTO archive VALUES (5,5,'added',9)"
writer_sql fixture_job --execute 'DELETE FROM archive WHERE id=2'
# A request is journaled before acknowledgment, then applied in the source.
printf '1\t3\t3\n' > "$journal"
writer_sql fixture_job --execute 'DELETE FROM archive WHERE subject=3'
(
    printf 'after!' > "$media/1"
    touch -r "$staged/1" "$media/1"
    printf added > "$media/5"
    rm -- "$media/2" "$media/3"
) &
media_worker=$!

# Simulate a live connection pool and a worker still holding a connection.
writer_sql fixture_api --execute 'SELECT SLEEP(90)' > "$work/api.out" 2>&1 &
api_session=$!
writer_sql fixture_job --execute 'SELECT SLEEP(90)' > "$work/job.out" 2>&1 &
job_session=$!
pool_query="SELECT COUNT(*) FROM information_schema.processlist WHERE user IN ('fixture_api','fixture_job')"
for ((attempt=0; attempt<40; attempt++)); do
    if [[ $(root_sql "$source_db" --execute "$pool_query" </dev/null) == 2 ]]; then break; fi
    sleep 0.25
done
[[ $(root_sql "$source_db" --execute "$pool_query" </dev/null) == 2 ]]

# Fence new writers before terminating the existing sessions and draining media.
root_sql "$source_db" <<'SQL'
ALTER USER 'fixture_api'@'localhost' ACCOUNT LOCK;
ALTER USER 'fixture_job'@'localhost' ACCOUNT LOCK;
SET GLOBAL read_only=ON;
SQL
root_sql "$source_db" --execute \
    "SELECT CONCAT('KILL CONNECTION ', ID, ';') FROM information_schema.processlist WHERE user IN ('fixture_api','fixture_job')" \
    </dev/null | root_sql "$source_db"
if wait "$api_session" || wait "$job_session"; then
    echo 'An existing writer session survived the fence' >&2
    exit 1
fi
wait "$media_worker"
[[ $(root_sql "$source_db" --execute "$pool_query" </dev/null) == 0 ]]
[[ $(root_sql "$source_db" --execute 'SELECT @@GLOBAL.read_only, @@GLOBAL.log_bin, @@GLOBAL.event_scheduler' </dev/null) == $'1\t0\tOFF' ]]
for account in fixture_api fixture_job; do
    if writer_sql "$account" --execute 'SELECT 1' >/dev/null 2>&1; then
        echo 'A writer could reconnect after the freeze' >&2
        exit 1
    fi
done

watermark=1
records "$source_db" > "$work/frozen.rows"
manifest "$media" > "$work/frozen.media"
docker exec "$source_db" sh -ec '
    MYSQL_PWD=${MARIADB_ROOT_PASSWORD} exec mariadb-dump --single-transaction \
        --quick --routines --triggers --events --no-tablespaces fixture
' | gzip -c > "$work/final.sql.gz"
gzip -t "$work/final.sql.gz"
rsync -rltc --delete-delay -- "$media/" "$staged/"
cmp "$work/frozen.rows" <(records "$source_db")
cmp "$work/frozen.media" <(manifest "$media")
cmp "$work/frozen.media" <(manifest "$staged")
[[ $(< "$staged/1") == 'after!' && ! -e "$staged/2" && ! -e "$staged/3" && $(< "$staged/5") == added ]]

# A request accepted after the snapshot remains pending in the external journal.
printf '2\t4\t4\n' >> "$journal"
gzip -dc "$work/final.sql.gz" | root_sql "$restored_db" fixture
cmp "$work/frozen.rows" <(records "$restored_db")
[[ $(root_sql "$restored_db" fixture --execute 'SELECT declared_bytes FROM archive WHERE id=5' </dev/null) == 9 ]]
[[ $(stat --format=%s "$staged/5") == 5 ]]

replay() {
    while IFS=$'\t' read -r sequence subject attachment; do
        [[ "$sequence" =~ ^[0-9]+$ && "$subject" =~ ^[0-9]+$ && "$attachment" =~ ^[0-9]+$ ]]
        if (( sequence > watermark )); then
            root_sql "$restored_db" fixture --execute "DELETE FROM archive WHERE subject=$subject" </dev/null
            rm -f -- "$staged/$attachment"
        fi
    done < "$journal"
}
[[ -f "$staged/4" ]]
replay
replay
cmp <(printf '1\t1\tafter!\t6\n5\t5\tadded\t9\n') <(records "$restored_db")
[[ ! -e "$staged/4" && -f "$staged/1" && -f "$staged/5" ]]
cmp "$work/frozen.rows" <(records "$source_db")
printf 'Frozen MariaDB dump and media passed; new, changed and deleted records and both erasure cases verified.\n'
