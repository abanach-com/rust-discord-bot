#!/usr/bin/env bash
set -euo pipefail
umask 077

action=${1:?Pass freeze or resume}
data_mount=${2:?Pass the absolute RustyBot data mount path}
legacy_unit=${3:?Pass the legacy bot systemd service}
if [[ $# != 3 || ! "$action" =~ ^(freeze|resume)$ ||
    "$data_mount" != /* || "$data_mount" == / ||
    ! "$legacy_unit" =~ ^[[:alnum:]_][[:alnum:]_.@-]*\.service$ ||
    "$legacy_unit" == rustybot-vps@* ]]; then
    echo 'Invalid rollback action, mount or legacy service' >&2
    exit 2
fi

deny() {
    printf '%s\n' "$1" >&2
    exit 1
}

bash "$(dirname -- "$0")/require-data-mount.sh" "$data_mount"
backups="$data_mount/backups"
[[ $(stat --format='%u:%a' -- "$backups") == "$EUID:700" ]] ||
    deny 'The backups directory must be private and owned by the rollback operator'
state="$backups/.noctis-rollback"
[[ -d "$state" ]] || mkdir -- "$state"
[[ ! -L "$state" && $(stat --format='%u:%a' -- "$state") == "$EUID:700" ]] ||
    deny 'The rollback state directory is unsafe'
exec 9>"$state/lock"
flock -x 9

instance=$(systemd-escape --path -- "$data_mount")
stack_unit="rustybot-vps@$instance.service"
boot_id=$(< /proc/sys/kernel/random/boot_id)
current="$state/current"

require_stopped() {
    local status
    status=$(systemctl show --property=ActiveState --value "$1")
    [[ "$status" == inactive || "$status" == failed ]] ||
        deny 'Both bot service units must be stopped before opening legacy writes'
}

require_frozen() {
    local mask running
    mask=$(systemctl is-enabled "$stack_unit" 2>/dev/null || true)
    [[ "$mask" == masked-runtime || "$mask" == masked ]] ||
        deny 'RustyBot startup is not masked'
    require_stopped "$stack_unit"
    running=$(docker --host unix:///var/run/docker.sock ps --quiet \
        --filter label=com.docker.compose.project=rustybot-vps)
    [[ -z "$running" ]] || deny 'RustyBot project containers are still running'
}

[[ $(systemctl show --property=LoadState --value "$legacy_unit") == loaded ]] ||
    deny 'The legacy bot service unit must be loaded'
require_stopped "$legacy_unit"

if [[ "$action" == freeze ]]; then
    status=$(systemctl show --property=LoadState --value "$stack_unit")
    [[ "$status" == loaded || "$status" == masked ]] ||
        deny 'The RustyBot stack service unit must be available'
    # Invalidate prior reconciliation before attempting a fresh freeze.
    rm -f -- "$current"
    systemctl disable "$stack_unit"
    systemctl mask --runtime "$stack_unit"
    systemctl stop "$stack_unit"
    require_frozen
    freeze_id=$(< /proc/sys/kernel/random/uuid)
    pending=$(mktemp "$state/.freeze.XXXXXXXX")
    trap 'rm -f -- "$pending"' EXIT
    printf '%s\n' "$freeze_id" "$boot_id" "$legacy_unit" > "$pending"
    mv -T -- "$pending" "$current"
    printf 'freeze_id=%s\n' "$freeze_id"
    exit 0
fi

[[ -f "$current" && ! -L "$current" ]] || deny 'A current freeze is required before resume'
mapfile -t freeze < "$current"
[[ ${#freeze[@]} == 3 && ${freeze[0]} =~ ^[0-9a-f-]{36}$ &&
    ${freeze[1]} == "$boot_id" && ${freeze[2]} == "$legacy_unit" ]] ||
    deny 'The current rollback freeze does not match this boot and legacy service'
freeze_id=${freeze[0]}
receipt="$state/$freeze_id.verified"
[[ -f "$receipt" && ! -L "$receipt" &&
    $(stat --format='%u:%a' -- "$receipt") == "$EUID:600" ]] ||
    deny 'A private verification receipt for the current freeze is required'
mapfile -t verification < "$receipt"
[[ ${#verification[@]} == 5 && ${verification[0]} == "freeze_id=$freeze_id" &&
    ${verification[1]} == target_snapshot_verified=yes &&
    ${verification[2]} =~ ^database_writes=(none|replayed)$ &&
    ${verification[3]} =~ ^media_writes=(none|replayed)$ &&
    ${verification[4]} == erasure_replay_verified=yes ]] ||
    deny 'The receipt must record verified preservation and reconciliation'
require_frozen
# The service may reopen writes even if systemctl never confirms the start.
rm -- "$current"
systemctl start "$legacy_unit"
systemctl is-active --quiet "$legacy_unit"
