#!/usr/bin/env bash
# Everything a commit has to pass; the workflow "Check" runs the same.
set -euo pipefail
cd "$(dirname "$0")/.."

# Clippy has a folder of its own, so it does not wait for the build.
lints() { CARGO_TARGET_DIR=target/clippy cargo clippy --quiet --locked --workspace --all-targets -- -D warnings; }

tests() { cargo test --quiet --locked --workspace; }

# Godot reports broken scenes and missing files as errors but still ends with success.
godot_without_errors() {
    local output
    # The first import compresses all textures, which takes minutes on GitHub.
    output=$(timeout 600 godot --headless --path godot "$@" 2>&1) || { echo "$output"; return 1; }
    ! grep -E 'ERROR|WARNING' <<<"$output"
}

# Godot crashes in a first import that has to find the extension itself (https://github.com/godotengine/godot/issues/111645), so it gets the list beforehand.
extension_list() {
    mkdir -p godot/.godot
    [ -e godot/.godot/extension_list.cfg ] || echo "res://riggy.gdextension" >godot/.godot/extension_list.cfg
}

# Without a core a scene loads and closes again. The room for tests stands for all rooms, since the real one is not part of the source code.
scenes() {
    export RIGGY_SOCKET=/nonexistent
    extension_list && godot_without_errors --import && godot_without_errors --quit-after 100 \
        && RIGGY_ROOM=res://rooms/test_room.tscn godot_without_errors --quit-after 100 \
        && RIGGY_SETTINGS=1 godot_without_errors --quit-after 100
}

cargo fmt --check
cargo build --quiet --locked --workspace
declare -A parts
for part in lints tests scenes; do
    "$part" & parts[$part]=$!
done
failed=0
for part in "${!parts[@]}"; do
    wait "${parts[$part]}" && echo "$part: passed" || { echo "$part: FAILED"; failed=1; }
done
exit $failed
