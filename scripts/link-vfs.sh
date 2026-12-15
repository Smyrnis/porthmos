#!/usr/bin/env bash
# Point the shared porthmos-vfs crates at a local checkout, or back at the tag.
#   scripts/link-vfs.sh /path/to/porthmos-vfs   link
#   scripts/link-vfs.sh off                     unlink
set -euo pipefail
cd "$(dirname "$0")/.."
local_file=.cargo/local-vfs.toml
case "${1:-}" in
  off) rm -f "$local_file"; echo "porthmos-vfs: using the tagged release" ;;
  "") echo "usage: $0 <path-to-porthmos-vfs>|off" >&2; exit 2 ;;
  *)
    dir=$(cd "$1" && pwd)
    [ -f "$dir/porthmos-vfs/Cargo.toml" ] || { echo "$dir is not a porthmos-vfs checkout" >&2; exit 1; }
    {
      echo '[patch."https://github.com/Tolmon/porthmos-vfs"]'
      for crate in "$dir"/porthmos-*/; do
        echo "$(basename "$crate") = { path = \"${crate%/}\" }"
      done
    } > "$local_file"
    echo "porthmos-vfs: using $dir" ;;
esac
