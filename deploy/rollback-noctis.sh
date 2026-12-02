#!/usr/bin/env bash
set -euo pipefail

data_mount=${1:?Pass the absolute RustyBot data mount path}
legacy_unit=${2:?Pass the legacy bot systemd service}
if [[ "$data_mount" != /* || "$data_mount" == / ||
    ! "$legacy_unit" =~ ^[[:alnum:]_][[:alnum:]_.@-]*\.service$ ||
    "$legacy_unit" == rustybot-vps@* ]]; then
    echo 'Invalid RustyBot mount or legacy service' >&2
    exit 2
fi

instance=$(systemd-escape --path -- "$data_mount")
stack_unit="rustybot-vps@$instance.service"
if [[ "$(systemctl show --property=LoadState --value "$legacy_unit")" != loaded ||
    "$(systemctl show --property=LoadState --value "$stack_unit")" != loaded ]]; then
    echo 'Both bot service units must be loaded' >&2
    exit 1
fi

# Stop the managed stack and check Docker before starting a second Discord client.
systemctl disable "$stack_unit"
systemctl stop "$stack_unit"
running=$(docker --host unix:///var/run/docker.sock ps --quiet \
    --filter label=com.docker.compose.project=rustybot-vps \
    --filter label=com.docker.compose.service=bot)
if [[ -n "$running" ]]; then
    echo 'RustyBot bot container is still running' >&2
    exit 1
fi
systemctl start "$legacy_unit"
systemctl is-active --quiet "$legacy_unit"
