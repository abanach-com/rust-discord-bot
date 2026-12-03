#!/usr/bin/env bash
set -euo pipefail
umask 077

cd -- "$(dirname -- "$0")/.."
work=$(mktemp -d)
fixture=$(mktemp -d /dev/shm/rustybot-rollback-test.XXXXXXXX)
trap 'rm -rf -- "$work" "$fixture"' EXIT
export PATH="$work:$PATH" CALLS="$work/calls" FIXTURE="$fixture/data"
mkdir -p "$FIXTURE"/{postgres,media,pob,poedb,poe-data,backups}
touch "$FIXTURE/.rustybot-data-volume"

cat > "$work/mountpoint" <<'MOCK'
#!/usr/bin/env bash
[[ "$*" == "--quiet -- $FIXTURE" ]]
MOCK

cat > "$work/systemctl" <<'MOCK'
#!/usr/bin/env bash
set -eu
case $1 in
    show)
        if [[ $2 == --property=LoadState ]]; then
            [[ ${MOCK_FAILURE:-} == unloaded ]] && echo not-found || echo loaded
        elif [[ ${*: -1} == legacy-fixture.service && -f "$FIXTURE/legacy-active" ]]; then
            echo active
        else
            echo inactive
        fi
        ;;
    disable|mask|stop)
        echo "$*" >> "$CALLS"
        [[ ${MOCK_FAILURE:-} != "$1" ]]
        if [[ $1 == mask ]]; then touch "$FIXTURE/masked"; fi
        ;;
    is-enabled)
        if [[ -f "$FIXTURE/masked" ]]; then echo masked-runtime; else echo disabled; fi
        exit 1
        ;;
    start)
        echo "start $2" >> "$CALLS"
        touch "$FIXTURE/legacy-active"
        [[ ${MOCK_FAILURE:-} != lost_start_reply ]]
        ;;
    is-active)
        echo "active $3" >> "$CALLS"
        [[ ${MOCK_FAILURE:-} != inactive ]]
        ;;
    *) exit 99 ;;
esac
MOCK

cat > "$work/docker" <<'MOCK'
#!/usr/bin/env bash
set -eu
[[ "$*" == '--host unix:///var/run/docker.sock ps --quiet --filter label=com.docker.compose.project=rustybot-vps' ]]
echo 'check project containers' >> "$CALLS"
case ${MOCK_FAILURE:-} in
    docker) exit 1 ;;
    running) echo fixture-container ;;
esac
MOCK

chmod +x "$work/mountpoint" "$work/systemctl" "$work/docker"
switch() { bash deploy/rollback-noctis.sh "$1" "$FIXTURE" legacy-fixture.service; }
state="$FIXTURE/backups/.noctis-rollback"
stack="rustybot-vps@$(systemd-escape --path "$FIXTURE").service"

refuse() {
    : > "$CALLS"
    if switch "$1" > "$work/refusal.log" 2>&1 || grep -q '^start ' "$CALLS"; then
        printf 'Unsafe %s succeeded in scenario %s\n' "$1" "${MOCK_FAILURE:-receipt}" >&2
        exit 1
    fi
}

receipt() {
    printf 'freeze_id=%s\ntarget_snapshot_verified=yes\ndatabase_writes=%s\nmedia_writes=replayed\nerasure_replay_verified=yes\n' \
        "$1" "$2" > "$state/$1.verified"
}

refuse resume
for failure in unloaded disable mask stop docker running; do
    MOCK_FAILURE=$failure refuse freeze
done

: > "$CALLS"
id=$(switch freeze)
id=${id#freeze_id=}
diff -u <(printf '%s\n' "disable $stack" "mask --runtime $stack" "stop $stack" \
    'check project containers') "$CALLS"

refuse resume
receipt "$id" pending
refuse resume
receipt "$id" replayed
chmod 0640 "$state/$id.verified"
refuse resume
chmod 0600 "$state/$id.verified"

old_id=$id
id=$(switch freeze)
id=${id#freeze_id=}
[[ "$old_id" != "$id" && -f "$state/$old_id.verified" ]]
refuse resume
receipt "$id" replayed
printf 'freeze_id=%s\ntarget_snapshot_verified=yes\ndatabase_writes=replayed\nmedia_writes=replayed\nerasure_replay_verified=no\n' \
    "$id" > "$state/$id.verified"
refuse resume

receipt "$id" replayed
rm -- "$FIXTURE/masked"
refuse resume
touch "$FIXTURE/masked"
MOCK_FAILURE=running refuse resume

# Either call may fail after the legacy writer has already started.
for failure in lost_start_reply inactive; do
    : > "$CALLS"
    if MOCK_FAILURE=$failure switch resume; then
        echo "Expected the simulated service failure: $failure" >&2
        exit 1
    fi
    grep -qx 'start legacy-fixture.service' "$CALLS"
    [[ -e "$FIXTURE/legacy-active" ]]
    rm -- "$FIXTURE/legacy-active"
    refuse resume
    id=$(switch freeze)
    id=${id#freeze_id=}
    receipt "$id" replayed
done

: > "$CALLS"
switch resume
diff -u <(printf '%s\n' 'check project containers' 'start legacy-fixture.service' \
    'active legacy-fixture.service') "$CALLS"
[[ ! -e "$state/current" ]]
refuse resume

printf 'Noctis resume required a fresh frozen state and verified target, database, media and erasure receipt.\n'
