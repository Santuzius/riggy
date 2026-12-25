# Riggy

Bring your AI agent to life: Riggy is a small drone that lives on your desktop, reads your agent's replies aloud with a self-hosted voice and shows what the agent is doing.

> [!IMPORTANT]
> Riggy is being rebuilt with [Godot](https://godotengine.org), with a new main character, a room of its own and an AppImage for every distribution. The [plan](doc/plan.md) shows what is done. What works already can be tried out as a [pre-release](https://github.com/Santuzius/riggy/releases).

## Use the previous version

The version built with Bevy works and stays available under the tag [`bevy-final`](https://github.com/Santuzius/riggy/tree/bevy-final), whose README explains installation and use. With Nix:

```bash
nix profile add github:Santuzius/riggy/bevy-final
```

In a NixOS flake:

```nix
riggy.url = "github:Santuzius/riggy/bevy-final";
```

It gets no further updates.

## Development

Start with [doc/architecture.md](doc/architecture.md); [doc/README.md](doc/README.md) lists the other pages.

## License

- **Code:** © 2026 Alexander Menzel, [GNU AGPL 3 or later](LICENSE)
- **Avatar** (everything in `assets/avatars/riggy/`): [CC BY 4.0](LICENSE-AVATAR), made from the work of [three authors](assets/avatars/riggy/CREDITS.md)
- **Room** (only in the released program, not in this repository): made from the [Sci-fi Starter Kit by Creepy Cat](assets/rooms/CREDITS.md) ©, not under the AGPL
- **Display** in the room (`assets/rooms/display/`): [CC BY 4.0](LICENSE-AVATAR), made from the [work of g33](assets/rooms/display/CREDITS.md)
