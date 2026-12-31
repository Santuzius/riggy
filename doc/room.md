# The room

Riggy's room is built by a script from a [layout](../assets/rooms/control_deck.toml) and the [Sci-fi Starter Kit](https://store.godotengine.org/asset/creepy-cat/scifi-starter-kit/) by Creepy Cat. The kit's license allows its use in a finished program but not passing on its files, so neither the kit nor anything made from it is in this repository. The large displays come from another model whose license allows it ([credits](../assets/rooms/display/CREDITS.md)). Every developer builds the same room with one command.

## Build it
```bash
scripts/build-room.sh            # the finished room
scripts/build-room.sh --draft    # small and noisy light, for trying out a layout
```

Nix provides Blender, Godot and the denoiser (`nix develop .#room`). The script

1. downloads the kit (229 MB, no login needed), checks its SHA-256 and unpacks it into `assets/private/`, which git ignores; a copy that is already there is used again,
2. puts the pieces of the layout together, removes what nobody can see and bakes the light with Blender,
3. lets Godot compress everything into one pack.

| Result | Used by |
|---|---|
| `assets/private/rooms/control_deck.pck`, about 160 MB | `scripts/build-appimage.sh`, which puts it next to the programs as `rooms/control_deck.pck` |
| `assets/private/drafts/control_deck.pck` | you, with `RIGGY_ROOM` |

To see it in a core you have built yourself: `RIGGY_ROOM=$PWD/assets/private/rooms/control_deck.pck RIGGY_VIEW=scripts/riggy-view target/debug/riggy`, then choose the room in the tray. Without a room the tray does not offer one, and everything else stays the same.

The light is kept in `assets/private/build/control_deck/light.npz` and baked again only when pieces, lamps or its quality change. Cameras, spots, ambient light and materials take seconds.

`--gpu` bakes on an NVIDIA card, in about 8 minutes on a Quadro T1000. Blender has to find the driver (on NixOS `LD_LIBRARY_PATH=/run/opengl-driver/lib`), and compiles its program for the card at the first run, for which it needs `nvcc` in `PATH`. If `nvcc` misses headers, name their folders in `NVCC_PREPEND_FLAGS`.

## Change the layout
`assets/rooms/control_deck.toml` is in metres: x to the right, y away from the viewer, z up.

| Entry | Meaning |
|---|---|
| `monitors` | the order in which Riggy uses the monitors for agents; those without a picture are switched off |
| `settings` | the monitor for the settings; always on, with a gear wheel |
| `[[pieces]]` | a piece of the kit by its file name, or `Chair`; the kit's walls look to the left (`turn = 0`) and lie on a grid of 2 m. `screens` names the monitors of a console from left to right |
| `[[screens]]` | a large display; `size` is the size of its picture. In another format only the straight parts of its frame get longer |
| `[[lamps]]` | lit rectangles where the kit has lamps. The room is baked with them. What reaches Riggy of their light is measured at its spots |
| `ambient` | the even light on Riggy, for the same look as on the desktop; too dark, and Godot also hides the reflections on Riggy |
| `riggy_light` | how strong the three lights are that Riggy brings along: 1 is as on a dark desktop, 2.5 as on a light one |
| `room_light` | how much of the light of the room reaches Riggy from the sides; 1 is all of it |
| `[[cameras]]` | the views `wide` for windows from 16:9 on and `tall` up to 9:16; the formats between them get something between both |
| `[[spots]]` | where Riggy floats: `home`, and `home_tall` in a tall window; `second` and `second_tall` hold the Riggy of a second agent |

What the kit lacks is made in `scripts/room/furniture.py`, painted with the kit's own textures. `scripts/room/display.py` fits the display to its picture.

## What every room has
The view knows a room only by the names of its nodes, so any Godot scene with them is a room; [test_room.tscn](../godot/rooms/test_room.tscn) is the smallest one, and `RIGGY_ROOM=res://rooms/test_room.tscn` shows it.

| Node | Content |
|---|---|
| `Cameras/wide`, `Cameras/tall` | `Camera3D`; without `tall` every window uses `wide` |
| `Monitors/*` | a `MeshInstance3D` with a `QuadMesh` each, in the order in which they are used: home, second, then the console monitor for a third program. Riggy gives them their glass, picture and light. |
| `Settings/*` | one more of these for the settings; a room may do without |
| `Spots/home`, `Spots/home_tall` | `Marker3D` where Riggy floats; `home_tall` is optional. The metadata `light` holds six colours: the light of the room there from +x, -x, +y, -y, +z and -z; without it, only its own lights shine on Riggy |
| `Spots/second`, `Spots/second_tall` | Optional `Marker3D` spots for a second Riggy. The figure uses `second` in all window formats when there is no `second_tall`. |
| `Light` | `LightmapGI`, if the light is baked |

The room's own node may have the metadata `riggy_light`: how strong Riggy's lights are in it; 1, as on a dark desktop, without it.

A pack `<name>.pck` holds its scene as `res://rooms/<name>/room.tscn`.

## How the light works
- **Baked:** Blender follows the light from four directions for each spot of the room. From these the script makes the pictures of a directional lightmap (`LightmapGIData`), so the relief of the walls is lit correctly. Godot's own baking cannot be started by a script.
- **Metal** shows only reflections, and baked light has none. The room's metal is therefore half as metallic as in the kit.
- **The kit's lamps stay dark in Godot's Mobile renderer** as they come, because their materials give a brightness in physical units, which the project does not use. The script writes materials of its own.
- **Lightmap without a size:** Godot drops it as soon as the origin of the room is out of sight, so the view exempts it from this check (`instance_set_ignore_culling`).
- **On Riggy**, whom baked light does not reach: the three lights it has on the desktop (`godot/avatars/lights.tscn`), in the strength the room wants (`riggy_light`), the even light `ambient`, and the light of the room from four sides (`godot/rooms/side_lights.tscn`). For that, Blender measures on tiny white cubes how much light reaches each spot, and from where (`probed` in `scripts/room/light.py`); games call such places light probes. The lights go with Riggy, stay where they are for the user and shine on nothing else. Each figure has its own layer for this lighting and its shadows. The second set of lights exists while the second figure is in the room. They are brighter than on the desktop because the picture of the room is darkened (`view/src/room/figure.rs`). Godot hides reflections where the even light is dark, so without it Riggy looks as if it stood under a spotlight in front of a photo.
- **Live:** Riggy's lights and hologram, the blinking lamps of the console and the monitors. A monitor casts as much light, and in the same colour, as its picture has on average.
