#!/usr/bin/env bash
# Publishes one crate, waiting and trying again while crates.io says too many
# requests. A first release publishes 13 new crates, and crates.io lets an
# account create five at once and then one every ten minutes, so the sixth
# is refused with 429 until then. Used by publish.sh and the publish-crates
# job in sdk-builds.yml:
#
#   scripts/publish-crate.sh CRATE [cargo publish options...]
set -uo pipefail

crate="$1"
shift
for attempt in $(seq 1 12); do
  output=$(cargo publish -p "$crate" "$@" 2>&1)
  status=$?
  printf '%s\n' "$output"
  if [[ $status -eq 0 ]]; then
    exit 0
  fi
  if ! grep -qiE "429|too many requests|rate limit" <<<"$output"; then
    exit "$status"
  fi
  echo "crates.io is limiting new crates; trying $crate again in 10 minutes (attempt $attempt of 12)"
  sleep 600
done
echo "$crate: still refused after 12 tries" >&2
exit 1
