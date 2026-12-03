#!/usr/bin/env bash
set -euo pipefail
umask 077

# Run as root on a disposable Linux Docker host with the pinned image preloaded.
cd -- "$(dirname -- "$0")/.."
[[ $EUID -eq 0 ]] || { echo 'Run on a disposable Linux host as root' >&2; exit 1; }
unset DOCKER_CONTEXT COMPOSE_FILE COMPOSE_ENV_FILES COMPOSE_PROFILES
export DOCKER_HOST=unix:///var/run/docker.sock

work=$(mktemp -d /var/tmp/rustybot-backup-rehearsal.XXXXXXXX)
export COMPOSE_PROJECT_NAME="rustybot-rehearsal-${work##*.}"
COMPOSE_PROJECT_NAME=${COMPOSE_PROJECT_NAME,,}
export DATA_MOUNT="$work/data"
export BOT_IMAGE=rustybot-fixture:unused
export BOT_ENV_FILE="$work/bot.env"
export POSTGRES_PASSWORD_PATH="$work/postgres-password"
export DASHBOARD_PUBLIC_URL=https://dashboard.example.test
export DASHBOARD_PORT=0
export VPS_NETWORK_SUBNET=${REHEARSAL_NETWORK_SUBNET:-172.31.253.0/28}
export VPS_NETWORK_GATEWAY=${REHEARSAL_NETWORK_GATEWAY:-172.31.253.1}
compose=(docker compose --env-file /dev/null -f deploy/compose.vps.yaml)
mounted=false
started=false

cleanup() {
    if $started; then
        "${compose[@]}" down --timeout 5 >/dev/null || return 1
    fi
    if $mounted; then
        umount -- "$DATA_MOUNT" || return 1
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT

mkdir -- "$DATA_MOUNT"
touch -- "$BOT_ENV_FILE"
if bash deploy/require-data-mount.sh "$DATA_MOUNT" >/dev/null 2>&1; then
    echo 'An unmounted data directory was accepted' >&2
    exit 1
fi
mount -t tmpfs -o size=256m,nodev,nosuid tmpfs "$DATA_MOUNT"
mounted=true
touch -- "$DATA_MOUNT/.rustybot-data-volume"
mkdir -- "$DATA_MOUNT"/{postgres,media,pob,poedb,poe-data,backups}
# The image's initialization process reads this disposable, generated password.
openssl rand -hex 24 > "$POSTGRES_PASSWORD_PATH"

"${compose[@]}" config --quiet
started=true
image=$("${compose[@]}" config --images postgres)
uid=$(docker run --rm --pull never --network none --entrypoint id "$image" -u postgres)
gid=$(docker run --rm --pull never --network none --entrypoint id "$image" -g postgres)
chown "$uid:$gid" "$DATA_MOUNT/postgres"
if ! "${compose[@]}" up --detach --wait --wait-timeout 90 --pull never postgres; then
    "${compose[@]}" logs --no-color --tail 30 postgres >&2
    exit 1
fi
pg_exec=("${compose[@]}" exec -T --user postgres postgres)
psql=("${pg_exec[@]}" psql --no-psqlrc --username rusty_discord_bot --set ON_ERROR_STOP=1)
[[ $("${psql[@]}" --dbname rusty_discord_bot --tuples-only --no-align \
    --command 'SHOW server_version_num') == 180006 ]]

"${psql[@]}" --dbname rusty_discord_bot <<'SQL'
CREATE TABLE rehearsal (
    member_id text PRIMARY KEY,
    score integer NOT NULL CHECK (score >= 0),
    metadata jsonb NOT NULL
);
CREATE INDEX rehearsal_score_idx ON rehearsal (score);
INSERT INTO rehearsal VALUES
    ('18446744073709551615', 21, '{"source":"fixture","enabled":true}'),
    ('9223372036854775808', 34, '{"source":"fixture","enabled":false}');
SQL

bash deploy/backup-postgres.sh "$DATA_MOUNT"
shopt -s nullglob
archives=("$DATA_MOUNT"/backups/*.dump)
(( ${#archives[@]} == 1 ))
[[ $(stat --format=%a -- "${archives[0]}") == 600 ]]
partials=("$DATA_MOUNT"/backups/.rustybot-*)
(( ${#partials[@]} == 0 ))

# Change the source so a successful comparison can only come from the archive.
"${psql[@]}" --dbname rusty_discord_bot --command 'UPDATE rehearsal SET score = 0'
"${psql[@]}" --dbname postgres --command 'CREATE DATABASE rehearsal_restore TEMPLATE template0'
"${pg_exec[@]}" pg_restore --username rusty_discord_bot --dbname rehearsal_restore \
    --single-transaction --exit-on-error < "${archives[0]}"

result=$("${psql[@]}" --dbname rehearsal_restore --tuples-only --no-align <<'SQL'
SELECT count(*), sum(score), string_agg(member_id, ',' ORDER BY score),
       count(*) FILTER (WHERE metadata @> '{"enabled":true}')
FROM rehearsal;
SQL
)
[[ "$result" == '2|55|18446744073709551615,9223372036854775808|1' ]]
[[ $("${psql[@]}" --dbname rehearsal_restore --tuples-only --no-align \
    --command "SELECT to_regclass('rehearsal_score_idx') IS NOT NULL") == t ]]
if "${psql[@]}" --dbname rehearsal_restore \
    --command "INSERT INTO rehearsal VALUES ('18446744073709551615', 1, '{}')" >/dev/null 2>&1; then
    echo 'The restored primary key did not reject a duplicate' >&2
    exit 1
fi

if [[ -n ${REHEARSAL_BOT_IMAGE:-} ]]; then
    export BOT_IMAGE=$REHEARSAL_BOT_IMAGE
    password=$(< "$POSTGRES_PASSWORD_PATH")
    cat > "$BOT_ENV_FILE" <<EOF
OFFLINE_MODE=true
DISCORD_TOKEN=offline
DISCORD_APPLICATION_ID=1
DISCORD_CLIENT_SECRET=offline
DISCORD_OAUTH_REDIRECT_URL=https://dashboard.example.test/auth/discord/callback
DATABASE_URL=postgres://rusty_discord_bot:${password}@postgres:5432/rusty_discord_bot
TRANSCRIPT_ENCRYPTION_KEY=$(openssl rand -hex 32)
INTEGRATION_CREDENTIAL_KEY=$(openssl rand -hex 32)
EOF
    chown 10001:10001 "$DATA_MOUNT/media"
    chmod 0700 "$DATA_MOUNT/media"
    "${compose[@]}" up --detach --wait --wait-timeout 90 --pull never bot
    "${compose[@]}" exec -T bot sh -ec 'printf fixture > /data/media/rehearsal'
    "${compose[@]}" stop
    "${compose[@]}" up --detach --wait --wait-timeout 90 --pull never
    address=$("${compose[@]}" port bot 8080)
    curl --fail --silent --show-error --max-time 5 "http://$address/health/ready" > /dev/null
    [[ $("${compose[@]}" exec -T bot cat /data/media/rehearsal) == fixture ]]
    [[ $("${psql[@]}" --dbname rehearsal_restore --tuples-only --no-align \
        --command 'SELECT count(*) FROM rehearsal') == 2 ]]
    printf 'Offline stack passed startup, restart, readiness, media and database persistence.\n'
fi

# A failed dump must leave the published archive untouched and no partial file.
"${compose[@]}" stop postgres
if bash deploy/backup-postgres.sh "$DATA_MOUNT" > "$work/dump-failure.log" 2>&1; then
    echo 'Backup unexpectedly succeeded with PostgreSQL stopped' >&2
    exit 1
fi
published=("$DATA_MOUNT"/backups/*.dump)
partials=("$DATA_MOUNT"/backups/.rustybot-*)
[[ ${#published[@]} == 1 && ${published[0]} == "${archives[0]}" && ${#partials[@]} == 0 ]]
printf 'PostgreSQL 18.6 backup/restore passed. Restored two rows, TEXT IDs, score sum 55, JSONB, index and primary key. Failed dump published no archive.\n'
