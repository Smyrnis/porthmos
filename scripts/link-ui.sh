#!/usr/bin/env bash
# Point the shared porthmos-ui crate at a local checkout, or back at the tag.
#   scripts/link-ui.sh /path/to/porthmos-ui   link
#   scripts/link-ui.sh off                    unlink
set -euo pipefail
cd "$(dirname "$0")/.."
local_file=.cargo/local-ui.toml
case "${1:-}" in
  off) rm -f "$local_file"; echo "porthmos-ui: using the tagged release" ;;
  "") echo "usage: $0 <path-to-porthmos-ui>|off" >&2; exit 2 ;;
  *)
    dir=$(cd "$1" && pwd)
    [ -f "$dir/porthmos-ui/Cargo.toml" ] || { echo "$dir is not a porthmos-ui checkout" >&2; exit 1; }
    printf '[patch."https://github.com/Tolmon/porthmos-ui"]\nporthmos-ui = { path = "%s/porthmos-ui" }\n' "$dir" > "$local_file"
    echo "porthmos-ui: using $dir" ;;
esac
