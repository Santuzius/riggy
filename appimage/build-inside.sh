#!/usr/bin/env bash
# Runs inside the container of appimage/Dockerfile: builds the core, the Godot extension and the speech server from /src and packs them with the exported view into /out/Riggy-<version>-x86_64.AppImage.
set -euo pipefail
# RUSTUP_TOOLCHAIN: the image's Rust as it is; rust-toolchain.toml would add clippy and rustfmt.
export CARGO_HOME=/cache/cargo CARGO_TARGET_DIR=/cache/target RUSTUP_TOOLCHAIN=stable
cd /src/riggy
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
app=/cache/AppDir
bin="$app/usr/bin"
rm -rf "$app"
mkdir -p "$bin"

echo "== Core and extension"
cargo build --release --locked --workspace
install -m755 "$CARGO_TARGET_DIR/release/riggy" "$CARGO_TARGET_DIR/release/libriggy_view.so" "$bin/"

echo "== Speech server"
# One processor part per generation, loaded at run time, so it runs on every x86_64 computer; every part looks for the others next to itself.
server=/cache/qwentts
cmp -s /src/qwentts.version "$server/version" || rm -rf "$server"
cmake -S /src/qwentts -B "$server" -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=ON -DGGML_VULKAN=ON -DGGML_NATIVE=OFF -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DCMAKE_INSTALL_RPATH='$ORIGIN' -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON >/cache/cmake.log
mapfile -t processors < <(ninja -C "$server" -t targets all | grep -o '^ggml-cpu-[a-z0-9]*:' | tr -d : | sort -u)
cmake --build "$server" --target tts-server ggml-vulkan "${processors[@]}" >/cache/ninja.log 2>&1 || { tail -30 /cache/ninja.log; exit 1; }
cp /src/qwentts.version "$server/version"
install -m755 "$server/tts-server" "$bin/"
find "$server" -name 'libggml*.so*' -exec cp -P {} "$bin/" \;
strip --strip-unneeded "$bin"/libggml*.so "$bin/tts-server"

install -m755 /src/wireproxy "$bin/"

echo "== View"
# Godot finds the pack by the name of the program and the extension next to it.
install -m755 /src/view/riggy-view "$bin/"
install -m644 /src/view/riggy-view.pck "$bin/"
[ ! -d /src/rooms ] || cp -r /src/rooms "$bin/"

echo "== AppImage"
install -m755 appimage/AppRun "$app/AppRun"
install -Dm644 assets/riggy.desktop "$app/riggy.desktop"
install -Dm644 assets/riggy.desktop "$app/usr/share/applications/riggy.desktop"
install -Dm644 assets/icons/riggy.svg "$app/riggy.svg"
install -Dm644 assets/icons/riggy.svg "$app/usr/share/icons/hicolor/scalable/apps/riggy.svg"
licenses="$app/usr/share/licenses/riggy"
mkdir -p "$licenses/libraries"
cp LICENSE LICENSING.md assets/avatars/riggy/CREDITS.md /src/licenses/* "$licenses/"
# Of the avatar and the display.
cp assets/avatars/riggy/LICENSE "$licenses/CC-BY-4.0.txt"
# Each library lies in a folder of its own name, so AppRun can add just the missing ones.
for name in libasound.so.2 libvulkan.so.1 libgomp.so.1 libXcursor.so.1 libXinerama.so.1 libXrandr.so.2 libXi.so.6 libXrender.so.1 libXext.so.6 libXfixes.so.3 libxkbcommon.so.0; do
  file="$(readlink -f "/usr/lib/x86_64-linux-gnu/$name")"
  install -Dm644 "$file" "$app/usr/lib/fallback/$name/$name"
  package="$(dpkg -S "$file" /usr/lib/x86_64-linux-gnu/$name 2>/dev/null | head -1 | cut -d: -f1)"
  cp "/usr/share/doc/$package/copyright" "$licenses/libraries/$package.txt"
done
cd /out
# The update information lets AppImageUpdate and Gear Lever fetch newer releases from GitHub; appimagetool writes the matching .zsync next to it.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 /opt/appimagetool --no-appstream -u "gh-releases-zsync|Santuzius|riggy|latest|Riggy-*-x86_64.AppImage.zsync" "$app" "Riggy-$version-x86_64.AppImage"
