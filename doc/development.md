# Development

## Set up
Rust comes from [rustup](https://rustup.rs) (the version is in `rust-toolchain.toml`), everything else from the flake: `nix develop`, or [direnv](https://direnv.net) with the `.envrc`. Without Nix you need Godot 4.7, `pkg-config`, `libclang` and the headers of ALSA. To speak, Riggy needs `tts-server` of [qwentts-nix](https://github.com/Santuzius/qwentts-nix) in `PATH` and the voice model, which the page "Setup" of the settings downloads.

## Build and run
```bash
cargo build --workspace     # the core and the Godot extension
RIGGY_VIEW=scripts/riggy-view target/debug/riggy    # the core, which starts the view
```

An agent reaches a core built this way with `target/debug/riggy mcp` as its MCP server. `RIGGY_SOCKET` moves the socket, so a test core runs next to the real one. The core reads and changes your real settings and autostart entry unless `XDG_CONFIG_HOME` names another folder.

The Godot editor opens the folder `godot/`. It loads the extension from `target/debug`, so build first.

## Change Riggy's model
The model is `assets/avatars/riggy/riggy.blend` (Blender 5.2), its textures lie next to it; Godot reads them through the link `godot/avatars/riggy/textures`.

1. After a change in Blender: `blender -b assets/avatars/riggy/riggy.blend --python scripts/export_riggy.py`. It writes `riggy.glb` with every moving part as an object of its own: eyelids, the ring and the barrel of the camera, antennas, wings and valve. The parts of the camera are separate in Blender and become one object each; the slider "Focus" on the tab "Riggy" moves it there.
2. Godot does not take over Blender's materials. Its own have the same names (`materials/`) and the same settings (`shaders/look.gdshaderinc`); a new material is also entered in the import settings of `riggy.glb`.
3. `avatars/riggy/comparison.tscn` shows the model with the camera and the light of the blend file, to compare it with a picture from Blender.

A new texture whose edges must stay sharp (paint, masks) gets `high_quality` in its import settings.

## Try out sound
Tests of the sound output never use the real loudspeakers. A private PipeWire with a `support.null-audio-sink` and a WirePlumber of its own (own `XDG_RUNTIME_DIR`, `XDG_CONFIG_HOME` and `XDG_STATE_HOME`) takes the sound, and `pw-record` records it. Switch the hardware off in that WirePlumber (`hardware.audio`, `hardware.bluetooth`, `hardware.video-capture` and all `monitor.*` as `disabled` in the profile `main`): otherwise it takes over the real sound card, plays there and changes its volume. Check with `pw-dump` that the silent output is the only one before anything is played.

## Try out windows
Mascots and settings are tried out on a [desktop for agents](interfaces.md#for-agents-programs-with-windows), not on the one in use. Start `target/debug/riggy` there with `app_launch` and, in `env`, `RIGGY_VIEW` as the full path of `scripts/riggy-view` and a `RIGGY_SOCKET` of its own; without that it finds the Riggy of the user. Its settings are empty ones, since the home folder is. `RIGGY_STILL=1` keeps the mascots still for pictures.

## Check
`scripts/check.sh` runs the formatter, clippy, all tests and Godot without a window. Every commit has to pass it, and GitHub runs the same for every push. The tests include one for the [layers](architecture.md#layers).

Codex can be tried without an account: with a `CODEX_HOME` of its own whose `config.toml` names a provider at a local address (`[model_providers.NAME]` with `base_url` and `wire_api = "responses"`), a small HTTP server stands in for the model. Its requests show what Codex passes on from Riggy, and its answers can call any tool.
