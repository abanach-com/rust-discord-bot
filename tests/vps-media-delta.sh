#!/usr/bin/env bash
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
source="$work/source"
target="$work/staging"
mkdir -- "$source" "$target"

printf unchanged > "$source/unchanged"
printf before > "$source/revised"
printf obsolete > "$source/retired"
rsync -rltc -- "$source/" "$target/"
printf 'after!' > "$source/revised"
touch -r "$target/revised" "$source/revised"
rm -- "$source/retired"
printf created > "$source/new"

rsync -rltci --dry-run --delete-delay -- "$source/" "$target/" > "$work/preview"
grep -q ' revised$' "$work/preview"
grep -q ' new$' "$work/preview"
grep -q '^\*deleting .*retired$' "$work/preview"
if grep -q ' unchanged$' "$work/preview"; then
    echo 'The preview selected unchanged content' >&2
    exit 1
fi
[[ ! -e "$target/new" && -e "$target/retired" && $(< "$target/revised") == before ]]

rsync -rltci --delete-delay -- "$source/" "$target/" > "$work/applied"
[[ $(< "$target/new") == created && $(< "$target/revised") == 'after!' &&
    $(< "$target/unchanged") == unchanged && ! -e "$target/retired" ]]
[[ -z $(rsync -rltci --dry-run --delete-delay -- "$source/" "$target/") ]]
printf 'Media delta preview, same-size same-mtime update, deletion and no-op retry passed.\n'
