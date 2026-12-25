#!/usr/bin/env bash
# Builds a room into assets/private/rooms/<room>.pck, a draft into assets/private/drafts/: downloads the "Sci-fi Starter Kit", puts its pieces together as assets/rooms/<room>.toml says, bakes the light and packs the result for Godot. See doc/room.md.
#   scripts/build-room.sh [ROOM] [--draft] [--gpu]
set -euo pipefail
cd "$(dirname "$0")/.."
[ -n "${RIGGY_ROOM_SHELL:-}" ] || exec nix develop .#room -c "$0" "$@"

room=control_deck
[[ "${1:-}" == "" || "$1" == --* ]] || { room=$1; shift; }
private="$PWD/assets/private"
archive="$private/scifi-starter-kit-1.0.0.zip"
address="https://store.godotengine.org/asset/creepy-cat/scifi-starter-kit/download/2303/"
hash="dea7d2e4625bfdc1a9649f6aa2ec5cb2a4c88432e3d86b3bd0b21f59bc61afc9"
kit="$private/build/Scifi_Starter_Kit - Godot"
project="$private/build/$room"
# A draft never takes the place of the finished room, which goes into the AppImage.
pack="$private/rooms/$room.pck"
[[ " $* " != *" --draft "* ]] || { project+="_draft"; pack="$private/drafts/$room.pck"; }

is_genuine() { [ -f "$archive" ] && sha256sum --status -c <<<"$hash  $archive"; }

mkdir -p "$(dirname "$pack")" "$project"
if ! is_genuine; then
  echo "== Download (229 MB)"
  curl -fL --progress-bar "$address" -o "$archive"
  is_genuine || { echo "The download is not the version this script knows (SHA-256 $hash)." >&2; exit 1; }
fi
if [ ! -d "$kit" ]; then
  echo "== Unpack"
  # Complete or not there at all.
  rm -rf "$private/build/unpacking"
  unzip -q "$archive" -d "$private/build/unpacking"
  mv "$private/build/unpacking"/* "$private/build/"
fi

echo "== Build and bake"
log="$project.log"
blender --background --factory-startup --python-exit-code 1 --python scripts/room/build.py -- "$kit" "assets/rooms/$room.toml" "$project" "$@" >"$log" 2>&1 \
  || { tail -30 "$log" >&2; exit 1; }
grep -E '^(baked|triangles)' "$log"

echo "== Pack"
for action in "--import" "--export-pack Linux $pack"; do
  # shellcheck disable=SC2086 # two arguments and a path without spaces
  output="$(godot --headless --path "$project" $action 2>&1)" && ! grep -E 'ERROR|WARNING' <<<"$output" || { echo "$output" >&2; exit 1; }
done
ls -lh "$pack"
