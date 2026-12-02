#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
scratch=$(mktemp -d)
container=
live_db=noctis_privacy_fixture
restore_db=noctis_privacy_restored_fixture
import_role=fixture_noctis_importer
app_role=fixture_noctis_app

cleanup() {
    if [[ -n "$container" ]]; then
        docker rm -f "$container" >/dev/null 2>&1 || true
    fi
    rm -f -- "$scratch/"*.in "$scratch/"*.out "$scratch/before.dump" "$scratch/erasures.tsv"
    rmdir -- "$scratch"
}
trap cleanup EXIT

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

psql_db() {
    local database=$1 role=$2
    shift 2
    docker exec -i "$container" psql -X -qAt -v ON_ERROR_STOP=1 -U "$role" -d "$database" "$@"
}

container=$(docker run --detach --rm --pull never --network none \
    --tmpfs /var/lib/postgresql:rw,nosuid,size=384m \
    --mount "type=bind,source=$root/migrations,target=/fixture-migrations,readonly" \
    --env "POSTGRES_DB=$live_db" --env POSTGRES_HOST_AUTH_METHOD=trust \
    postgres:18.6-alpine3.24)

ready=false
for attempt in $(seq 1 80); do
    if docker exec "$container" pg_isready -q -h 127.0.0.1 -U postgres -d "$live_db"; then
        ready=true
        break
    fi
    sleep 1
done
if [[ "$ready" != true ]]; then
    docker logs --tail 30 "$container" >&2
    fail 'PostgreSQL fixture did not become ready'
fi
[[ "$(psql_db "$live_db" postgres -c 'SHOW server_version_num')" == 180006 ]]

docker exec "$container" sh -ec '
    for migration in /fixture-migrations/*.sql; do
        psql -X -q -v ON_ERROR_STOP=1 -U postgres -d "$POSTGRES_DB" -f "$migration"
    done
' > "$scratch/migrations.out" 2>&1 || {
    cat "$scratch/migrations.out" >&2
    fail 'Failed to apply the PostgreSQL migrations'
}

psql_db "$live_db" postgres --set "import_role=$import_role" --set "app_role=$app_role" <<'SQL'
CREATE ROLE :"import_role" LOGIN NOINHERIT;
CREATE ROLE :"app_role" LOGIN NOINHERIT;
GRANT USAGE ON SCHEMA public TO :"import_role", :"app_role";
GRANT SELECT, INSERT, UPDATE ON public.webhook_registry TO :"import_role";
GRANT SELECT (guild_id, created_by_user_id), UPDATE (created_by_user_id)
    ON public.webhook_registry TO :"app_role";

INSERT INTO public.webhook_registry
    (guild_id, webhook_id, channel_id, name, token, created_by_user_id)
SELECT guild_id, webhook_id, 'fixture-channel', 'synthetic webhook',
       'enc:v1:fixture:' || repeat('0', 24) || ':' || repeat('a', 32), 'fixture-creator'
FROM (VALUES ('fixture-guild', 'fixture-webhook'), ('other-fixture-guild', 'other-fixture-webhook'))
    AS fixture(guild_id, webhook_id);
SQL

docker exec "$container" pg_dump -U postgres -d "$live_db" --format=custom > "$scratch/before.dump"

# Use the M-03 import shape with a historical synthetic row.
replay_sql=$(cat <<'SQL'
INSERT INTO public.webhook_registry
    (guild_id, webhook_id, channel_id, name, token, created_by_user_id, created_at, updated_at)
SELECT guild_id, webhook_id, channel_id, name, token, created_by_user_id, created_at, updated_at
FROM jsonb_populate_recordset(NULL::public.webhook_registry, jsonb_build_array(jsonb_build_object(
    'guild_id', 'fixture-guild', 'webhook_id', 'fixture-webhook', 'channel_id', 'fixture-channel',
    'name', 'synthetic webhook', 'token', 'enc:v1:fixture:' || repeat('0', 24) || ':' || repeat('a', 32),
    'created_by_user_id', 'fixture-creator', 'created_at', NULL, 'updated_at', now()
)))
ON CONFLICT (guild_id, webhook_id) DO UPDATE SET
    channel_id = EXCLUDED.channel_id, name = EXCLUDED.name, token = EXCLUDED.token,
    created_by_user_id = EXCLUDED.created_by_user_id, created_at = EXCLUDED.created_at,
    updated_at = EXCLUDED.updated_at;
SQL
)
psql_db "$live_db" "$import_role" -c "$replay_sql"

open_importer() {
    local name=$1
    mkfifo "$scratch/$name.in"
    docker exec -i -e "PGAPPNAME=$name" "$container" \
        psql -X -qAt -v ON_ERROR_STOP=1 -U "$import_role" -d "$live_db" \
        < "$scratch/$name.in" > "$scratch/$name.out" 2>&1 &
}

open_importer fixture-pending
pending_client=$!
exec {pending_input}>"$scratch/fixture-pending.in"
printf 'BEGIN;\nUPDATE public.webhook_registry SET created_by_user_id = %s WHERE webhook_id = %s;\n' \
    "'fixture-pending-creator'" "'fixture-webhook'" >&"$pending_input"

open_importer fixture-idle
idle_client=$!
exec {idle_input}>"$scratch/fixture-idle.in"
printf 'SELECT 1;\n' >&"$idle_input"

connected=false
for attempt in $(seq 1 30); do
    if [[ "$(psql_db "$live_db" postgres -c "
        SELECT count(*) FROM pg_stat_activity WHERE usename = '$import_role' AND (
            (application_name = 'fixture-pending' AND state = 'idle in transaction'
             AND query LIKE 'UPDATE public.webhook_registry SET created_by_user_id%') OR
            (application_name = 'fixture-idle' AND state = 'idle')
        )")" == 2 ]]; then
        connected=true
        break
    fi
    if ! kill -0 "$pending_client" "$idle_client" 2>/dev/null; then
        cat "$scratch/fixture-pending.out" "$scratch/fixture-idle.out" >&2
        fail 'An importer connection did not reach its expected state'
    fi
    sleep 1
done
[[ "$connected" == true ]] || fail 'Importer sessions did not become idle'

fence() {
    psql_db "$1" postgres --set "import_role=$import_role" < "$root/deploy/fence-noctis-importer.sql"
}

reject_on_open_connection() {
    local client=$1 input=$2 transcript=$3 statement=$4
    (printf '%s\n' "$statement" >&"$input") || true
    exec {input}>&-
    if wait "$client"; then
        fail 'A previously open importer session accepted a write after the fence'
    fi
    grep -Eq 'terminating connection due to administrator command|server closed the connection|connection to server was lost' \
        "$transcript" || {
        cat "$transcript" >&2
        fail 'The importer session failed for an unexpected reason'
    }
}

assert_historical_creator() {
    [[ "$(psql_db "$1" postgres -c "
        SELECT created_by_user_id FROM public.webhook_registry WHERE webhook_id = 'fixture-webhook'
    ")" == fixture-creator ]]
}

fence "$live_db"
reject_on_open_connection "$pending_client" "$pending_input" "$scratch/fixture-pending.out" 'COMMIT;'
assert_historical_creator "$live_db"
printf '%s\n' 'PASS open importer transaction lost its connection and rolled back'

# Model a durable erasure journal outside the database being restored.
printf 'fixture-guild\tfixture-creator\n' > "$scratch/erasures.tsv"
replay_erasure() {
    local database=$1 guild subject
    IFS=$'\t' read -r guild subject < "$scratch/erasures.tsv"
    psql_db "$database" "$app_role" --set "guild=$guild" --set "subject=$subject" <<'SQL'
UPDATE public.webhook_registry
SET created_by_user_id = NULL
WHERE guild_id = :'guild' AND created_by_user_id = :'subject';
SQL
}

assert_erasure() {
    [[ "$(psql_db "$1" postgres -c "
        SELECT count(*) = 2 AND
            count(*) FILTER (
                WHERE guild_id = 'fixture-guild' AND webhook_id = 'fixture-webhook'
                  AND created_by_user_id IS NULL AND channel_id = 'fixture-channel'
                  AND name = 'synthetic webhook'
                  AND token = 'enc:v1:fixture:' || repeat('0', 24) || ':' || repeat('a', 32)
            ) = 1 AND
            count(*) FILTER (
                WHERE guild_id = 'other-fixture-guild' AND created_by_user_id = 'fixture-creator'
            ) = 1
        FROM public.webhook_registry
    ")" == t ]]
}

replay_erasure "$live_db"
reject_on_open_connection "$idle_client" "$idle_input" "$scratch/fixture-idle.out" "$replay_sql"
if psql_db "$live_db" "$import_role" -c "$replay_sql" > "$scratch/reconnect.out" 2>&1; then
    fail 'The retired importer authenticated again'
fi
grep -q 'is not permitted to log in' "$scratch/reconnect.out"
assert_erasure "$live_db"
printf '%s\n' 'PASS application erasure preserves the webhook and a historical retry cannot restore attribution'

docker exec "$container" createdb -U postgres "$restore_db"
docker exec -i "$container" pg_restore -U postgres -d "$restore_db" --exit-on-error < "$scratch/before.dump"
assert_historical_creator "$restore_db"
[[ "$(psql_db "$restore_db" postgres -c "
    SELECT has_table_privilege('$import_role', 'public.webhook_registry', 'UPDATE')
")" == t ]]
fence "$restore_db"
[[ "$(psql_db "$restore_db" postgres -c "
    SELECT has_table_privilege('$import_role', 'public.webhook_registry', 'UPDATE')
")" == f ]]
replay_erasure "$restore_db"
replay_erasure "$restore_db"
assert_erasure "$restore_db"
printf '%s\n' 'PASS restored snapshot fenced and synthetic erasure journal replayed twice'
