#!/usr/bin/env bash
# Point the porthmos-update and porthmos-release crates at a local checkout, or back at the tag.
#   scripts/link-update.sh /path/to/porthmos-update   link
#   scripts/link-update.sh off                        unlink
set -euo pipefail
cd "$(dirname "$0")/.."
local_file=.cargo/local-update.toml
case "${1:-}" in
  off) rm -f "$local_file"; echo "porthmos-update: using the tagged release" ;;
  "") echo "usage: $0 <path-to-porthmos-update>|off" >&2; exit 2 ;;
  *)
    dir=$(cd "$1" && pwd)
    [ -f "$dir/porthmos-update/Cargo.toml" ] || { echo "$dir is not a porthmos-update checkout" >&2; exit 1; }
    {
      echo '[patch."https://github.com/Tolmon/porthmos-update"]'
      for crate in "$dir"/porthmos-*/; do
        echo "$(basename "$crate") = { path = \"${crate%/}\" }"
      done
    } > "$local_file"
    echo "porthmos-update: using $dir" ;;
esac
