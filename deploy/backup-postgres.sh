#!/usr/bin/env bash
set -euo pipefail
umask 077

data_mount=${1:?Pass the absolute data mount path}
export DATA_MOUNT=$data_mount
work_dir=$PWD
bash "$work_dir/deploy/require-data-mount.sh" "$data_mount"
cd -- "$data_mount/backups"
# Keep the destination pinned by the working directory for the dump and rename.
[[ "$(stat --format=%d .)" != "$(stat --format=%d /)" ]]

stamp=$(date -u +%Y%m%dT%H%M%SZ)
partial=$(mktemp ".rustybot-$stamp-XXXXXXXX")
trap 'rm -f -- "$partial"' EXIT
compose=(docker compose --project-directory "$work_dir" --env-file /dev/null
    -f "$work_dir/deploy/compose.vps.yaml")
"${compose[@]}" exec -T --user postgres postgres sh -ec '
    pg_dump --format=custom --username="$POSTGRES_USER" --dbname="$POSTGRES_DB"
' > "$partial"
test -s "$partial"
mv -T -- "$partial" "${partial#.}.dump"
