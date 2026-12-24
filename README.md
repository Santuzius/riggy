# Riggy

Bring your AI agent to life as a mascot figure or just use it in your creative project: an animated character living in your tray or on your desktop and speaking with a self-hosted TTS server.

> [!NOTE]
> Built and tested only on Linux, KDE Plasma 6 and Nvidia T1000 4GB VRAM GPU: weak hardware, but almost instant high quality outputs in default configuration!

## Quick start 🚀

### 0. Install/use Nix

Riggy comes as a Nix flake. On NixOS, switch on flakes in your configuration:

```nix
nix.settings.experimental-features = [ "nix-command" "flakes" ];
```

On other Linux distributions, install Nix as described on [nixos.org/download](https://nixos.org/download/).

### 1. Install the flake

On NixOS, add Riggy to your system flake. This also runs the speech server:

```nix
# flake inputs
riggy.url = "github:Santuzius/riggy";

# configuration
imports = [ inputs.riggy.nixosModules.default ];
services.riggy.enable = true;
```

Then rebuild your system, e.g. with `sudo nixos-rebuild switch`.

On other distributions, install it with:

```bash
nix profile add github:Santuzius/riggy
```

The tray then runs the speech server itself.

### 2. Install models

Models are not part of the repository.

#### TTS

The default TTS model is [Serveurperso/Qwen3-TTS-GGUF from the Hugging Face](https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF).

<details><summary>Its license note</summary>
[Serveurperso/Qwen3-TTS-GGUF](https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF), licensed under Apache-2.0.
</details>

Download `qwen-talker-0.6b-customvoice-Q8_0.gguf` and `qwen-tokenizer-12hz-Q8_0.gguf`. Then install them using:

```bash
riggy install ./qwen-talker-0.6b-customvoice-Q8_0.gguf ./qwen-tokenizer-12hz-Q8_0.gguf
```

#### Avatars

Riggy brings mapping files for the GLB avatars below; a VRM avatar needs none. Download each, unpack it, and install it from its folder with the command in the table; it then appears in the tray menu under its file name.

|Avatar|Author|Screenshot|Features|Source|Install command|License|
|---|---|---|---|---|---|---|
|Cyborg girl|[3dchmoshnik](https://www.fab.com/sellers/3dchmoshnik/about)|<img src="doc/images/Screenshot_20261114_203121.png" alt="Cyborg girl by 3dchmoshnik" width="250">|Humanoid, animated idle, walking and speaking|[link](https://www.fab.com/listings/78cf53b9-75d0-4731-b59b-5bb4ededde54)|`riggy install ./cyborg_girl.glb`|[CC BY 4.0](https://creativecommons.org/licenses/#licenses-40)|
|Ballytic-813c|[Lio-3DW](https://www.fab.com/sellers/Lio-3DW/about)|<img src="doc/images/Screenshot_20261114_203211.png" alt="Ballytic-813c by Lio-3DW" width="250">|Non-humanoid, animated idle and speaking|[link](https://www.fab.com/listings/6ab2b5b2-393c-43fa-be61-f18d7753e31e)|`riggy install ./ModelFormats/Ballytic813c_Reforged_ByLio3DW.glb ./Textures/CleanTextures/1K_Textures/{"ColorMap[1K].jpg","ORM_Map[1K].png","NormalMap_GL[1K].png"} "./Textures/EmissionMap[1K].png"`|[Fab Standard License](https://www.fab.com/eula)|
|Cyber-style girl|[IBUKI-PLANET](https://ibukiplanet.booth.pm/)|<img src="doc/images/Screenshot_20261114_cyber.png" alt="Cyber-style girl by IBUKI-PLANET" width="250">|Humanoid (VRM), animated idle, walking and speaking|[link](https://ibukiplanet.booth.pm/items/4224646)|[convert it to VRM 1.0](doc/avatars.md#vrm-avatars), then `riggy install ./cyber_ver101.vrm`|[IBUKI-PLANET's terms of use](https://ibukiplanet.booth.pm/items/4224646) (non-commercial, no redistribution)|

Other avatars in GLB or VRM 1.0 format are installed the same way. A GLB avatar needs a mapping file that tells Riggy its bones and mouth shapes; see [doc/avatars.md](doc/avatars.md).

#### Animations

Without any animation packs installed you just get default not diversified idle standing and walking behavior. To keep your avatar from looking so boring, you can install these packs for some of the avatars:

|Pack|Author|Approved for|Clips|Source|Install command|License|
|---|---|---|---|---|---|---|
|Locomotion|[Motifect](https://www.fab.com/sellers/Motifect/about)|Cyborg girl (1/45), Cyber-style girl (1/45), |45: walking, running, turning, jumping, crouching, climbing|[link](https://www.fab.com/listings/021d0450-017e-4262-8769-03953338dacc)|`riggy install ./Animations/*.fbx`|[Fab Standard License](https://www.fab.com/eula)|
|Basic Motions|[PolyOne Studio](https://www.fab.com/sellers/PolyOne%20Studio/about)|None|23: idle, walking, running, turning, jumping, climbing, emotions|[link](https://www.fab.com/listings/6c1ce1a7-51a5-4ed7-ba6c-de49dc25363c)|`riggy install ./animation_pack_basic_motions.unitypackage`|[Fab Standard License](https://www.fab.com/eula)|
|Emotes & Social|[Motifect](https://www.fab.com/sellers/Motifect/about)|None|30: gestures, dances, greetings, emotions|[link](https://www.fab.com/listings/9b07a055-d31d-41fc-96f6-c86f4aed7ae2)|`riggy install ./Animations/*.fbx`|[Fab Standard License](https://www.fab.com/eula)|
|Realistic Acting|[Mocap.in](https://www.fab.com/sellers/Mocap.in/about)|None|9: listening, sit idle, talking, talking angry|[link](https://www.fab.com/listings/b07dd992-3ef4-45d0-a6b8-47cddbaed25b)|`riggy install ./Animations/*.fbx`|[Fab Standard License](https://www.fab.com/eula)|

### 3. Start

Start Riggy using the entry from your start menu. To start it at login, tick "Start automatically › At login" in its tray menu.

### Done! 🎉

#### Try it out 👀

```bash
riggy say "Hello, my name is Riggy"
```

`--language German` (or `auto`) speaks other languages.

#### Integrate as MCP 🤖

E.g. for Claude Code:

```bash
claude mcp add --scope user riggy-mcp riggy-mcp
```

The agent gets the tool `speak(text, language)`, and its replies come out of Riggy's mouth. Claude Code also gets instructions on when and how to speak from `riggy-mcp` itself. Agents that ignore them, such as Zed's own agent, need one line in their `CLAUDE.md` or `AGENTS.md`:

```markdown
Use riggy-mcp as described in `riggy-mcp --help`.
```

To write your own instructions instead, switch off "Advanced settings › Default MCP instructions" in the tray.

#### Customize 🎛️

All you need is reachable through the tray:

- Switch TTS or Avatar on/off
- Select avatar
- Select TTS voice or tempo
- Select lip sync method
- Select size
- Click-through, or move, turn and zoom Riggy with the mouse
- Enable autostart at login or when an AI agent starts `riggy-mcp`
- Advanced: switch riggy-mcp's default instructions for the agent on/off, open files for configuration in your default editor
- Reset to defaults

[doc/usage.md](doc/usage.md) explains each entry, the lip sync methods and the settings files.

## Development 🛠️

```bash
nix develop        # or `direnv allow` once
cargo run          # the avatar in a normal window, with the defaults from the checkout
cargo test
```

The Rust toolchain comes from rustup (`rust-toolchain.toml`); the Nix shell adds Bevy's native libraries and the tools of the lip sync methods. The package holds three programs: the avatar `riggy`, the tray icon `riggy-tray` and the MCP server `riggy-mcp`.

- [doc/development.md](doc/development.md): live reloading, debug keys, screenshots and lip sync tuning
- [doc/interfaces.md](doc/interfaces.md): the speech and control sockets and the MCP server
- [doc/avatars.md](doc/avatars.md): mapping files for new avatars

## Tips 💡

- The speech server takes a few seconds to load its model after login; the tray's tooltip says "Speech starting…" until then.
- Switching speech off in the tray frees the GPU memory of the speech server.
- With click-through off, drag Riggy with the left mouse button to move it, with the right one to turn it, and zoom with the mouse wheel. Riggy keeps the turn and zoom for its next start.

## License 📄

Riggy's source is licensed under AGPL-3.0-or-later. The default package also links eSpeak NG (GPL-3.0-or-later) for the lip sync method "From the text":

| Package | Lip sync methods | License of the build |
|---|---|---|
| `github:Santuzius/riggy` | sound, Rhubarb, text | AGPL-3.0-or-later |
| `github:Santuzius/riggy#riggy-mit` | sound, Rhubarb | AGPL-3.0-or-later |
| `github:Santuzius/riggy#riggy-minimal` | sound | AGPL-3.0-or-later |

`src/lipsync/rhubarb_animation/` is a port of [Rhubarb Lip Sync](https://github.com/DanielSWolf/rhubarb-lip-sync)'s animation rules under their MIT license (`LICENSE` in that folder). Models are not part of Riggy and keep their own licenses.

Built with [Bevy](https://bevy.org), [Rhubarb Lip Sync](https://github.com/DanielSWolf/rhubarb-lip-sync), [eSpeak NG](https://github.com/espeak-ng/espeak-ng) and [qwentts.cpp](https://github.com/ServeurpersoCom/qwentts.cpp).
