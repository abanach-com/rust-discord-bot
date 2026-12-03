#!/usr/bin/env bash
set -euo pipefail

profile=${1:-}
case "$profile" in
  dev) profile_args=() ;;
  release) profile_args=(--release) ;;
  *) echo "Use the dev or release profile." >&2; exit 2 ;;
esac
shift

versions=$(cargo tree --locked --all-features --target all --prefix none --format '{p}' "$@" \
  | awk '$1 == "curve25519-dalek" { print $2 }' | sort -u)
if [[ "$versions" != v4.1.3 ]]; then
  echo "Dalek resolution changed. Reassess the RUSTSEC-2026-0620 build policy." >&2
  exit 1
fi

cfg=$(cargo rustc --locked "${profile_args[@]}" "$@" \
  -p curve25519-dalek@4.1.3 --lib -- --print cfg)
backend=$(grep '^curve25519_dalek_backend=' <<< "$cfg")
case "$backend" in
  'curve25519_dalek_backend="serial"'|'curve25519_dalek_backend="simd"'|'curve25519_dalek_backend="fiat"') ;;
  *) echo "Expected exactly one unaffected Dalek backend." >&2; exit 1 ;;
esac
if grep -qx 'nightly' <<< "$cfg"; then
  echo "The locked Dalek build must exclude the nightly configuration." >&2
  exit 1
fi
printf 'Dalek 4.1.3 (%s): %s, nightly cfg absent.\n' "$profile" "$backend"
