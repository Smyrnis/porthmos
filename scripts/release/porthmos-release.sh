#!/usr/bin/env bash
# Run the release tool from the porthmos-update tag that Cargo.toml pins, installing it on first use.
#   scripts/release/porthmos-release.sh package --product gui ...
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tag=$(sed -n 's|^porthmos-update = .*porthmos-update", tag = "\([^"]*\)".*|\1|p' "$root/Cargo.toml")
[ -n "$tag" ] || { echo "no porthmos-update tag found in Cargo.toml" >&2; exit 1; }
dir=$root/target/release-tool/$tag
cargo install --locked --quiet --git https://github.com/Tolmon/porthmos-update --tag "$tag" porthmos-release --root "$dir" >&2
exec "$dir/bin/porthmos-release" "$@"
