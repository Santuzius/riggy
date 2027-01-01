# Making a release

A release ships one file for x86_64 Linux, the AppImage, with its `.zsync` file for updates. Nix users get the same programs: the flake downloads them from the AppImage (`nix/package-bin.nix`), so nothing is compiled and no binary cache is needed.

Work happens on `main`. Tags are `vX.Y.Z`. Until Riggy is complete there are only pre-releases, which GitHub does not offer as the latest one.

## Steps
Docker, Nix and the [room](room.md) (`scripts/build-room.sh`) are needed. `scripts/release.sh X.Y.Z --pre` does everything from a clean, pushed `main`; without `--pre` it makes a full release, with `--dry-run` it only builds and checks.

1. **Bump** the version in `Cargo.toml` and `Cargo.lock`, and run `scripts/check.sh`.
2. **Build** the AppImage with `scripts/build-appimage.sh` into `temp/release/`.
3. **Check** with `scripts/check-appimage.sh` that core, view and speech server start in bare containers of Ubuntu 22.04, Debian 12 and Fedora 42.
4. **Pin the AppImage for Nix:** version and hash of exactly this file go into `nix/release.json`. Never rebuild the AppImage after this step: a new build has a different hash.
5. **Commit** (`:bookmark: Bump version to X.Y.Z`), tag and push.
6. **Draft release** with the AppImage, its `.zsync` file and `SHA256SUMS`, and the notes from `temp/release/notes-X.Y.Z.md`.

Then read the draft and publish it on GitHub. Until then `github:Santuzius/riggy` cannot be built with Nix, because the AppImage cannot be downloaded yet. Publishing starts the workflow [Nix release](../.github/workflows/nix-release.yml), which builds and starts the Nix package on GitHub's runners.

## Release notes
In the style of [Zed's](https://github.com/zed-industries/zed/releases): one sentence naming the main changes, then `## Features` grouped by `### Area` (Desktop, Speech, Agents, Nix, Other …) and `## Bug Fixes`, plus `## Updating` if users have to do something. One bullet per change, usually one short sentence, starting with Added, Improved, Changed, Reduced or Fixed; the details belong in the commit, not the notes. Patch releases are just a flat list of such bullets.

## The AppImage
- `appimage/Dockerfile` builds in Ubuntu 22.04, so glibc 2.35 is the minimum. The view is exported outside the container, with the Godot of the flake, and runs in Godot's official Linux template.
- Libraries that a system may lack lie in `usr/lib/fallback/`; `AppRun` uses each of them only where the system has none.
- The licenses of everything inside are collected during the build into `usr/share/licenses/riggy/`. A crate whose license is not in `appimage/about.toml` stops the build.
- `Riggy-….AppImage mcp` and `Riggy-….AppImage mcp browser` start the MCP servers, as do links named `riggy-mcp` and `riggy-browser` to the AppImage.
- The room lies next to the programs as a pack of its own, `rooms/control_deck.pck`, with its credits and license among the others. A room older than its layout stops the build.
- The voice model is not inside.

## The search engine
SearXNG, the program behind the web search, has a release of its own with the fixed tag `searxng`, which the workflow "Search" renews every Monday:

1. `scripts/build-search.sh` packs the newest SearXNG with its libraries and a Python that runs on any distribution with glibc 2.28 or newer.
2. `scripts/check-search.sh` searches with it through Riggy. Search engines often block GitHub's computers, so that alone is no failure.
3. `scripts/sign-search.sh` signs it, in a job of its own that runs no foreign code. Its key is the repository's secret `SEARCH_KEY`; the public half is `crates/infrastructure/src/search_engines/pack.pub`. With another key, Riggys that are installed already take no updates any more.

## The plugins
The [plugins for websites](plugins.md) have a repository of their own, [riggy-plugins](https://github.com/Santuzius/riggy-plugins). A workflow there signs them after every change and puts them into its release `plugins`; the public half of that key is `crates/infrastructure/src/web_pages/plugins.pub`. A release of Riggy contains none of them.

## The Nix package
On NixOS:

```nix
inputs.riggy.url = "github:Santuzius/riggy/vX.Y.Z";
# in the modules of the machine:
imports = [ inputs.riggy.nixosModules.default ];
services.riggy.enable = true;
```

`autoPatchelfHook` points the programs at the libraries of nixpkgs. The package has no wrapper: core, view and speech server find each other because they lie in one folder.
