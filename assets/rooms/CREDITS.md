# The rooms

`control_deck.toml` in this folder says where everything stands. The room itself is not in this repository: [build-room.sh](../../scripts/build-room.sh) makes them, see [doc/room.md](../../doc/room.md).

| Part | Source | Author |
|---|---|---|
| Walls, floor, ceiling, console, landing pad, crates | [Sci-fi Starter Kit](https://store.godotengine.org/asset/creepy-cat/scifi-starter-kit/) 1.0.0 | [Creepy Cat](https://www.creepycat.fr/) ©, used under the kit's own license |
| Chair | shape by Riggy ([furniture.py](../../scripts/room/furniture.py)), painted with a texture of the kit | Creepy Cat (texture) |
| Large displays | [Interactive display on](https://sketchfab.com/3d-models/interactive-display-on-10f6665ef8574146a4afeb30e6aefe8c) | [g33](https://sketchfab.com/g33), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Light, stars | Riggy | |

Changes to the kit: only the parts and textures the room uses, joined and without the sides nobody sees, textures reduced and compressed, light baked anew, the pictures on the console's monitors removed.

The display, [display.glb](display/display.glb), is the only part of the room in this repository and stays under CC BY 4.0. Its changes are listed in [CREDITS.md](display/CREDITS.md) beside it.

The finished room (`control_deck.pck`) is part of the program Riggy, but it is not under the AGPL. Apart from the display, its files may not be taken out, passed on or used in another project; whoever wants to use the kit gets it from its author.
