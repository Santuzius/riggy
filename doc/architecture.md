# Architecture

Riggy consists of two programs. `riggy` is the core: it talks to the agents, speaks and sits in the tray. `riggy-view` is a Godot program that shows Riggy on the desktop or in a room. This page is binding: code that does not fit it is changed, not excepted. What is already built and what comes next is in the [plan](plan.md).

## Processes

```text
agents (Claude Code, Codex, …)
   │  riggy mcp, riggy mcp browser, riggy mcp search, riggy mcp library, riggy mcp agents: started by each agent, only pass lines on
   │  riggy.sock: messages of MCP
   ▼
riggy (core) ──┬── MCP servers, one for each connected agent
   │           ├── tray icon
   │           ├── speech server (child process)
   │           ├── SearXNG (child process), one for all agents and the user, only while someone searches
   │           ├── wireproxy (child process), one for each VPN of the user that is in use
   │           ├── browser for reading pages (child process, without a window), one for all agents, only while someone reads
   │           └── agent browser, which runs on without the core ── `riggy watch-browser`, which closes it
   │  riggy.sock: events out, requests in (JSON lines, versioned)
   ▼
riggy-view (Godot): desktop mascot | window with the room
```

- **The tools run in the core.** What an agent starts as its MCP server passes every line on to the core and back, and knows only as much of MCP as it needs to answer while no core runs (`inbound/src/mcp/relay.rs`). After a restart of Riggy it connects again with the next message, introduces the agent once more and tells it that the tools may have changed. So agents that run on get the tools and texts of an update, and settings count for all of them at once.
- **What agents share:** one browser reads pages for all of them, and a page that one has read is kept for the others too. In the agent browser each agent has tabs of its own (`infrastructure/src/web_pages/hands.rs`), and knows nothing of the others and of the user's.
- **Sleep concerns voice and view only.** Each Riggy can sleep independently. The core drops its speech from the shared queue and stops the server when every Riggy sleeps. The tools work while Riggy sleeps. Before it quits, it closes the tabs the agents have opened.
- **The core runs without a view.** Speech, tray and agent browser keep working while no view is open. At most one view runs at a time. The settings are part of the room; without the room they open in a window of their own, which is a second `riggy-view` and counts as no view.
- **A view can be closed or crash at any time.** Closing it frees its video memory. The core plays all sound itself and starts the view when at least one Riggy has a visible figure. It sends figure visibility separately from agent states and monitor content.
- **Child processes end with the program that started them**, even if it crashes. Only the agent browser runs on by itself. Other programs may use it as well, and it ends when no page has been open for five minutes.
- **The core decides, the view shows.** A view holds no state that would be missed after a restart. What the user does in it (a setting, a click on a monitor) goes to the core as a request and comes back as an event.

## Layers

Each layer is a crate of its own in `crates/`, so a use that is not listed here does not compile:

| Layer | Holds | May use |
|---|---|---|
| `domain` | types, state rules, port traits, the messages between the processes; no I/O | nothing |
| `services` | use cases: agent sessions, speech queue, pronunciation, settings, setup, monitor assignment, search, reading pages | `domain` |
| `infrastructure` | adapters behind the ports: speech server, search engines, web pages, sound, files, downloads, autostart, view process, browser | `domain` |
| `inbound` | what calls Riggy from outside: MCP servers, socket, tray, command line | `domain`, `services` |
| `view` | the Godot extension: windows, avatar, room, monitors, GUI | `domain`; its start-up module also `infrastructure` |
| `app` | start-up of the program `riggy` | all |

- Adapters are chosen only where a process starts: `app/src/main.rs` and `view/src/start.rs`. A test fails if any other file in `view` names an adapter. There are no further exceptions.
- Services know ports, never adapters, so their tests run with fakes.
- Godot nodes hold no rules. They show what the core reports and send requests.

A folder holds what belongs together; its `mod.rs` says what that is. The parts of the view:

| Part | Does |
|---|---|
| `start.rs` | chooses the adapters, among them the one behind `WindowManager`: hints, bringing a window to the front, free areas of the screens, screen lock; and behind `DesktopLight`, the colours around the mascot |
| `stage.rs` | root of the scene: listens to the core and passes its events on |
| `avatar/` | `AvatarRig`: mood, gaze, voice and colours of any avatar; behind it `drone.rs`, Riggy itself, `camera.rs`, how it focuses, `iris.rs`, how wide its pupil is, `lids.rs`, how far its eyelids can close, and `mood.rs`, what it does while its agent is at a state |
| `hologram/` | what Riggy projects and when; `pictures/` has one file per picture, `games/` one per game, `projection.rs` makes their meshes and light, `shares.rs` divides them among the projectors |
| `habitat.rs` | `Habitat`: what the mascot's window and the room have in common |
| `mascot/` | Riggy on the desktop: `windows.rs` its two windows, `flight.rs` and `passage.rs` its ways, `placement.rs` where it stands, `zoom.rs` how it changes its size |
| `room/` | the window with the room: `scene.rs` what the room brings with it, `camera.rs` what the user looks at, `figure.rs` a Riggy in it, `monitors/` glass, pictures and light of the monitors, `settings.rs` the settings as a picture to click and type into |
| `settings/` | the settings: `pages/` one file per page, `rows.rs` the controls they consist of, `desk.rs` what the user has changed and the core has to learn, `entries.rs` what AI agents have to be told, `window.rs` their window; their frame is in `godot/settings/`, their style in `godot/themes/` |
| `themes.rs` | light or dark colours of the bubble, the settings and the monitors; they are in `godot/themes/`, two files that differ only in colours (a test compares them). The glass of the monitors has its light colours in `godot/room.tscn` and `Shine` |
| `motion.rs` | movements that depend on what happens are calculated, all others are animations in `godot/avatars/riggy/riggy.tscn` |

And those of the adapters:

| Part | Does |
|---|---|
| `agent_browser/` | starts the agent browser, brings it to the front and opens pages in it; `choosing.rs` knows the browsers, the extensions and the user's choices, `window.rs` minimises and shows the window, `port.rs` talks to the browser over HTTP, `ending.rs` closes it when nobody needs it |
| `core_socket.rs` | the connection to the core |
| `desktop/` | colours and programs of the desktop, autostart, the old KWin script |
| `files/` | folders, settings and word list, skills and the rules section in the agents' files, the pack with the room |
| `processes/` | child processes that end with Riggy, the view, the choice of the graphics card, the commands with which agents take in MCP servers, the programs behind the browser tools, the programs that started this one, the wish of others that Riggy ends |
| `search_engines/` | `mod.rs` runs SearXNG and keeps its settings for searches already using it. A VPN search waits briefly for a process with the current proxy. `client.rs` asks it and `page.rs` opens it to the user's browser |
| `vpn.rs` | keeps wireproxy alive while a tool uses it. Its local SOCKS gate checks the user, limits concurrent connections and authenticates with wireproxy for the browser |
| `web_pages/` | `browser.rs` runs the browser that reads pages, `devtools.rs` talks to it or to the agent browser, `tab.rs` is one page in it, `loading.rs` makes the page show everything, `files.rs` reads PDF files and the Markdown of websites, `plugins.rs` knows how single websites want to be read ([plugins](plugins.md)). `scripts/` is the JavaScript that runs inside a page; in `scripts/libraries/` are Defuddle and Readability, which find the text |
| `sound/` | loudspeakers, tempo, voice effects (`effects.rs`, made of the parts in `filters.rs`), loudness, other programs made quieter (`others/`) |
| `download.rs` | files from the web, also those that were cut off |
| `packs.rs` | the parts that are updated apart from Riggy: SearXNG and the plugins, which Riggy signs, and the browser for reading, which comes from Google |
| `speech_server/` | `watch.rs` runs the server, `client.rs` asks it, `download.rs` gets the files that `model.rs` names |
| `window_manager/` | the view's windows on X11 or Xwayland: start without focus, hints, bringing them to the front, screens, the colours around the mascot |

The browser for reading uses a separate proxy setting for each page. In "Always", a near page gets a proxy with bypass rules for near destinations. If no VPN works, the proxy is an address that refuses everything. Refetches in `web_pages/files.rs` check the destination of every redirect. [Chromium proxy rules](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md)

The agent browser's `vpn.rs` gives Chromium a name-based PAC script and resolver rules that block direct DNS for the same names. The launch's names and shared loopback SOCKS port are kept with the browser's DevTools address so a new core can resume listening for that browser. For every SOCKS connection the gate checks the local user and chooses the file from the current settings using the requested name and the launch's list. The chosen tunnel stays open for the connection. When the VPN setting is "Always", only an explicit named read can use the agent browser. [Chromium proxy rules](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md)

## States

| State | Set by | Riggy |
|---|---|---|
| Idle | Riggy, 30 seconds after `done`, `question` or `plan`, or without an agent | floats, looks around; a small tick, question mark or sheet stays in the corner of its hologram |
| Speaking | Riggy, while sound plays | turns to the user; ring and ray follow the voice |
| `working` | agent | "thinking" movements, a slideshow of code, diagrams and networks as hologram |
| `waiting` | agent | shows a clock, then is idle with a small clock, then plays with itself |
| `question` | agent | turns to the user and waits |
| `plan` | agent | as with `question` |
| `done` | agent | short nod, then as idle |

## Gaps left open on purpose

Each gap is a trait or a manifest without unused code behind it:

| Gap | Now | Later |
|---|---|---|
| `AvatarRig` (mood, voice, holding still, colours; no drone terms) | drone | humanoids |
| Agent sessions with an ID and a name | the core sends one state per program; on the desktop each agent program has its own Riggy, in the room two programs have figures and the third can use a console monitor | one Riggy per session, with role, avatar and monitor |
| `AgentEvents` | `speak` and `show_page` of the MCP servers, and what `riggy-agents` tells | ACP proxy, hooks |
| Environment manifest (cameras, monitors, spots, lights): the [names of the nodes](room.md#what-every-room-has) of a scene | control deck | neon room, more rooms |
| `ScreenSource` (picture out, input in) | not built | any program on a monitor |
| `CoreLink` | socket | same process on Android |

## Where things go

| Task | Place |
|---|---|
| A new state of Riggy | rule in `domain`, movement and monitor content in Godot files, instruction for the agents in the MCP server |
| A new setting | type and default in `domain` (the file follows by itself), a row on a page in `view/src/settings/pages/`; the tray only gets it if it is needed daily |
| A new way for agents to reach Riggy | adapter in `inbound` behind `AgentEvents` |
| Another speech server or browser | adapter in `infrastructure` behind the existing port |
| How something looks or moves | Godot scene, shader or animation, not Rust. Exceptions depend on what happens or on chance: where Riggy looks and how far, its wings, the light of its voice (`view/src/avatar/drone.rs`) |
| Another hologram | a file in `view/src/hologram/pictures/` with a function that returns glowing strokes; when it is shown is decided in `hologram/mod.rs`. It has to stay inside the glass dome (`DOME` in `pictures/mod.rs`), which a test checks |
| Another game for Riggy | a file in `view/src/hologram/games/` with a type that implements `Game`, and an entry in `Kind` |

## Findings

Tried out on Plasma 6.8 (KWin 6.8.4, drawing with an Intel chip) with a second NVIDIA card, Godot 4.7.2 and godot-rust 0.5.6. The code that builds on a finding follows it.

### Mascot window

The desktop instances share `godot/mascot.tscn` in one view process. Each further mascot, of Codex and of OpenCode, has a window with its own 3D world from Godot, so that lights and cameras are separate while the model and textures come from the same scene. The stage routes the agent's state and bubble by program and attaches the voice and loudness to the mascot that starts speaking. If that mascot leaves, the remaining speech does not animate the other one.
- **Transparency** works in X11 mode through Xwayland on both chips. The mascot runs on the power-saving chip by default, on which the core starts it with `VK_DRIVER_FILES`: the picture is the same, and the NVIDIA card's memory stays free for the voice (there the mascot takes 281 MiB).
- **Nothing is cut off:** the window is square, and the camera stands as far away as a sphere around the whole space Riggy moves in needs. The size of the window only changes the scale. In 20,000 random poses Riggy filled at most 92 % of the way to the edge.
- **No focus at start:** Godot shows its window before any scene runs, and KWin then gives it the keyboard focus. The extension therefore starts at the level `Servers`, before the window exists, waits for the window's `CreateNotify` in a thread and sets `_NET_WM_USER_TIME` to 0. Godot's own `no_focus` is no alternative: it takes the window out of the window manager's hands.
- **End of the process:** Godot unloads the extension shortly before it ends, while the threads that watch the desktop still run. The library is therefore linked with `-z nodelete` and stays in memory until the end. In return, the editor cannot reload it: after a build it has to be started again.
- **No flicker while moving:** Godot renews its swapchain whenever it hears of a new place or size of its window, and meanwhile the window is empty for up to 100 ms. Only a new size needs that, so the X server tells Godot about its window only while a new size is on its way (`view/src/mascot/moves.rs`, with `XSelectInput` on Godot's own connection). Before, Riggy was missing in 22 of 540 pictures taken while it was dragged over short ways, now in none. The X server also empties a window that gets a new size; with the attribute `bit_gravity` set to the centre it keeps the old picture until the new one is there.
- **Hovering and flying:** the view tells the avatar how it crosses the screen (`Travel` in `view/src/avatar/mod.rs`). Hovering, it keeps looking at the user and moves sideways: while the mouse drags it. Flying, it first turns to where it goes and then moves forward: when it comes or leaves. Arriving, it turns to the user while it brakes.
- **Coming and going:** when the view is switched off, Riggy's hologram first becomes the ring; then it flies out through the closest side of the desktop, left or right, and the view then quits by itself; the core ends it only after ten seconds. Shown again before that, Riggy turns back. When the view starts, Riggy flies in from that side to its place. A few empty pixels of the window always stay on the screen, since desktops hardly draw windows that are outside.
- **Main hologram:** the ring, the ring that turns while something loads, and every picture consist of the same strokes. They lie on the glass dome in front of the camera, drawn so that the user in front of Riggy sees them flat and with right angles; from the side they bend with the glass. The graphics card does this for every corner (`dome.gdshaderinc`), so the picture itself only changes when something else is shown. The light is as orange as chosen and lets the dark camera shine through, which makes it clear enough on a white desktop too.
- **Projectors:** three of them sit in the ring of the camera, and each draws what lies in the third of the circle around it. The thirds turn with the ring while the picture stands still, so the projectors hand its pieces over to each other. `view/src/hologram/shares.rs` calculates once per picture who draws which piece at which focus; the shader fades between them.
- **Camera:** one number, the focus, moves everything: the ring turns by a quarter, slanted slots in its sleeve push the barrel in or out, and the circle gets smaller the further Riggy looks. It is all the way in for Riggy's own pictures 13 cm away, in the middle for the user, and all the way out for 5 m (`view/src/avatar/camera.rs`). The slots in `riggy.blend` are cut for exactly this way.
- **Iris:** nine blades that `main_lens.gdshader` draws, open as wide as a human pupil would be. The light sets the size: the theme of the desktop, the colours around the mascot if "Light from the desktop" is on, or the lamps of the room (`Habitat::brightness`). It narrows faster than it widens, is a bit wider for what is far away, and widens for a moment at a new question, plan or result (`view/src/avatar/iris.rs`). `main_lens.png` shows it half open for Blender. The same light makes the main hologram brighter, up to twice as bright in front of a white screen (`BRIGHTER` in `drone.rs`).
- **Eyelids:** they are half closed in all moods, as wide open eyes seem to stare. They keep their animations, and `view/src/avatar/lids.rs` only stops them before they cover what is shown. For that it looks once at the mesh of each eyelid from the front. Looking 10° from above costs the upper one 3.5° of its way.
- **Mouse:** while Riggy is dragged or turned, the view asks the X server for the place of the mouse and its buttons in every picture. The distances in Godot's mouse events depend on the window under the mouse and on where Godot saw it last, and the window manager can swallow the release of a button.
- **No flicker while resizing:** KWin and Xwayland apply a new size and the new picture at different moments, so a single window shows wrong or empty pictures for up to 50 ms, whatever the order. A second window as large as the screen therefore takes over while the wheel turns (`view/src/mascot/zoom.rs`): it shows Riggy at the same place, and each window is changed only while the other one is seen. It has Godot's flag `unfocusable`, which opens it past the window manager: no animation, no entry in the taskbar. In 437 pictures taken during a zoom, Riggy's centre stayed on the same pixel.
- **Hints:** `_NET_WM_STATE` messages for above, skip taskbar, skip pager and `_KDE_NET_WM_STATE_SKIP_SWITCHER` work once the window has appeared. Active full-screen windows stay above Riggy.
- **All virtual desktops:** KWin has ignored `_NET_WM_DESKTOP` since 6.7. The view sets `onAllDesktops` with a one-line script that it hands to KWin over D-Bus and unloads right away. KWin wants to read scripts from a file, so it lies in Riggy's folder in `$XDG_RUNTIME_DIR` for half a second; nothing is installed (`infrastructure/src/window_manager/scripts.rs`). Scripts are run with `start` of `/Scripting`, not by their number: KWin numbers them by how many are loaded, so two can get the same one after another has been unloaded. Other window managers get the standard hint.
- **Position:** the window moves freely across screens, but KWin pushes it back when a program places it partly outside. The place is kept per screen as the distance from the bottom right corner of its free area, so Riggy follows a panel that appears or goes. Plasma tells this area per screen (`availableScreenRect` of its `StrutManager`); `_NET_WORKAREA` covers all screens at once and is used elsewhere.
- **Clicks:** the mouse passthrough flag lets clicks through to Wayland windows too. For "only Riggy takes clicks", the outline comes from the picture's transparency (`BitMap`, about 3 ms) twice a second and goes to `window_set_mouse_passthrough`. The left button hands the window to the window manager, which moves it.
- **Text bubble:** it has a window of its own (`godot/bubble.tscn`, `view/src/mascot/bubble.rs`) with the same hints as Riggy's, which lets clicks through. While click-through is off, it has a cross to close it, and only that takes clicks. The size of the window depends only on that of the letters, and the panel in it fits the text, so nothing flickers. While nothing is said it stays open but is not drawn. It stays as long as the pointer is on it, which KWin tells in the same way as for looking at the pointer. The label with an agent's task is in the same window, since both are never seen at once. It comes as `note` beside the agent's message, which stays as it is. The emojis come from a font of the system.
- **Light from the desktop:** a transparent window never learns what lies behind it, and the portal for sharing the screen asks the user and shows a symbol all the time. KWin's `CaptureArea` does neither. From version 5 of its interface on (tried with KWin 6.8.4) it leaves out the windows of the process that asks, so Riggy does not shine on itself. The view asks for the surroundings of the mascot four times a second, takes the average colour on each side and forgets the picture (`infrastructure/src/window_manager/light.rs`). KWin and the view each need 1 to 2 % of a processor core more for it, and the four extra lights raise the mascot's share of an Intel chip from 32 to 38 %. Older versions of KWin refuse programs they do not know; the settings then do not offer it.
- **Even flight:** a thread of its own moves the window about 140 times a second (`view/src/mascot/carrier.rs`), and the pictures only tell it where the mouse is. When the window moved with each new picture, a Riggy of 585 pixels jerked on an Intel chip, which managed only 14 of them a second. Now it flies evenly at 1000 pixels too.
- **Lights:** the three lamps are spots with simple shadows (`godot/avatars/lights.tscn`). The desktop and the preview in the settings share them, the light from the sides and the stronger light on a light ground (`view/src/avatar/studio.rs`). Lights with an area looked much the same but took 26 of the 29 ms that a picture of 585 pixels needed on an Intel chip; now the whole picture takes 8 ms, and an idle Riggy 15 % of the chip instead of 46 %. The room uses the same three. Its four side lamps (`godot/rooms/side_lights.tscn`) keep their area: points would save the NVIDIA card another 29 % close to Riggy, but its dark lids and metal would reflect less of the bright room.
- **Looking at the mouse pointer:** the X server does not notice the pointer over Wayland windows, so KWin tells its place, through a script that runs there while Riggy is seen and stays where it is, for the area around Riggy and its bubble (`infrastructure/src/window_manager/pointer.rs`). It calls the view over D-Bus, at most 20 times a second and only while the pointer is in that area. Riggy looks at it if it is closer to its middle than `pointer_distance`, usually three quarters of its width, and not on the bubble. The view unloads it when Riggy moves or leaves, and while the option is off and there is no bubble. After a crash the script notices that nobody answers and unloads itself. With a mouse that reports 450 places a second it costs KWin 1 % of a processor core. `view/src/mascot/attention.rs` decides whether the pointer is interesting: not any more once it has rested for 4 seconds, and in the outer half of the distance ever less, so that Riggy does not start when the pointer appears. How fast it follows depends on `pointer_speed`, not on `movement`. `Drone::follows` lets everything else go first. The angle counts as the user sees it, however they have turned Riggy.
- **Load:** at 20 pictures per second while Riggy floats, the mascot takes about 5 % of one processor core and 335 MB of memory. While the screen is locked it draws nothing, looks around only twice a second and takes about 1 %. Godot's own sound output is off (`Dummy` driver), since the core plays all sound.

### Materials and hologram
- Paint masks carry data in their transparent areas: import them with `process/fix_alpha_border` off, or their colours are overwritten.
- `HDR 2D` on, AgX tone mapping and the three lamps come close to Blender's picture.
- Hologram light uses `blend_premul_alpha` with `ALPHA = 1 - exp(-cover * brightness)`. The larger the cover, the less shines through; with 0 (purely additive) light vanishes on white.
- A shader can have 16 values per instance at most, so the hologram includes only `holo.gdshaderinc` instead of the whole `look.gdshaderinc`.
- At the edge of a triangle, values can lie a little beyond those of its corners. A power of a negative number is then no number, and the glow of the room spreads it over the picture: clamp first.
- Godot leaves out faces seen from behind, Blender shows them. The bowl behind the camera is seen from its inside, so its faces point inwards.

### Virtual screen
Not used for the agent browser, which is a normal window. Kept for showing any program on a monitor.

- `Xvnc` with a small window manager shows the real Vivaldi at 1600x900 with 54 to 60 pictures per second while scrolling and under 10 ms from key press to picture, read by `vnc-rs` as raw pixels over a private socket.
- It needs TigerVNC built with `--enable-dri3` (nixpkgs switches it off) and `-rendernode` on the Intel chip. Without it websites get no WebGL, and the browser needs more than twice the processor time.
- Agent tools and Cloudflare's check work as on the desktop, with an unchanged profile and DevTools port.
- `vnc-rs` passes only Latin-1 text through the clipboard; other characters need a way of their own.

### Video memory and load
Measured on a Quadro T1000 (4 GB) and an Intel UHD Graphics (CML GT2):

| Part | NVIDIA | Intel |
|---|---|---|
| Voice Q8, the model used so far | 1681 MiB, 2.2 times as fast as speech | not measured |
| Voice Q4 | 1312 MiB, 2.6 times as fast as speech | too slow (0.2 to 0.3 times) |
| Mascot, 500x500 | 281 MiB | same picture, no NVIDIA memory |
| Neon room as bought, Full HD, textures at most 2K | 558 MiB, 60 pictures per second | 20 pictures per second |
| Control deck, 1280x720, nobody working | 783 MiB, 39 % load at 585 MHz, 5 % of one processor core | not measured |

- Voice and room fit side by side, so the room needs slimming for its pack size and for the load, not for memory. The room runs on the NVIDIA card, the mascot on the Intel chip.
- The speech server's `Vulkan0` is the first chip its driver list offers, here the Intel one. The core starts it with the driver of the chosen card only (`VK_DRIVER_FILES`).
- **Q4 needs `GGML_VK_DISABLE_INTEGER_DOT_PRODUCT=1` on this NVIDIA card.** Without it the model never finds the end of a sentence and speaks for 164 seconds. With it, none of 18 test sentences ran on, as with Q8.
- By ear, Q4 is fine for a smaller model. Q8 stays the default, Q4 is the choice for cards with little memory.

### Tempo
`signalsmith-stretch` changes the tempo inside the core, piece by piece: 9 seconds of speech take 37 ms, with a delay of 108 ms, the same loudness as with ffmpeg and no shift. By ear neither stood out against the other. Building it needs `libclang` (in Nix `rustPlatform.bindgenHook`).

### Voice effects
The effects change the voice inside the core after the tempo, sample by sample, so they delay nothing: 6.5 seconds of speech take about 30 ms.

- **Loudness:** with one fixed gain an effect would be up to 7 dB louder or quieter depending on the voice. `Level` therefore compares the plain and the changed voice while they are spoken. The effects are 2 to 5 dB louder than the plain voice for all nine voices, because at equal measured loudness they were heard as quieter.
- **Strength:** from 25 to 150 %. It weakens or strengthens the parts of an effect (width of the band, distortion, echoes) instead of mixing the plain voice in, because the filters shift the pitches in time and some would cancel each other out. The noise does not depend on it.
- **Noise:** radios hiss evenly. The intercom has the grain of an 8-bit recording, by default about 33 dB below the voice. Tinny and hologram have none.
- **Movement:** Riggy moves with the plain voice, so an effect changes nothing about it.

### Other programs while Riggy speaks
Every stream in PipeWire has a second volume, `softVolumes`, which works in place of the usual one. The volume settings of the desktop do not show it, and WirePlumber does not save it. Riggy sets it for all streams that programs play, also for those that start meanwhile (`infrastructure/src/sound/others/`).

- **Strength:** counts like the volume people see, whose cube is the real factor. 40 % makes a sound 13 dB quieter.
- **Left alone:** Riggy's own stream, and those of filters and virtual outputs, which Riggy's voice may go through.
- **Calls:** also left alone, unless the user wants them quieter (`dim_calls`). Hardly any program marks its call with `media.role`, so one that has used the microphone since Riggy began to speak counts, with everything it plays: in a browser also the music in another tab. Its connections belong together by process number and file, since browsers have one for the microphone and others for what they play. Recording what the computer plays, as volume meters do, does not count.
- **When:** down within a fifth of a second as soon as a text is about to be spoken, up again within half a second after the last one. While another text waits, it stays quiet.
- **Changed by the user meanwhile:** a new volume or mute ends the second volume, so Riggy sets it anew from the new one.
- **No leftovers:** a program of its own, `riggy dim`, does it and runs only while it is needed. It brings everything back when its input closes, so also after `kill -9` of the core. `pw-cli` forgets its last commands if it is told to quit at once, so the helper gives it 100 ms.
- **PulseAudio** without PipeWire has no second volume; the settings then do not offer it unless the tools of PipeWire are installed.

### AppImage
Tried with Godot's export, the Rust extension, the speech server and a small stand-in for the core, built in an Ubuntu 22.04 container (glibc 2.35): 66 MB with the avatar.

- **Runs** in Ubuntu 22.04 and 24.04, Debian 12 and Fedora 42 with only a graphics driver and `libX11` installed, and on NixOS through `appimage-run`. The view shows Riggy and the speech server speaks at the same time.
- **Libraries:** `AppRun` offers its own copy only where the system has none: `libvulkan`, `libgomp`, `libxkbcommon`, `libXcursor`, `libXext`, `libXfixes`, `libXi`, `libXinerama`, `libXrandr`, `libXrender`. The keyboard tables in `/usr/share/X11/xkb` must come from the system.
- **Godot:** `--export-pack` writes only the pack. The official Linux template (needs glibc 2.28) becomes the program `riggy-view`; the pack of the same name and the extension's `.so` lie next to it.
- **Speech server:** built with `GGML_BACKEND_DL`, it finds its parts next to itself. Ubuntu 22.04 has no `glslc`; it comes from LunarG's package source, as in the server's own Dockerfile.
- **No leftovers:** children started with `PR_SET_PDEATHSIG` end with the core even after `kill -9`, and the AppImage's mount disappears.
- **First sentence:** the graphics driver compiles the speech server's programs once, on the T1000 for 14 seconds; from the second start on, speech is as fast as usual. The setup therefore says one silent sentence, and so does the core after an update of Riggy or of the driver.
- **Testing in containers** on a computer that starts AppImages through `binfmt_misc`: blank the three marker bytes at offset 8 in the test copy, or the kernel looks for its handler inside the container.
