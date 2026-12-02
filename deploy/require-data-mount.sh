#!/usr/bin/env bash
set -euo pipefail

data_mount=${1:?Pass the absolute data mount path}
if [[ "$data_mount" != /* || "$data_mount" == / || -L "$data_mount" ]] ||
    ! mountpoint --quiet -- "$data_mount"; then
    printf 'RustyBot data path is not a mounted directory: %s\n' "$data_mount" >&2
    exit 1
fi

data_device=$(stat --format=%d -- "$data_mount")
if [[ "$data_device" == "$(stat --format=%d /)" ]]; then
    printf 'RustyBot data path is on the root filesystem: %s\n' "$data_mount" >&2
    exit 1
fi

marker="$data_mount/.rustybot-data-volume"
if [[ ! -f "$marker" || -L "$marker" || "$(stat --format=%d -- "$marker")" != "$data_device" ]]; then
    printf 'RustyBot data volume marker is missing or unsafe: %s\n' "$marker" >&2
    exit 1
fi

for name in postgres media pob poedb poe-data backups; do
    path="$data_mount/$name"
    if [[ ! -d "$path" || -L "$path" || "$(stat --format=%d -- "$path")" != "$data_device" ]]; then
        printf 'RustyBot directory is missing or outside the data volume: %s\n' "$path" >&2
        exit 1
    fi
done
