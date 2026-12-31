#!/usr/bin/env bash
# Searches with the pack from scripts/build-search.sh through a Riggy of its own, as agents do. It fails if SearXNG does not work; search engines that block this computer are only named.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --quiet --locked -p riggy
folder="$(mktemp -d)"
mkdir -p "$folder"/{pack,config/riggy,run}
zstd -dc temp/search/searxng-*-x86_64.tar.zst | tar -xf - -C "$folder/pack"
printf '[servers]\nsearching = true\n[speech]\non = false\n[view]\nshown = "off"\n' >"$folder/config/riggy/settings.toml"
export XDG_CONFIG_HOME="$folder/config" XDG_DATA_HOME="$folder/data" XDG_STATE_HOME="$folder/state" XDG_CACHE_HOME="$folder/cache" XDG_RUNTIME_DIR="$folder/run" RIGGY_SOCKET="$folder/run/riggy.sock"
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
PATH="$folder/pack:$PATH" target/debug/riggy >"$folder/core.log" 2>&1 &
core=$!
trap 'kill "$core"; wait "$core" 2>/dev/null || true; rm -rf "$folder"' EXIT
for _ in $(seq 100); do [ -S "$RIGGY_SOCKET" ] && break; sleep 0.1; done
answer="$(target/debug/riggy search "linux kernel" 2>&1)" || true
echo "$answer" | head -n 12
if grep -q '^1\. ' <<<"$answer"; then
  echo "Search: works."
elif grep -q 'are blocked for now' <<<"$answer"; then
  echo "Search: SearXNG works, but every engine blocks this computer."
else
  cat "$folder/core.log" "$folder/state/riggy/search.log" >&2 || true
  echo "Search: FAILED" >&2
  exit 1
fi
