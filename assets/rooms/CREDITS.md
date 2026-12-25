# The rooms

`control_deck.toml` in this folder says where everything stands. The files of the room itself are not in this repository: [build-room.sh](../../scripts/build-room.sh) makes them, see [doc/room.md](../../doc/room.md).

| Part | Source | Author |
|---|---|---|
| Walls, floor, ceiling, console, landing pad, crates | [Sci-fi Starter Kit](https://store.godotengine.org/asset/creepy-cat/scifi-starter-kit/) 1.0.0 | [Creepy Cat](https://www.creepycat.fr/) ©, used under the kit's own license |
| Chair | shape by Riggy ([furniture.py](../../scripts/room/furniture.py)), painted with a texture of the kit | Creepy Cat (texture) |
| Large screen, light, stars | Riggy | |

Changes to the kit: only the parts and textures the room uses, joined and without the sides nobody sees, textures reduced and compressed, light baked anew, the pictures on the console's monitors removed.

The finished room (`control_deck.pck`) is part of the program Riggy, but it is not under the AGPL. Its files may not be taken out, passed on or used in another project; whoever wants to use the kit gets it from its author.
