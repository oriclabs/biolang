#!/usr/bin/env bash
# Publishes the biolang crate and the engine crates it is built from to
# crates.io, in dependency order, by hand. The release workflow does this on
# a version tag (sdk-builds.yml, publish-crates); this is for a first
# publish or a repair. Run from the workspace root:
#
#   ./scripts/publish.sh --dry-run   # pack and build them all, publish nothing
#   ./scripts/publish.sh             # publish (needs CARGO_REGISTRY_TOKEN or `cargo login`)
#
# The list and order are scripts/package-crates.mjs's. A crate already on
# crates.io at this version is passed over.

set -euo pipefail

if [[ "${1:-}" == "--dry-run" ]]; then
  echo "=== DRY RUN: packing and building every crate from its packed files ==="
  exec node scripts/package-crates.mjs --verify
fi

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
node scripts/package-crates.mjs --stage
for crate in $(node scripts/package-crates.mjs --order); do
  status=$(curl -s -o /dev/null -w '%{http_code}' -A "biolang-release-check" \
    "https://crates.io/api/v1/crates/$crate/$version")
  if [[ "$status" == 200 ]]; then
    echo "$crate $version is on crates.io already"
    continue
  fi
  echo ">>> Publishing $crate $version..."
  bash scripts/publish-crate.sh "$crate" --allow-dirty
done
echo "=== Published. Users can now: cargo add biolang ==="
