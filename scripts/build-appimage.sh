#!/usr/bin/env bash
# Builds temp/release/Riggy-<version>-x86_64.AppImage in an Ubuntu 22.04 container (appimage/Dockerfile), so it runs on distributions with glibc 2.35 or newer. Needs Docker and Nix. Cargo and the build directories are cached in the Docker volume riggy-appimage-cache.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -n "${IN_NIX_SHELL:-}" ] || exec nix develop -c "$0" "$@"
out="$PWD/temp/release"
src="$PWD/temp/appimage-src"
rm -rf "$src"
mkdir -p "$out" "$src"/{riggy,view,licenses}
docker build -q -t riggy-appimage appimage >/dev/null

# The working tree without build output, and what Godot has imported already.
git ls-files -z | tar --null -T - -cf - | tar -C "$src/riggy" -xf -
[ ! -d godot/.godot ] || cp -r godot/.godot "$src/riggy/godot/"

echo "== Room"
room=assets/private/rooms/control_deck.pck
if [ -f "$room" ]; then
  newer="$(find assets/rooms/control_deck.toml assets/rooms/display/display.glb scripts/room -name '*.pyc' -prune -o -type f -newer "$room" -print)"
  [ -z "$newer" ] || { echo "The room is older than $newer; build it anew with scripts/build-room.sh." >&2; exit 1; }
  install -Dm644 "$room" "$src/rooms/control_deck.pck"
  install -m644 assets/rooms/CREDITS.md "$src/licenses/ROOM-CREDITS.md"
  install -m644 assets/rooms/display/CREDITS.md "$src/licenses/DISPLAY-CREDITS.md"
  install -m644 "assets/private/build/Scifi_Starter_Kit - Godot/Creepy_Cat/Sci-Fi_Starter_Kit/LICENSE.txt" "$src/licenses/ROOM-LICENSE.txt"
else
  echo "There is no room (scripts/build-room.sh); this AppImage shows only the mascot."
fi

echo "== Licenses"
nix run --inputs-from . nixpkgs#cargo-about -- generate --locked -c appimage/about.toml appimage/about.hbs -o "$src/licenses/RUST-CRATES.txt"
godot_tag="$(godot --version | grep -oE '^[0-9.]+[0-9]\.stable' | sed 's/\.stable/-stable/')"
curl -sSfL "https://raw.githubusercontent.com/godotengine/godot/$godot_tag/COPYRIGHT.txt" -o "$src/licenses/GODOT.txt"
# The speech server at the version flake.lock names, with its submodules.
server="$(nix build --no-link --print-out-paths .#speech-server-source)"
# With its old dates, so the container compiles only a server it does not have yet.
cp -r --preserve=timestamps --no-preserve=mode "$server" "$src/qwentts"
echo "$server" >"$src/qwentts.version"
for license in "$src/qwentts/LICENSE" "$src"/qwentts/*/LICENSE "$src"/qwentts/vendor/*/LICENSE; do
  [ ! -f "$license" ] || { echo "== ${license#"$src/"}"; cat "$license"; echo; }
done >"$src/licenses/SPEECH-SERVER.txt"
for license in crates/infrastructure/src/web_pages/scripts/libraries/*-LICENSE; do
  echo "== $(basename "$license" -LICENSE)"; cat "$license"; echo
done >"$src/licenses/PAGE-READER.txt"
# The program that connects the search with a VPN, and the Go libraries in it.
install -m755 "$(nix build --no-link --print-out-paths .#wireproxy)/bin/wireproxy" "$src/wireproxy"
modules="$(nix build --no-link --print-out-paths .#wireproxy.goModules)"
{
  echo "== wireproxy"; cat "$(nix build --no-link --print-out-paths .#wireproxy.src)/LICENSE"; echo
  find -L "$modules" -iname 'license*' | sort | while read -r license; do
    echo "== ${license#"$modules/"}"; cat "$license"; echo
  done
} >"$src/licenses/WIREPROXY.txt"

echo "== View"
# The editor loads the extension while it exports. The one that is packed comes from the container.
cargo build --quiet --locked -p riggy-view
for profile in debug release; do
  install -D target/debug/libriggy_view.so "$src/riggy/target/$profile/libriggy_view.so"
done
mkdir -p "$src/riggy/godot/.godot"
echo "res://riggy.gdextension" >"$src/riggy/godot/.godot/extension_list.cfg"
for action in "--import" "--export-pack Linux $src/view/riggy-view.pck"; do
  # shellcheck disable=SC2086 # two arguments and a path without spaces
  log="$(timeout 600 godot --headless --path "$src/riggy/godot" $action 2>&1)" && ! grep -E 'ERROR' <<<"$log" || { echo "$log" >&2; exit 1; }
done
rm -rf "$src/riggy/target" "$src/riggy/godot/.godot"
templates="$(nix build --no-link --print-out-paths --inputs-from . nixpkgs#godot_4-export-templates-bin)"
install -m755 "$templates"/share/godot/export_templates/*/linux_release.x86_64 "$src/view/riggy-view"

docker run --rm -v riggy-appimage-cache:/cache ubuntu:22.04 chown "$(id -u):$(id -g)" /cache
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/cache -v riggy-appimage-cache:/cache -v "$src:/src:ro" -v "$out:/out" riggy-appimage /opt/build-inside.sh
rm -rf "$src"
ls -l "$out"/Riggy-*-x86_64.AppImage*
