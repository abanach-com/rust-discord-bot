#!/usr/bin/env bash
set -euo pipefail

data_mount=${1:?Pass the absolute data mount path}
pob_update=${POB_UPDATE_PROGRAM:?Set the installed PoB update executable}
knowledge_update=${POE_KNOWLEDGE_UPDATE_PROGRAM:?Set the installed PoE knowledge update executable}
for program in "$pob_update" "$knowledge_update"; do
    if [[ "$program" != /* || ! -f "$program" || ! -x "$program" ]]; then
        printf 'RustyBot updater must be an absolute executable: %s\n' "$program" >&2
        exit 1
    fi
done

result=0
"$pob_update" "$data_mount/pob" || result=1
"$knowledge_update" "$data_mount/poedb" "$data_mount/poe-data" || result=1
exit "$result"
