#!/usr/bin/env bash
# Point the shared porthmos-common crates at a local checkout, or back at the tag.
#   scripts/link-common.sh /path/to/porthmos-common   link
#   scripts/link-common.sh off                        unlink
set -euo pipefail
cd "$(dirname "$0")/.."
local_file=.cargo/local.toml
case "${1:-}" in
  off) rm -f "$local_file"; echo "porthmos-common: using the tagged release" ;;
  "") echo "usage: $0 <path-to-porthmos-common>|off" >&2; exit 2 ;;
  *)
    dir=$(cd "$1" && pwd)
    [ -f "$dir/porthmos-audit/Cargo.toml" ] || { echo "$dir is not a porthmos-common checkout" >&2; exit 1; }
    {
      echo '[patch."https://github.com/Tolmon/porthmos-common"]'
      for crate in "$dir"/porthmos-*/; do
        echo "$(basename "$crate") = { path = \"${crate%/}\" }"
      done
    } > "$local_file"
    echo "porthmos-common: using $dir" ;;
esac
