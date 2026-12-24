# Development

## Set up
Rust comes from [rustup](https://rustup.rs) (the version is in `rust-toolchain.toml`), everything else from the flake: `nix develop`, or [direnv](https://direnv.net) with the `.envrc`. Without Nix you need Godot 4.7.

## Build and run
```bash
cargo build --workspace     # the core and the Godot extension
target/debug/riggy          # the core
godot --path godot          # the view; it closes when no core runs
```

An agent reaches a core built this way with `target/debug/riggy mcp` as its MCP server. `RIGGY_SOCKET` moves the socket, so a test core runs next to the real one.

The Godot editor opens the folder `godot/`. It loads the extension from `target/debug`, so build first.

## Check
`scripts/check.sh` runs the formatter, clippy, all tests and Godot without a window. Every commit has to pass it, and GitHub runs the same for every push. The tests include one for the [layers](architecture.md#layers).
