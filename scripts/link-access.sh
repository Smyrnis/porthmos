#!/usr/bin/env bash
# Point the shared porthmos-access crates at a local checkout, or back at the tag.
#   scripts/link-access.sh /path/to/porthmos-access   link
#   scripts/link-access.sh off                        unlink
set -euo pipefail
cd "$(dirname "$0")/.."
local_file=.cargo/local-access.toml
case "${1:-}" in
  off) rm -f "$local_file"; echo "porthmos-access: using the tagged release" ;;
  "") echo "usage: $0 <path-to-porthmos-access>|off" >&2; exit 2 ;;
  *)
    dir=$(cd "$1" && pwd)
    [ -f "$dir/porthmos-ssh/Cargo.toml" ] || { echo "$dir is not a porthmos-access checkout" >&2; exit 1; }
    {
      echo '[patch."https://github.com/Tolmon/porthmos-access"]'
      for crate in "$dir"/porthmos-*/; do
        echo "$(basename "$crate") = { path = \"${crate%/}\" }"
      done
    } > "$local_file"
    echo "porthmos-access: using $dir" ;;
esac
