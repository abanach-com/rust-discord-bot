#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export PATH="$work:$PATH" CALLS="$work/calls"

cat > "$work/systemctl" <<'MOCK'
#!/usr/bin/env bash
set -eu
case $1 in
    show)
        if [[ ${MOCK_FAILURE:-} == unloaded && ${*: -1} == legacy-fixture.service ]]; then
            echo not-found
        else
            echo loaded
        fi
        ;;
    disable|stop)
        echo "$1 $2" >> "$CALLS"
        [[ ${MOCK_FAILURE:-} != "$1" ]]
        ;;
    start)
        echo "start $2" >> "$CALLS"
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
[[ "$*" == '--host unix:///var/run/docker.sock ps --quiet --filter label=com.docker.compose.project=rustybot-vps --filter label=com.docker.compose.service=bot' ]]
echo 'check bot containers' >> "$CALLS"
case ${MOCK_FAILURE:-} in
    docker) exit 1 ;;
    running) echo fixture-container ;;
esac
MOCK

chmod +x "$work/systemctl" "$work/docker"
switch=(bash deploy/rollback-noctis.sh /srv/fixture-data legacy-fixture.service)
stack="rustybot-vps@$(systemd-escape --path /srv/fixture-data).service"

: > "$CALLS"
"${switch[@]}"
diff -u <(printf '%s\n' "disable $stack" "stop $stack" 'check bot containers' \
    'start legacy-fixture.service' 'active legacy-fixture.service') "$CALLS"

for failure in unloaded disable stop docker running inactive; do
    : > "$CALLS"
    if MOCK_FAILURE=$failure "${switch[@]}" > "$work/failure.log" 2>&1; then
        printf 'Rollback unexpectedly succeeded in scenario %s\n' "$failure" >&2
        exit 1
    fi
    if [[ "$failure" != inactive ]] && grep -q '^start ' "$CALLS"; then
        printf 'Rollback started Noctis in scenario %s\n' "$failure" >&2
        exit 1
    fi
done
printf 'Rollback sequencing and six failure cases passed.\n'
