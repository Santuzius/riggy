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
    output=$(timeout 120 godot --headless --path godot "$@" 2>&1) || { echo "$output"; return 1; }
    ! grep -E 'ERROR|WARNING' <<<"$output"
}

# Without a core the scene loads and closes again.
scenes() { godot_without_errors --import && RIGGY_SOCKET=/nonexistent godot_without_errors --quit-after 100; }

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
