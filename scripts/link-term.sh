#!/usr/bin/env bash
# Point the porthmos-term crate at a local checkout, or back at the tag.
#   scripts/link-term.sh /path/to/porthmos-term   link
#   scripts/link-term.sh off                      unlink
set -euo pipefail
cd "$(dirname "$0")/.."
local_file=.cargo/local-term.toml
case "${1:-}" in
  off) rm -f "$local_file"; echo "porthmos-term: using the tagged release" ;;
  "") echo "usage: $0 <path-to-porthmos-term>|off" >&2; exit 2 ;;
  *)
    dir=$(cd "$1" && pwd)
    [ -f "$dir/porthmos-term/Cargo.toml" ] || { echo "$dir is not a porthmos-term checkout" >&2; exit 1; }
    printf '[patch."https://github.com/Tolmon/porthmos-term"]\nporthmos-term = { path = "%s/porthmos-term" }\n' "$dir" > "$local_file"
    echo "porthmos-term: using $dir" ;;
esac
