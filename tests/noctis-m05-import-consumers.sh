#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

migrator=$(
  cargo build --locked --manifest-path tools/noctis-migrator/Cargo.toml \
    --bin noctis-migrator --message-format=json |
    python3 -c '
import json
import sys

artifacts = [json.loads(line) for line in sys.stdin]
paths = [event["executable"] for event in artifacts
         if event["reason"] == "compiler-artifact" and event.get("executable")
         and event["target"]["name"] == "noctis-migrator"]
if len(paths) != 1:
    sys.exit("Expected a single noctis-migrator executable")
print(paths[0])'
)

unset DOCKER_CONTEXT DOCKER_HOST
docker_local=(docker --host unix:///var/run/docker.sock)
containers=()
cleanup() {
  if ((${#containers[@]})); then
    "${docker_local[@]}" stop --time 2 "${containers[@]}" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

MARIADB_ROOT_PASSWORD=$(openssl rand -hex 32)
POSTGRES_PASSWORD=$(openssl rand -hex 32)
export MARIADB_ROOT_PASSWORD POSTGRES_PASSWORD

mariadb=$("${docker_local[@]}" run --detach --rm --publish 127.0.0.1::3306 \
  --env MARIADB_ROOT_PASSWORD --env MARIADB_DATABASE=m05_import_source \
  --health-cmd 'healthcheck.sh --connect --innodb_initialized' \
  --health-interval 2s --health-timeout 5s --health-retries 60 mariadb:11.8.10)
containers+=("$mariadb")
postgres=$("${docker_local[@]}" run --detach --rm --publish 127.0.0.1::5432 \
  --env POSTGRES_PASSWORD --env POSTGRES_DB=m05_monitor_fixture \
  --health-cmd 'pg_isready --host 127.0.0.1 --username postgres --dbname m05_monitor_fixture' \
  --health-interval 2s --health-timeout 5s --health-retries 60 postgres:18.6)
containers+=("$postgres")

wait_for_database() {
  local container=$1 name=$2 deadline=$((SECONDS + 120)) status
  while ((SECONDS < deadline)); do
    status=$("${docker_local[@]}" inspect --format '{{.State.Health.Status}}' "$container")
    case "$status" in
      healthy) return 0 ;;
      unhealthy) break ;;
    esac
    sleep 2
  done
  printf '%s fixture database did not become healthy\n' "$name" >&2
  return 1
}
wait_for_database "$mariadb" MariaDB
wait_for_database "$postgres" PostgreSQL

mariadb_address=$("${docker_local[@]}" port "$mariadb" 3306/tcp)
postgres_address=$("${docker_local[@]}" port "$postgres" 5432/tcp)
if [[ ! "$mariadb_address" =~ ^127\.0\.0\.1:[0-9]+$ || ! "$postgres_address" =~ ^127\.0\.0\.1:[0-9]+$ ]]; then
  echo 'Fixture databases must be published on IPv4 loopback only' >&2
  exit 1
fi
export NOCTIS_FIXTURE_MYSQL_URL="mysql://root:${MARIADB_ROOT_PASSWORD}@${mariadb_address}/m05_import_source"
export M05_MONITOR_DATABASE_URL="postgres://postgres:${POSTGRES_PASSWORD}@${postgres_address}/m05_monitor_fixture"
export NOCTIS_FIXTURE_MIGRATOR_BIN="$migrator"
unset MARIADB_ROOT_PASSWORD POSTGRES_PASSWORD

cargo test --locked --all-features --test noctis_import_round_trip -- \
  --ignored --exact import_consumers::prepare_imported_m05_consumer_fixture --nocapture
cargo test --locked --all-features --lib m05_monitor_ -- \
  --ignored --test-threads=1 --skip prepare_m05_monitor_fixture
