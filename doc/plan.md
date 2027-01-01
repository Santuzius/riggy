## Context

Riggy today is a Bevy program built around humanoid avatars. Its window cuts the figure off when zooming, and its place on the desktop depends on a KWin script. The new main avatar, the drone "Riggy", exists only as a Blender model. The rebuild moves Riggy to Godot, puts the drone and its room at the centre, and sets up a strict architecture that the later features (several agents, roles, more rooms) can build on. The result is one AppImage; the voice model and the browser are set up at the first start.

Since 2026-12-31 the aim is wider. Riggy is first of all a collection of features for AI agents ("QoX": quality of life, information and experience), set up and controlled in one place and fit for almost every agent. The mascot and the window are features like the others; the user chooses them in the setup.

Tick a box when its step is committed. A decision that changes is updated here and in `doc/architecture.md`.

## Decisions

| Topic                | Decision                                                                                                                                                                                                                                                                     | Reason                                                                                                                                                                                                                                                                                                                       |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Purpose              | First of all features for AI agents. Voice, mascot and window are features like search, browser and skills, and the user chooses each of them in the setup.                                                                                                                  | One place to set up and control everything, and nobody gets something they have not chosen.                                                                                                                                                                                                                                  |
| Connection to agents | MCP servers only, for skills too. What only single programs offer (hooks, ACP) stays in the late game.                                                                                                                                                                       | Almost every agent understands them, so everything works the same way in all of them.                                                                                                                                                                                                                                        |
| Engine               | Godot 4.7, Mobile renderer                                                                                                                                                                                                                                                   | The room does not need what it lacks (real-time global light, volumetric fog, screen-space effects), because its light is baked. "HDR 2D" must be on: the default colour format has [2 bits for transparency](https://docs.godotengine.org/en/4.7/tutorials/rendering/renderers.html), which gives the hologram hard edges.  |
| Language             | Rust through godot-rust 0.5, no GDScript; scenes, animations and shaders stay Godot files                                                                                                                                                                                    | It [supports Godot 4.7](https://github.com/godot-rust/gdext/blob/master/Changelog.md). Disadvantages: see below.                                                                                                                                                                                                             |
| Processes            | `riggy` (core: tray, agents, speech) and `riggy-view` (Godot), one view at a time                                                                                                                                                                                            | Godot has [no tray icon on Linux](https://docs.godotengine.org/en/4.7/tutorials/ui/creating_applications.html) and cannot hide its main window. A closed view frees video memory, and a crash in it does not stop the speech.                                                                                                |
| Mascot window        | X11 mode (Xwayland) with standard window hints, no installed KWin script                                                                                                                                                                                                     | In Wayland mode Godot has no click-through, no "keep above" and no positioning ([DisplayServer](https://docs.godotengine.org/en/4.7/classes/class_displayserver.html)).                                                                                                                                                      |
| Settings GUI         | Godot's own controls                                                                                                                                                                                                                                                         | They can be shown and clicked on a monitor in the room. Iced draws into its own window; no bridge to Godot was found.                                                                                                                                                                                                        |
| Agent browser        | A normal, minimised window of a Chromium-based browser with a profile of its own, brought to the front only when the user is needed. No hidden screen, no browser in the room.                                                                                               | Agents need it rarely and are done within seconds, so there is little to watch. A normal window keeps clipboard, file dragging and sign-ins as the user knows them. Vivaldi's [licence](https://vivaldi.com/privacy/vivaldi-end-user-license-agreement/) forbids distributing it, so the settings only link to its download. |
| Tools for agents     | One small MCP server per job, all from the same AppImage: `riggy` (speech and state), `riggy-search`, `riggy-browser` (reading pages, using the browser, showing a page), `riggy-library` (skills) and `riggy-desktop` (virtual desktop). Each has a switch in the settings. | If the program behind one fails, the others keep working, and whoever only wants the voice needs none of the others. Claude Code takes [4,096 characters](https://code.claude.com/docs/en/mcp) of instructions from each server, too few for all of them together.                                                           |
| Where the tools run  | In the core, once for all agents; the program that an agent starts only passes lines on                                                                                                                                                                                      | One search engine, one reader, one browser and one pause per domain for all agents. After an update of Riggy the agents go on with the new one.                                                                                                                                                                              |
| Several agents       | From step 13 on a Riggy for each agent program, with its own colour, voice, monitor and tray icon; one core, one speech server and one set of tools for all                                                                                                                  | The user sees and hears at once which agent it is. Texts are spoken one after the other, so two never talk at the same time.                                                                                                                                                                                                 |
| Reading pages        | In Rust inside Riggy, with an invisible browser. Single websites get plugins.                                                                                                                                                                                                | It is built anew anyway, and queue, browser and kept pages are then in one place, without Python and Node.js for it.                                                                                                                                                                                                         |
| Search engine        | SearXNG, shipped with Riggy, without Docker, with updates of its own                                                                                                                                                                                                         | It asks many search engines without an account, and its licence is the same as Riggy's (AGPL 3).                                                                                                                                                                                                                             |
| Voice model          | Downloaded or connected in the setup routine                                                                                                                                                                                                                                 | 1.26 GB, rarely changes; updates of the AppImage stay small.                                                                                                                                                                                                                                                                 |
| Numbers and words    | [text-processing-rs](https://github.com/FluidInference/text-processing-rs) (NVIDIA's rules for German and English) plus an own word list                                                                                                                                     | Maintained, Apache-2.0, accepts custom rules.                                                                                                                                                                                                                                                                                |
| Assets               | Avatar in this repository, room only local and in a pack of its own                                                                                                                                                                                                          | The avatar's parts are CC BY 4.0, which [forbids technical locks](https://creativecommons.org/licenses/by/4.0/legalcode.txt), so its pack is never encrypted. The licences of both rooms (sci-fi room first, neon room later) allow use in a program but not passing on the raw files.                                       |

**Disadvantages of godot-rust** (none of them blocks us):

- Before version 1.0: updates now and then need small code changes; there are migration guides.
- Android support is experimental. This only matters for the late game.
- Every change in Rust is compiled first. Everything visual therefore lives in Godot files that the editor shows at once.
- Godot may only be called from its main thread. Sockets, sound and downloads run in threads of their own and send messages.
- Licence MPL-2.0: only changes to godot-rust itself would have to be published under it; it is compatible with the AGPL 3 of Riggy.

## Architecture

Becomes `doc/architecture.md` in step 1.

```text
agents (Claude Code, Codex, …)
   │  MCP servers of each agent: riggy, riggy-search, riggy-browser, riggy-library, riggy-desktop
   ▼
riggy (core) ──┬── tray icon
   │           ├── speech server (child process)
   │           ├── search engine (child process)
   │           ├── invisible browser for reading pages (child process)
   │           ├── agent browser (child process)
   │           └── virtual desktops (child processes)
   │  riggy.sock: events out, requests in (JSON lines, versioned)
   ▼
riggy-view (Godot), if wanted: desktop mascot | window
```

Each layer is a crate of its own in `crates/`, so a use that is not listed here does not compile:

| Layer | Holds | May use |
|---|---|---|
| `domain` | types, state rules, port traits, the messages between the processes; no I/O | nothing |
| `services` | use cases: agent sessions, speech queue, pronunciation, settings, setup, monitor assignment, pauses per domain, sets of skills | `domain` |
| `infrastructure` | adapters behind the ports: speech server, sound, files, downloads, autostart, view process, browser, search engine, reader, virtual desktop | `domain` |
| `inbound` | what calls Riggy from outside: MCP servers, socket, tray, command line | `domain`, `services` |
| `view` | the Godot extension: windows, avatar, room, monitors, GUI | `domain`; its start-up module also `infrastructure` |
| `app` | start-up of the program `riggy` | all |

- Adapters are chosen only where a process starts: `app/src/main.rs` and `view/src/start.rs`. A test fails if any other file in `view` names an adapter. There are no further exceptions.
- Services know ports, never adapters, so their tests run with fakes.
- Godot nodes hold no rules. They show what the core reports and send requests.

Gaps left open on purpose, each a trait or manifest without unused code behind it:

| Gap | Now | Later |
|---|---|---|
| `AvatarRig` (mood, gaze, voice, colours; no drone terms) | drone | humanoids |
| Agent sessions with ID, name, role, avatar and monitor | one Riggy shows the latest session | one Riggy per agent program (step 13), later one per session |
| `AgentEvents` | `speak` tool of the MCP server | ACP proxy, hooks |
| Environment manifest (cameras, monitors, spots, lights) | sci-fi room | neon room, more rooms |
| `ScreenSource` (picture out, input in) | not built | any program on a monitor |
| `CoreLink` | socket | same process on Android |

## Steps

Steps 12 to 17 come next, before further points of step 11, and all of them before version 1.0 (agreed on 2026-12-31). *(suggestion)* marks an idea of Claude that the user has not agreed to yet.

1. [x] **Archive the Bevy version, clean start on `main`**
	1. [x] Branch `archive/bevy` from `main`: commit the uncommitted changes (6 files) there and tag it `bevy-final`.
	2. [x] Keep the side work too: `animation-adaptation`, `backup/collisions-balance-original` and the stashes become branches under `archive/` (the third stash was already contained in `animation-adaptation`). Check them for files that must not be public.
	3. [x] Push `main`, the archive branches and the tag.
	4. [x] Lock `archive/**` and the tag on GitHub with [rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets): no updates, no deletions, no bypass. Check that a test push is refused.
	5. [x] Commit this plan as `doc/plan.md`, together with:
		- [x] `doc/architecture.md` from the section above
		- [x] `AGENTS.md`, which sends every agent to `doc/architecture.md` first, then to the page for its task, and keeps knowledge in `doc/` (as in [Syncative](https://github.com/Santuzius/syncative))
		- [x] `doc/README.md` (index) and `doc/conventions.md`: English everywhere (the tracked files here and in qwentts-nix already are), naming, commits, layers, tests
	6. [x] Remove from `main`: Bevy code, VRM and GLB humanoids, animation clips and their calibration, clothing, Unity and FBX import, Bally, Rhubarb and eSpeak lip sync, the KWin script, old docs. The README points to `archive/bevy` until the first release.
	7. [x] Delete the old build output in `target/` (15 GB).
2. [x] **Try out the risky parts** in `temp/`, before anything is built on them; results go into `doc/architecture.md`
	1. [x] Mascot window on Plasma through Xwayland. Passes if it is transparent, stays above other windows and on all desktops, lets clicks through and moves between both screens. If not: Wayland window with a new KWin script.
	2. [x] Riggy's hologram and glow on a transparent window. Passes if it looks as in Blender on light and dark backgrounds. If not: halo as geometry instead of glow.
	3. [x] Virtual screen: Vivaldi with the Agent profile in [`Xvnc`](https://github.com/TigerVNC/tigervnc/releases/tag/v1.14.0) (uses the GPU), picture and input through the Rust client `vnc-rs`. Passes with 30 pictures per second while scrolling, no noticeable typing delay, working agent tools and passed bot checks. If not: mirror the browser through its DevTools port.
	4. [x] Video memory with the speech server running (1.7 of 4 GB). Targets: room up to 1 GB, mascot up to 0.3 GB. Also try the mascot on the Intel GPU and the smaller voice model (Q4 instead of Q8), judged by ear. All targets met; Q8 stays the default, Q4 is the smaller choice.
	5. [x] Tempo change inside Riggy (candidate `signalsmith-stretch`) instead of ffmpeg, judged by ear. Neither stood out; passages which the voice model rushes need less tempo (step 4.4).
	6. [x] AppImage with Godot, the Rust extension and the speech server, on NixOS and in an Ubuntu container. Runs there and in Debian and Fedora.
3. [x] **Skeleton**
	1. [x] Cargo workspace with the six crates, Godot project in `godot/`, development shell in `flake.nix`.
	2. [x] Smallest complete path: `speak` → `riggy` → `riggy.sock` → `riggy-view` changes the colour of a cube.
	3. [x] `.github/workflows/check.yml`: format, clippy without warnings, tests, layer test, headless Godot import.
4. [x] **Core: agents, speech, settings, tray**
	1. [x] Agent sessions: a session starts with the first `speak` call of a `riggy-mcp` (some clients start the server twice), takes its name from the client and ends with the connection.
	2. [x] MCP tool `speak(text, language, state)`
		- [x] `language`: `en`, `de`; more can be switched on in the settings; "English" and "German" still work
		- [x] `state`: `working`, `question`, `plan`, `done`; also taken over while speech is off
		- [x] Instructions (`instructions.md`): when to use which state. Every message longer than one or two short sentences ends with the spoken text as its own last line, `🔊 *Spoken text.*`; for the final message call `speak` first, then write the message with this line at the very end.
		- [x] Three switches for the instructions, all on by default: "Default MCP instructions" as before, "Suggest a thinking level": the agent names a lower or higher level when the kind of work changes, and "Compacting" (off, suggest; [by the agent](#late-game) in the late game): the agent looks for good moments to compact its context (a step is finished and committed, nothing is half done, the next topic needs little of the old one) and tells the user when one has come, also what would be lost.
	3. [x] Pronunciation in `services`, each stage a pure function with a test table per language
		1. [x] Remove Markdown, emoji and links
		2. [x] Word list of the user: word → spoken form per language, for names, acronyms and English words in German sentences
		3. [x] Technical terms: `v1.0` → "version one point zero" / "Version eins Punkt null", units, file names
		4. [x] Numbers, dates, times and amounts through `text-processing-rs`
		5. [x] Last check: no digit and no Chinese character reaches the speech server
	4. [x] Speech: one queue for all agents, sound always played by the core, loudness and frequency bands with time stamps for the view.
	5. [x] Speech server as a child process that ends with Riggy, even after a crash; alternatively the address of a running server. After each start one silent sentence, so the first real one does not wait for the graphics driver.
	6. [x] One settings file `~/.config/riggy/settings.toml` and the word list `words.toml`; voice, tempo and autostart are taken over from the old files.
	7. [x] Tray: status, speech on/off, view (off, mascot, room 16:9, room 9:16), click-through, settings, start automatically, quit. All other settings move to the GUI (step 9).
	8. [x] Command line: `riggy say` and `riggy-mcp` keep working as they do now.
	9. [x] Reused from `archive/bevy`: tray (`src/bin/riggy-tray/`), MCP loop (`src/bin/riggy-mcp/main.rs`), queue (`src/speaker.rs`), sound output with time stamps (`src/audio.rs`), sound analysis (`Analyzer` in `src/lipsync/sound.rs`), child server (`Runner` in `src/speech_server.rs`), single start (`src/tray_process.rs`), `src/autostart.rs`.
5. [x] **Riggy in Godot**
	1. [x] Move the model from `temp/2026-12-24_riggy_main_model/` to `assets/avatars/riggy/` with its credits; textures in 2K in the repository, 4K originals local.
	2. [x] English names: panel labels, file names, `paint_blue` → `paint_primary`, `paint_orange` → `paint_secondary`.
	3. [x] New [default colours](#default-colours).
	4. [x] Correct the relief of the body: its grooves are partly lit as ridges. Before/after picture for approval.
	5. [x] Export script: separate parts with pivots for eyelids, face, antennas, wings and valve.
	6. [x] Shaders for paint, markings, hologram, lenses and glass with the same settings as in Blender, set per avatar so that several Riggies can differ.
	7. [x] Drone rig behind `AvatarRig`: floating, gaze, blinking, antennas, valve, hologram content.
	8. [x] Comparison picture Blender/Godot in the same view.
6. [x] **Desktop mascot**
	1. [x] New window rule instead of calculating sizes: the camera always shows the whole space Riggy moves in, whatever size the window has. Nothing can be cut off.
	2. [x] The mouse wheel changes the window size around Riggy's centre. Zoom and the old "Size" setting become one.
	3. [x] Place: bottom right on the panel, later where the user drags it, remembered per screen. Plasma reports the free area of each screen (`org.kde.PlasmaShell.StrutManager`); elsewhere the X11 work area counts.
	4. [x] Above other windows but below full-screen ones, on all desktops, not in the taskbar, pager or Alt+Tab, through standard X11 hints (`x11rb`).
	5. [x] Click-through as before. When it is off, only Riggy's outline takes clicks: left drag lets it fly after the mouse, right drag turns.
	6. [x] Low load: 30 frames per second, fewer when idle, none while the screen is locked; GPU selectable.
	7. [x] Remove the old KWin script and its `kwinrc` entry at the first start.
	8. [x] Corrections after the first use, together with the mascot's part of step 8
		- [x] Window
			- [x] Riggy never disappears for a moment while it is moved or resized.
		- [x] Movements
			- [x] The drone moves as one piece: the face stays fixed in the body.
			- [x] The right mouse button turns Riggy in all directions, also up and down. The direction set this way is the new default view. While the button is held, Riggy eases out of its own movements.
			- [x] "Looks at the user" means the default view. Riggy also turns there while speaking, and never stays tilted after speaking or in idle.
			- [x] No blinking. The eyelids show emotions.
			- [x] The wings follow movements, not the voice.
			- [x] The valve does not move; it belongs to the body.
			- [x] While the left mouse button is held, Riggy flies after the mouse: it starts and stops gently, leans to where it flies and lands where the button is let go. `flight_time` in the settings changes its speed.
			- [x] When the view is switched off, Riggy flies out through the closest side of the desktop, and when it is switched on it flies back to its place and angle.
			- [x] Two ways to move: hovering (looks at the user, moves sideways) while dragged, flying (turns to where it goes, moves forward) when it comes or leaves; arriving, it turns to the user while it brakes.
		- [x] Hologram
			- [x] The small holograms stay at their projectors, in the middle of their lenses.
			- [x] While speaking, ring and ray follow the voice, from almost dark to brighter than normal. All other lights stay constant.
			- [x] The ray fits the picture: light spreads from the projector towards every line and ends shortly after the projector, and a brighter ray follows the pen. The ring and the loading sign work the same way.
		- [x] Commands
			- [x] `riggy say` behaves like the speech of an agent.
			- [x] `riggy show idle|working|question|plan|done` and `riggy show speaking TEXT` for trying out the states.
		- [x] The full animations of all states in mascot mode (8.1 to 8.4). The room only adds the content of the monitors.
			- [x] Working: a slideshow of generic holograms with random content and durations: lines of code, trees, flow diagrams, neural networks, dialog windows, charts. Text is never legible.
			- [x] A short loading animation of random length (at least 50 to 100 ms) between two pictures: the default ring, rotating.
			- [x] Question mark, plan and tick are drawn the same way.
7. [ ] **Room, 16:9 and 9:16**. Stays as it is, its open points are paused (user, 2027-01-01): it costs much work and makes little easier. A common window takes its place, see the late game.
	1. [x] Derive the room by script, so every developer gets the same one
		- [x] Source: ["Sci-fi Starter Kit" by Creepy Cat in the Godot Asset Store](https://store.godotengine.org/asset/creepy-cat/scifi-starter-kit/), v1.0.0, downloaded by the script (no login needed), SHA-256 `dea7d2e4625bfdc1a9649f6aa2ec5cb2a4c88432e3d86b3bd0b21f59bc61afc9`, which the script checks. A copy already downloaded is used again.
		- [x] The store names MIT as its licence, but the `LICENSE.txt` in the download forbids passing the assets on or uploading them to a repository; use in a finished program is allowed. The stricter text counts: neither the kit nor anything made from its files is committed, only the script and our layout.
		- [x] `scripts/build-room.sh` turns the download into the finished room in `assets/private/`, ignored by git. No command in Riggy itself, because the released program contains the finished room.
		- [x] [`doc/room.md`](room.md): one command, expected result, how to change the layout
	2. [x] Build one small room from the parts of the kit. Only the parts, materials and textures it uses are taken over; pieces joined by material, no collision shapes, textures at most 2K and compressed for the GPU.
		- [x] Console wall on the left, large screen on the back wall, window bay on the right, landing pad on hard floor, crates apart, space for Riggy to fly
		- [x] The console wall stands one and a half metres further out, so there is more space and nothing is open behind it. Everything on it can be reached.
		- [x] A swivel chair at the console, made by script because the kit has none
		- [x] Riggy hovers above the landing pad
		- [x] Pictures of both formats, looked through by the user
	3. [x] Bake the light with lamps of our own where the kit has lamps; Riggy gets live lamps in the same places. Only monitors, lamps of the consoles and Riggy's hologram shine live on the room. The glowing parts of the kit stay dark in the Mobile renderer because their materials use physical units.
	4. [x] Manifest: main camera, portrait camera, monitors, spots for Riggy. The view in front of a monitor follows from its size and the format of the window.
	5. [x] Two normal windows with a fixed format; smooth camera moves, Esc leads back.
	6. [x] A build without the room still works: the tray does not offer the room, everything else stays the same. Tests use a room of their own, so they need neither the kit nor the network.
	7. [x] Monitors: content assigned by the core, redrawn only when it changes; the large one shows the current agent session. They look real: dark glass that reflects the room, a short switch-on, light that falls into the room. Monitors without content are off instead of showing decoration.
	8. [ ] View through the windows: a planet (perhaps the Earth) in the corner of the window bay. Later.
	9. [ ] Corrections after the first use of the room: layout; the light is baked anew once for all of it
		- [x] The crates stand clear of the window and its frame.
		- [x] The chair moves along the console towards the viewer, so that it hides no monitor.
		- [x] The landing pad goes.
		- [x] Two monitors of the present size side by side on the back wall instead of one in its middle: the right one for the first agent, the left one for the second.
		- [x] The light of Riggy's hologram is mirrored only on Riggy's own body, nowhere else in the room. Its soft glow on the walls stays.
		- [x] The first Riggy hovers to the right of its monitor, the second one to the left of its own.
			- [x] Space for the second Riggy: the console wall stands half a metre further to the left, which opens no gap, so the corner is as wide as the one on the right. Tested in pictures with two Riggies.
		- [ ] The third agent has only the console monitor next to the back wall. Its Riggy does not hover in the room but appears in a square in the lower right corner of the monitor, about a fifth of its width, as in a video call.
		- [x] Monitors
			- [x] The light of Riggy's hologram leaves no spot on the glass. Riggy itself is not mirrored there either.
			- [x] The console monitor to the left of the chair is always on, shows a gear wheel and never belongs to an agent. The settings (9.1) open when the user rides to it.
		- [x] Window
			- [x] One view "Window" instead of "Room 16:9" and "Room 9:16". It takes any size and shape, also maximised or tiled by KWin, does not snap back, and opens again in its last size.
		- [x] Camera and mouse
			- [x] The mouse wheel zooms in smoothly. The closest picture depends on the number of agents and always holds their monitors and Riggies: with one agent the right half of the back wall, with two the whole back wall, with three also the console.
			- [x] The right mouse button turns Riggy as in mascot mode, but only if the click hits Riggy itself.
8. [x] **States and animations** as in the [table](#states)
	1. [x] State machine with smooth transitions; speaking lies on top of the other states. No spinning.
	2. [x] Holograms drawn by Riggy itself instead of a model from outside, see 6.8.
	3. [x] Riggy's movements for each state. Idle and speaking start from Bally's floating and its glow that follows the voice (`src/animation/machine.rs` in `archive/bevy`).
	4. [x] Monitor content for each state: Riggy's ring when idle, otherwise the state and the last message. Information for the user comes first, so the random holograms stay with Riggy and do not appear on the monitors.
	5. [x] No flicker while speaking: with real sentences the hologram has at most two strong swings per second, and the room next to Riggy changes by about 1 % at most from one picture to the next.
9. [x] **Settings GUI and setup routine**
	1. [x] One settings scene: on the console monitor with the gear wheel (the camera moves there, then click and type), in mascot mode or without a view as a window.
	2. [x] Pages
		- [x] Speech: voice, tempo, languages, server, word list with a "Listen" button
		- [x] Riggy: all colours and strengths from the Blender panel, reset, with a live Riggy
		- [x] View, Start
		- [x] Agents: the switches "Default MCP instructions", "Suggest a thinking level" and "Compacting"
		- [x] About: credits and licences
	3. [x] Setup routine: the page "Setup", which opens by itself until it has been finished once and stays the first page of the settings
		- [x] Voice: download (Q8 1.26 GB or Q4 0.86 GB; resumable, hash checked), use existing files, connect to a running server, or no speech
		- [x] Agents: ready-made entries for Claude Code, Zed, Codex and OpenCode, to copy
		- [x] View and autostart
10. [ ] **Agent browser**
	1. [ ] `web-renderer` with the browsers people have, in [agent-web-renderer](https://github.com/Santuzius/agent-web-renderer) (formerly agent-browser-nix) on the branch `installed-browser`
		- [x] The version before the change has the tag `v0.1.0`; it is the last one with a Nix flake and a Home Manager module
		- [x] Reading needs no choice: Chrome, Edge, Brave or Chromium, whichever is installed; invisible, in private sessions without the user's sign-ins. If there is none, or it fails or crashes, Playwright's Chromium as before (then downloaded once, about 200 MB).
		- [x] Playwright drives the installed browser, so pagination, forms, rows, iframes and PDFs work as before and no second implementation is needed. Not with Vivaldi, which stays an agent browser only: its new tabs do not answer until used, tabs behind others are not drawn (endless lists stop after their first entries without an error), and it crashes when private sessions close at once.
		- [x] `agent-web-renderer compare` reads 17 test pages the old and the new way and compares the text. On Linux Chrome, Edge, Brave and Chromium give the same text, and a PDF the old way cannot fetch; only an endless list varies with the timing. Geizhals not compared.
		- [ ] Windows with Edge, tested by the user: `compare`, `browser` with its three extensions, `browser menu add`
		- [ ] Into `main` with the old way as the default and the setting `browser reading installed` for the new one; the default changes later
		- [x] One command, `agent-web-renderer`, instead of `web-renderer` and `agent-browser` (a tool by Vercel has that name too): `agent-web-renderer URL` reads, `agent-web-renderer browser` starts the agent browser. `web-renderer` stays as a second name until the user's setup is switched over.
		- [x] `agent-web-renderer browser` in Python instead of a Linux script and the Home Manager module: finds and starts the chosen browser with its own profile, installs Browser MCP and adds the entry in the application menu (`list`, `use`, `exec`, `menu`). Tested on Linux with Vivaldi only.
		- [x] Extensions: Browser MCP, Consent-O-Matic and Fingerprint Spoofer, each can be turned off (`browser extensions off NAME`). Vivaldi, Edge, Brave and Chromium on Linux install them from a file in the profile (tested with the first three), and so should all browsers on macOS (from Chromium's source, not tested). Chrome on Linux does not read it, and on Windows only the registry works, which would reach the user's own profile too: there the store pages open at the first start and the user clicks "Add".
		- [ ] Entry in the start menu on Windows: written, not tested
		- [ ] The same name for the folders and the window class: one profile per browser in `~/.config/agent-web-renderer/<browser>/`, settings next to them, cache in `~/.cache/agent-web-renderer/`. The present profile in `~/.config/agent-browser/` was copied with the system on 0.8.0 (reading and `browser` work with it); the old one is deleted only after the sign-ins have been checked.
	2. [x] `riggy-browser` (or `riggy mcp browser`), the second MCP server
		- [x] Passes on the tools of `web-renderer` and Browser MCP, which run as child processes, several calls side by side. Tools whose program is missing are not offered; what needs longer than 20 seconds to start is announced later.
		- [x] New tool `show_page(url, reason, text, language)` with the reasons `sign_in`, `check` and `result`. It goes through the core: the page opens in a new tab, Riggy says the text, and the state of the same agent changes (found through the program that started both servers).
		- [x] `riggy-browser` starts the agent browser itself when Browser MCP finds none, so that `browser` also works without the core
		- [x] Tested with the real programs and throwaway profiles in Vivaldi, with the click on "Allow"
		- [x] In the AppImage: a dry run of 0.8.0 in a bare Debian with `agent-web-renderer` from the branch and Chromium reads pages and shows one
		- [x] In the Nix package: tested with 0.8.0 (reading, clicking, typing, `show_page`)
		- [ ] The button "How to install it" leads to the branch `installed-browser`; back to `main` after the merge. Keep the branch, as released versions link to it.
	3. [x] The agent browser starts minimised, in agent-web-renderer (`web_renderer/window.py`), so also without Riggy
		- [x] KDE Plasma: a KWin script minimises the window in the moment it appears and keeps the taskbar from highlighting it with every tab an agent opens. It is loaded for the session, not installed, and replaces the window rule of the old Home Manager module.
		- [x] Other desktops: DevTools minimises it, after it was visible for about 0.2 seconds. Tested on KDE with the script turned off, with Vivaldi and Chromium.
		- [ ] Windows, macOS and GNOME not tested
	4. [x] The window comes to the front only for `show_page` or when the user asks: `riggy browse [URL]`, the entry "Agent browser" in the tray menu, and the entry in the application menu. All go through `agent-web-renderer browser show [URL]`.
		- [x] Tried out: minimising, hiding from the taskbar and raising the window of another program works reliably on KDE Plasma through KWin scripts, also from another virtual desktop. DevTools alone cannot raise it there, since KWin refuses that while the user works in another window. Tabs that agents open leave the window minimised.
		- [x] At the very first start of a profile the welcome page of Browser MCP can lie in front of the shown page, once
	5. [x] Cleaning up without the agents' help
		- [x] An agent's tabs close when it reports `done` (30 seconds later, since the user may go on at once), leaves, or has not used them for 5 minutes. While it waits for the user they stay, for example with a form it has filled in.
		- [x] `riggy-browser` closes them through Browser MCP, which refuses it for tabs the agent has not opened. So a page shown to the user stays until they close it.
		- [x] The browser ends 5 minutes after its last page was closed, in agent-web-renderer (`web_renderer/ending.py`), so also without Riggy. Not while a file is downloaded.
		- [x] Sign-ins survive this, also those without "stay signed in": Vivaldi keeps them anyway, Chromium only with `--restore-last-session` (tried out with both). Pages left over from an earlier session come back with it, but do not keep the browser running.
		- [x] Tested with the real programs in Vivaldi, the browser's end in Chromium too
		- [ ] Not covered: the tabs of an agent that is killed outright stay, and with them the browser. Windows and macOS not tested.
	6. [x] Page "Browser" in the settings and its part of the setup
		- [x] Choice among the installed browsers, each with a profile of its own, or none. Without a choice agents get the first one that is found, Vivaldi before the others, so nobody has to be asked; a browser that is installed later is found by itself. agent-web-renderer keeps the choices, so they count without Riggy too.
		- [x] Another browser only for agents: a link to the download of Vivaldi instead of a download by Riggy, which would have to keep it up to date
		- [x] The three extensions, each with a switch, and a button that opens the browser for signing in
		- [x] Entries for `riggy-browser` to copy: in the setup together with the one for speech, on the page "Browser" alone, for agents that know Riggy already
		- [x] Agents never reach the user's own browser by accident if that has the extension of Browser MCP too: `riggy-browser` finds out which one is the agent browser before the first use and ties the agent to it (`browser use`). Tested with two real browsers. Not covered: Browser MCP's background process is replaced while an agent runs.
		- [x] "Hide from the taskbar", off by default. On KDE Plasma only.
		- Left out: the user's present profile, since agents would reach everything they are signed in to
		- [x] Chrome, Edge and Brave tested one by one on Linux with throwaway profiles: installation of the extensions, the click on "Allow", an agent that opens and clicks, start minimised, coming to the front when shown. Edge and Brave need no click for the extensions, Chrome two for each on its store page, after Google's question about cookies.
		- [x] Found by this and corrected: the page by which Riggy recognises the agent browser brought the window of Chrome, Edge and Brave to the front. It now opens in the background.
11. [ ] **Improvements before the first release**, collected by the user
	1. [x] App icon with a dark dot on white, like the tray icon on a light panel, instead of a white dot on black
	2. [x] How strongly Riggy moves in place (floating, swaying, looking around) can be set on the page "Avatar" (formerly "Riggy"), from 0 to 150 %; 70 % of the designed movement by default. The eyelids and the nod at `done` stay as designed.
	3. [x] Riggy has the same light in the room and on the settings monitor as on the desktop. Its live copies of the room's lamps are gone.
	4. [x] On a light desktop Riggy looked too dark next to the bright windows, although its light was the same. It gets 2.5 times the light there (`light_on_light` in `godot/avatars/studio.tscn`) and follows the theme while it runs. In the room it gets 1.6 times; every room has a value of its own (`riggy_light`). The settings follow their own colours (point 11.49).
	5. [x] `RIGGY_STILL` lets Riggy stand still in its default pose, for test pictures that can be compared.
	6. [x] Option "Light from the desktop" on the page "View", off by default: Riggy also gets soft light from the sides in the colours of what is next to it on the screen, as behind some TVs. On Plasma through KWin's `CaptureArea` (no dialog, no symbol for screen sharing), hidden on desktops without it. Only average colours are used, no picture is kept.
	7. [x] The lamps of the room light Riggy too: Blender measures the light at each of its spots, and Riggy gets it from the sides in the same way (`room_light` in the layout). Its own lights are weaker there in return.
	8. [x] Agents say what they are going to do right after every message of the user, so that Riggy does not go on showing "done" or "question" while they work. This is part of "How to speak" since point 11.51.
	9. [x] 30 seconds after `done`, `question` or `plan` Riggy itself is idle, or shows another agent that still works. The monitor keeps the state and the last message.
	10. [x] Text bubble above the mascot with what an agent says, for 30 seconds. It follows Riggy, moves below it where there is no space above, and lets clicks through. Switch "Text bubbles", on by default, and slider "Text size" on the page "View".
	11. [x] "Good moments to compact" on the page "Agents" has a third choice, "Write and say it": the agent mentions the good moment in the spoken text of its message too, which is also what the bubble shows.
	12. [x] State `waiting`: the agent has started something that takes longer (a script, a build, another agent) and has nothing to do until it ends. Riggy shows a clock for 20 to 30 seconds, then it is idle for 15 to 30 seconds with a small clock in the top right corner, and then it plays with itself: ball, snake and falling blocks take turns, and it follows them with its eye. The monitor shows "Waiting for a task".
	13. [x] When Riggy is idle again after `question`, `plan` or `done`, a small question mark, sheet or tick stays in the same corner.
	14. [x] No hologram reaches beyond the glass dome in front of the camera; a test checks all of them.
	15. [x] A camera with a mechanism that could work, built from scratch:
		- [x] A ring with three projectors turns by a quarter. Slanted slots in its sleeve push the camera in and out, three rails keep the camera from turning. The small lenses and the projector at the side are gone, and with them the last parts of the D.S.E.V. Drone and its credit.
		- [x] Surfaces like inside a real lens, all drawn by a script: satin black with fine lathe lines, a matte black stepped funnel, bare steel for pins, rails, screws and teeth.
		- [x] The camera focuses: on its own pictures it is all the way in, on the user in the middle, on something 5 m away all the way out.
		- [x] Pictures lie on the glass dome, distorted so that they look straight for the user in front of Riggy and bend with the glass from the side.
		- [x] Each projector draws a part of the picture (which one: point 32). The picture stands still; when the ring turns, the projectors hand its pieces over to each other.
		- [x] The eyelids stop before the circle or the picture. Their animations stay as they are.
		- [x] The hologram has the colour that is chosen, without a white core, with soft edges, and the camera shines through it.
	16. [x] The pupil of the camera moves like a human one: small in bright light, large in the dark, a bit smaller for close things and larger for distant ones. It widens for a moment when a question, a plan or a result comes.
	17. [x] The new hologram while Riggy speaks, filmed without sound at 399 and 900 pixels: the sign turns into the ring, the ring follows the voice and nearly disappears in silence, and the sign comes back. Nothing to change.
	18. [x] Riggy plays a game longer: 1 to 3 minutes instead of 10 to 20 seconds, and it changes to another one only when a round ends (the ball is out, the snake is stuck, the pile is full). A good round with the blocks is played to its end, even if it seldom takes a little longer.
	19. [x] Before Riggy leaves the desktop, its hologram becomes the ring. Only then does it turn and fly away, about half a second later than now.
	20. [x] After a change between the desktop and the room, Riggy does not show again what the user has seen already.
		- [x] The view is a new program each time, so the core remembers what has been seen: a message that came while a view was open.
		- [x] For `question`, `plan`, `done` and `waiting` the new view begins with the small sign, without the large one and without the bubble. `working` goes on as usual, only without the bubble, and who waits still gets bored and plays.
		- [x] What came while Riggy was hidden is still shown large, however long ago it came, and for 30 seconds from then on.
	21. [x] Text bubbles: "Always", "Only when speech is off" or "Never" instead of the switch. A voice that does not work counts as off. Old settings files stay valid.
	22. [x] Agents only learn whether their message reached the user, not how: "Delivered." or "Not delivered.", with a reason only if the agent can do something about it.
		- [x] It has reached the user if it is spoken, stands in a bubble or can be read on a monitor of the room.
		- [x] The instructions for agents, `riggy-browser` and the documentation say the same.
	23. [x] While "Click-through" is off, a bubble has a small × in its corner.
		- [x] A click on it closes the bubble and counts as seen, as in 20: Riggy goes to the small sign. While its agent works there is none, so Riggy goes on working.
		- [x] It also ends the voice if that is still reading this text; texts of other agents that wait are still spoken. The user is not quite sure about this, so they try it out.
		- [x] The rest of the bubble still lets clicks through.
	24. [x] One option "Colours" ("Like the system", "Light", "Dark") for the bubbles, the settings and the monitors of the room. It changes while Riggy runs.
		- [x] Preview for the user first; they wanted the monitors a bit brighter. These have a light grey about as bright as the walls of the room, since white ones would light up the dark room and Riggy like lamps.
		- [x] The tray icon goes on following the panel, and Riggy's own light the desktop. If the system does not say what it wants, the colours stay dark.
	25. [x] Riggy comes with the user's greeting and goes with their goodbye, voice and view together (switchable, on by default).
		- [x] Agents report it in a field of its own next to the state, since "Morning, please fix …" is a greeting and work at once.
		- [x] Riggy only sleeps and wakes; the settings stay as they are. What the user has switched off by hand stays off after a greeting too.
		- [x] A click on the tray icon puts all of Riggy to sleep or wakes it. The menu of the right mouse button switches voice and view one by one. Switching something on wakes Riggy.
		- [x] After a goodbye Riggy stays until its last words are spoken or read and no other agent works any more.
		- [x] Option, on by default: Riggy also wakes without a greeting as soon as an agent has something to say. Only a message counts, not the connection: programs such as Zed connect for every open chat.
		- [x] "Start automatically: With the first agent" is gone: the first agent always starts Riggy's process, which then waits asleep, as it does after a login.
		- [x] Closing Riggy's window also puts it to sleep.
	26. [x] An idle Riggy on the desktop looks at the mouse pointer while it is near.
		- [x] Near is closer than about one width of Riggy. Head and camera follow gently; when the pointer leaves or rests for a few seconds, Riggy looks at the user again.
		- [x] Speaking, questions, plans and games go first, so that the hologram can be read.
		- [x] Switch "Look at the mouse pointer" on the page "View", on by default, shown on Plasma only at first.
		- [x] The place comes from a small script that Riggy hands to KWin while it runs: `workspace.cursorPosChanged`, at most 20 times a second, `callDBus` to the view. Tried with KWin 6.8.4: every place arrived. Asking the X server is not enough, since it does not notice the pointer over Wayland windows. It reports nothing while the pointer is far away, goes when Riggy leaves, and unloads itself after a crash.
	27. [x] The test `a_closed_bubble_ends_its_text_and_leaves_the_others` fails now and then on GitHub (2 instead of 3 spoken texts, run 52096850157). Only the test was wrong: it counted the texts before the server had got the last one. No text was lost.
	28. [x] Riggy turns fully to the mouse pointer in all directions, also when it is above, below or right over Riggy. Up and down it turned much less than to the sides.
	29. [x] Riggy notices the pointer only from half as far: three quarters of its width from its middle. Slider "Distance of the pointer" on the page "View".
	30. [x] Riggy jerked while it was dragged and while it flew to its place after that, the more the larger it was.
		- [x] Cause: the window moved only with each new picture, and the Intel chip managed only 14 a second at 585 pixels. The three lamps with an area took nearly all of the time.
		- [x] Spots that look almost the same take their place: 8 instead of 29 ms per picture, and at rest 15 instead of 46 % of the chip.
		- [x] The window moves by a clock of its own, so it flies evenly even when the pictures come late.
	31. [x] A message of one or two short sentences is spoken as it is and no longer repeats itself in a `🔊` line. Longer messages keep the line.
	32. [x] Each projector draws only what lies in the third of the circle around it, and the thirds turn with the ring. Before, all three shared the lines of every picture equally, so even the small tick in the corner came from several of them.
	33. [x] A bubble stays as long as the mouse pointer is on it, also after its 30 seconds, and goes shortly after the pointer has left. Riggy does not look at the pointer meanwhile. The × still closes it at once, and a new message takes its place.
	34. [x] The Riggy on the page "Avatar" can be turned with the right mouse button, in the window and in the room. That is not kept.
	35. [x] Only the large monitor shows an agent, the one that spoke last. The others stay off for now; more of them come with several Riggies.
	36. [x] The eyelids are half closed in every mood instead of wide open, also at a question. Wide open eyes are kept for a surprise, which does not exist yet.
	37. [x] Riggy follows the mouse pointer calmly: hardly at the edge of the distance, more the closer it is, and slower. "Movement in place" sets that, too.
	38. [x] "Listen" in the word list works with the first click after a word was changed. Before, the change rebuilt the list while the button was pressed.
	39. [x] The hologram gets brighter with the light around Riggy, up to twice as bright in front of a white screen.
	40. [x] At a question Riggy leans its head once, not every 9 seconds.
	41. [x] At a plan Riggy nods once, too, not every 9 seconds.
	42. [x] The ball game is livelier: the ball is about one and a half times as fast and flies steeper, the paddles are quicker, and the one that waits goes along a little. The next ball comes sooner.
	43. [x] Riggy comes with a default word list for the voice (`default_words.toml`).
		- [x] Switch "Default word list" on the page "Word list", on by default. The user's own words are kept separately and win over it; a note says so while it is on.
		- [x] `words.toml` in the settings folder may be a symbolic link. The author's points to the default list, so changes in the settings show up in git. The author commits the list.
	44. [x] Voice effects, off by default: "Radio", "Radio, strong", "Tinny", "Intercom" and "Hologram" on the page "Speech". Chosen by ear from samples.
		- [x] Background noise with a selectable strength, kept for each kind: a hiss for the radios (30 %) and a digital grain for the intercom (60 %). "Tinny" and "Hologram" have none.
		- [x] The effects are about as loud as the plain voice, whichever voice is chosen.
	45. [x] Other programs get quieter while Riggy speaks, on by default, with a selectable strength (40 %) on the page "Speech". It uses a second volume of PipeWire, so the volume settings of the desktop show no change, and nothing stays quiet if Riggy crashes.
	46. [x] Calls stay as loud as they are while Riggy speaks, unless the user switches on "Make calls quieter too". A program that uses the microphone counts as a call.
	47. [x] Following the mouse pointer has a setting of its own, "Following the pointer" on the page "View", and does not depend on "Movement in place" any more. By default Riggy turns about a third faster to the pointer than before, and as far as before.
	48. [x] Strength of the voice effect, from 25 to 150 %, kept for each effect: a slider below "Voice effect" on the page "Speech". At 100 % the effects sound as before.
	49. [x] The Riggy on the page "Avatar" gets the light of a light or dark ground like the one on the desktop, from the same code (`avatar/studio.rs`). It has a rotation of its own, seen a little from the side at first. It floats on, since "Movement in place" is set on this page, but does not follow the pointer.
	50. [x] Each voice model has word lists of its own, both the default one and the user's, since the two read words differently. The page "Word list" shows those of the chosen model.
		- [x] `default_words_small.toml` begins empty. The author fills and commits it, like the list for the large model.
	51. [x] Switch "Speak while working" on the page "Agents", on by default: whether agents also speak the messages between the first and the last one, such as a change of plan. The first and the last message, questions and plans are always spoken. It replaces "Report right away".
	52. [x] "Suggest a thinking level" on the page "Agents" has the same three choices as "Good moments to compact": "No", "Write it" (as before) and "Write and say it", where the agent mentions the level in the spoken text too.
	53. [x] `riggy repeat` repeats the last text and state of an agent, also if that agent has left meanwhile.
	54. [x] The language of `riggy say` and `riggy show speaking` can also be written as a word: `riggy say "Hallo" in German`, `riggy show speaking "Hello" in English`. `--language CODE` stays.
	55. [x] Before 0.17.0 (user, 2027-01-01), after step 19.8, so that two agents do not work on the same files:
		- [x] `riggy "Claude Code" repeat` says again what this agent has said last. The other commands with a name (`appear`, `show`, `say`) exist already.
		- [x] "Repeat" in the menu of each tray icon, for the agent of that icon
		- [x] The text bubble of one Riggy lies above all other Riggys
		- [x] The bubble is always as high as its text: the last line of "It's built and all checks pass. Now I'm trying the real download with a test Riggy." stood below it
		- [x] `riggy wait for reports as "Claude Code"` instead of `riggy wait for "Claude Code"`, like `riggy wait for tasks as`
		- [x] Messages while working are spoken at once. Tried with Claude Code and a stand-in for the model (2027-01-01): calls of one message run in their order, so a `speak` after a long command waits for it; in the mode "Auto", Claude Code also checks each `speak` first, and only when the whole message is written. So the instructions say that `speak` comes first in a message, and a rule in the settings of Claude Code that allows `speak` saves the check. `readOnlyHint` changes nothing.
	56. [x] After the first work with Codex as an employee (user, 2027-01-01):
		- [x] Some texts of Codex lost their end or were not spoken at all. Codex writes curly apostrophes, with which the voice left out the end or everything in 5 of 44 of its sentences; with straight ones it was 1 of 44. The voice now gets straight ones, and a text that comes back as silence is asked for again.
		- [x] Bubbles stay above every Riggy, also above one that is raised later.
		- [x] If the user writes to an employee during a task, they come first: it answers a question and goes on only when they say so.
		- [x] An employer does not forbid what the user's settings allow, such as a VPN.
		- [x] The page "VPN" says what "Always" costs: agents find and read less.
		- [ ] Seen in use with Codex
12. [x] **One toolbox with one setup**, first with Claude Code alone
	1. [x] Names: the main server is called `riggy` everywhere, the others `riggy-search`, `riggy-browser`, `riggy-library` and `riggy-desktop`. `riggy mcp`, `riggy mcp browser` and so on start them; each new server gets its name with its own step. `riggy-mcp` and `riggy-browser` stay as second names of the program, so that existing entries keep working.
	2. [x] The core does the work once for all agents. Riggy's sleep concerns only voice and view; the tools go on working. Quitting Riggy ends the tools too.
	3. [x] Every server has a switch in the settings. Switched off, it offers no tools and no instructions, and nothing runs behind it. The agents' own files stay as they are; Claude Code notices the change at once, Codex in its next session.
	4. [x] The setup shows all features: voice, mascot, window, search, reading and browser, skills, virtual desktop. Each one says what it does, what leaves the computer and how much it downloads. Nothing is on until the user has chosen it. An update keeps what was in use. So far voice, mascot, window and web pages; search, skills and virtual desktop come with their own steps.
	5. [x] The entries to copy (Claude Code, Codex, Zed, OpenCode) get a general one for all other agents.
	6. [x] What both agents need from the tools
		- [x] Each tool says whether it only reads or also changes something. Without that, Codex asks the user before each call, and pages are read one after the other instead of side by side.
		- [x] `speak` is there from the start in Claude Code ([`alwaysLoad`](https://code.claude.com/docs/en/mcp)) instead of being looked for first. `search` and `read_page` follow with their steps.
		- [x] Each server lists its tools at once, even while the program behind it still starts. Codex waits only [one second](https://learn.chatgpt.com/docs/extend/mcp) for them.
		- [x] Each call ends within 50 seconds, since Codex gives up after [60](https://learn.chatgpt.com/docs/extend/mcp). What is not ready by then comes with the next call.
	7. [x] A button "Enter it" next to "Copy": Riggy shows the agent's own command (`claude mcp add`, `codex mcp add`) and runs it. Where this command is missing, copying stays the only way.
13. [ ] **Claude Code and Codex at the same time**, the simple version, brought forward from the late game, directly after step 12, so that everything that follows is tried with both agents from the start.
	1. [ ] Over the MCP servers alone, without an integration into Zed (ACP proxy). Riggy has known several sessions since step 4.
	2. [x] The instructions work in Codex too: the most important part stands in their first 246 characters. Codex 0.179 shows its model no more than that until the model loads a tool of the server, although its documentation speaks of [512](https://learn.chatgpt.com/docs/extend/mcp).
	3. [ ] Tried out: Codex alone, and beside Claude Code, with one Riggy for both as now. From here on the user can go on with Codex when the limit of Claude Code is reached (user, 2026-12-31).
		- [x] The real Codex with a stand-in for the model, directly and through `codex-acp`, the way Zed starts it: it finds both servers, speaks and reads a page without asking the user, and asks before `browser`.
		- [x] Codex reaches the Riggy that already runs. It starts its servers without `XDG_RUNTIME_DIR`, so that they started a second, invisible Riggy (found on the user's desktop, 2026-12-31).
		- [ ] If no Riggy runs yet, the one that Codex starts still lacks the variables of the desktop (`DISPLAY`, `WAYLAND_DISPLAY` …) and cannot show itself. No problem as long as Riggy starts at sign-in.
		- [x] With an account, by the user (2026-12-31): GPT-6.2-Sol in Zed spoke first and last, loaded the skills it needed by itself and used the Riggy that already ran
	4. [x] The same rules and skills for both, a first part of step 16 (user, 2026-12-31)
		- [x] Riggy keeps a section "Auto-generated by Riggy" in the file with the rules of each agent, `~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md` or another path. It says which of Riggy's servers to use and holds the skills that always apply. It follows the settings and the skills; everything around it stays.
		- [x] `riggy-library` hands out the other skills with `load_skills`. In the settings each skill is "Off", "When needed", "Always", or "Always" in one of the two agents.
		- [x] Tried with the real Codex and a stand-in for the model: it gets the section whole and loads a skill without asking the user
		- [x] Switched on by the user for their own agents.
	5. [ ] Each agent program has a Riggy of its own (user, 2026-12-31), as long as it is connected. First on the desktop with colour and voice (user, 2026-12-31), then tray and room.
		- [x] Core: one state, last message and bubble per agent program, by the name it gives when connecting. Socket version 5 sends them together and names the program for each spoken text and its loudness. The shared avatar still shows the first entry. Tested with two programs, one leaving during speech, and a view joining while the other text waits.
		- [x] Settings: Claude Code keeps the existing desktop settings. Codex has its own hologram colour in Avatar and size and position reset in View. Dragging, turning and resizing either mascot saves its own settings.
		- [x] Desktop colour: orange (`#F67400`) for Claude Code and violet for Codex by default (its colour is a new one since 7). The hologram, body lights and bubble frame use the same colour. The monitor and tray ring follow with the room and tray below.
		- [x] Voice: the Speech settings let the user choose a voice, tempo and effects for Claude Code and Codex, listen to each and reset either to the default. Riggy chooses by the agent's name from its MCP connection. Tested two voices in consecutive requests to the same speech server running one model.
		- [x] Desktop: Codex has a place of its own, beside the first mascot by default. Both bubbles name their agent. One `riggy-view` draws both from the same model and textures.
		- [x] Only the one that speaks moves its ring and ray. The other keeps showing its own state. Moving, zooming and dismissing a bubble affect the mascot under the pointer.
		- [x] The Codex mascot leaves when its last session disconnects. The first mascot stays and is idle without an agent.
		- [x] Several sessions of the same program share a Riggy. It shows the most recent session that still has something for the user.
		- [x] Two MCP clients took turns speaking through a test core with a silent audio sink in the invisible Plasma session. Tested closing just Codex's bubble, zooming and moving its mascot, disconnecting it during speech, and reconnecting it at its saved place. Checked a picture of both mascots.
		- [x] Measured two 400-pixel mascots in the invisible Plasma session on Intel UHD Graphics (CML GT2). In the 8-second idle samples, the second mascot added 6 to 7 percentage points of render-engine time and about 3 MiB of proportional memory.
		- [x] Tray: each Riggy has an icon in its hologram colour and names its agent and state. The first stays and Codex's icon leaves with its last session. With the view off, the speaking ring dims and brightens with the voice. The tray switches apply to both. Tested in isolated Plasma with each voice, with the mascots open and closed, with Codex disconnecting during speech, and with a change to its hologram colour.
		- [x] Room, after 6 and 7: the second Riggy stands at the left corner and the monitor there shows its agent. Codex has priority for that place. When both further agents are present, OpenCode appears on the console monitor.
			- Built by Codex (GPT-6.2 Sol, High) as an employee, in about 15 minutes, from one written task. Checked in the code, in pictures (wide and tall; one agent, two agents, after leaving) and with the full check. The movement with a real voice is not checked yet.
			- The third Riggy, on its monitor, is still open: step 7, "The third agent has only the console monitor".
	6. [ ] Delegation: an agent hands a task to another agent program (user, 2026-12-31), before the rest of this step. Simple tasks go to the free DeepSeek V4.1 Flash in OpenCode, medium ones to Codex, so that the main agent's limit lasts longer. OpenCode says that the provider of this free model [keeps no data and does not train on it](https://opencode.ai/docs/console/models/); it is free for a limited time.
		- [x] The way (user): the user starts each employee in a thread of its own in Zed, sees what it does and can step in. The employees register with Riggy, wait for tasks and report through MCP.
		- [x] MCP server `riggy-agents`, off by default like every new server: `wait_for_task` and `report_progress` for the employees, `list_employees`, `send_task` and `wait_for_reports` for the employer. An employee cannot send tasks itself. A task that got lost, as when the user interrupts the employee, comes again, and the employer learns when an employee leaves before it is done.
		- [x] MCP cannot wake an agent whose turn is over. An employee therefore asks again every 45 seconds, since Codex gives up on a call after 60, and is told to stop after 10 minutes without a task.
		- [x] Tried with a core of its own and the real programs over ACP, as Zed starts them: OpenCode with DeepSeek and Codex with GPT-6-Luna registered on "Work for Riggy", did two small tasks with a pause of 55 seconds between them, and reported after 2 to 5 seconds
		- [x] Roles (user, 2026-12-31): the **employer** hands out tasks, its **employees** do them. Each agent learns its role and gets only the tools for it, so Codex or OpenCode cannot hire Claude Code. Claude Code is the employer until another one is chosen in Agents.
		- [x] Switch "Linear workflow", on by default (user, 2026-12-31): the employer gives out one task, waits for the report and does nothing else meanwhile, so that the user can follow. Switched off, employer and employees may work at the same time. It is an instruction, not a lock. More complex ways of working come once this one has proven itself.
		- [x] Tried with the real OpenCode and DeepSeek in a core of its own: it did a task, and when asked to hand one to Claude Code it found no tool for that and said so
		- [x] An employee without a task shows "waiting", also if it has just said that it is working (user, 2026-12-31): Riggy sets the state when it asks for a task, and the instructions say so too
		- [ ] Tried out by the user in Zed with real tasks: how well DeepSeek does them, and how much of the main agent's limit it saves, since the main agent has to check the result
		- [x] First three real tasks for DeepSeek in Zed (2026-12-31): a read-only check of a file overview, its correction, and a comparison of a README with the repository. Every point checked was right; each took about one to three minutes and the employer a handful of calls.
		- [x] Three more on Riggy's own code (2026-12-31): the documentation compared with the code (13 minutes, 8 of 9 findings right), its correction, and six tests for `employees.rs`, which noticed six deliberate faults. It also found a real one: reports for an employer that had left were kept for ever. Next: something bigger for Codex.
		- [x] Something bigger for Codex (GPT-6.2 Sol, High, 2026-12-31): the second Riggy in the room, see 5. It was right at the first attempt.
		- [x] Waiting without calls (user, 2026-12-31): Claude Code as the employer runs `riggy wait for "Claude Code"` in the background and ends its turn. The end of the command wakes it with the report, also in Zed, and the user can write to it meanwhile.
			- Reason: in 8 minutes, 11 calls of `wait_for_reports` made the model read 78,000 tokens again each time, more than 850,000 altogether, for two short messages.
			- Not taken: [Channels](https://code.claude.com/docs/en/channels-reference), with which an MCP server can wake Claude Code. They are a research preview, and Claude Code ignores the switch for channels of one's own when it runs through the Agent SDK, as in Zed. Worth another look once that changes.
		- [x] Waiting without calls for the others and for employees, too (user, 2026-12-31): tried out over ACP with the real agents in both roles, and not yet seen in Zed
			- OpenCode 2.7.0 is woken by the end of a background command like Claude Code. A `timeout` that is given stops the command, so it gets none. As an employee it ends its turn and wakes with the next task, however long that takes.
			- Codex 0.179.0 is not woken. It stays in its turn with one command, where one look lasts up to 5 minutes: 7 minutes needed two or three requests to its model. As an employee it stops after an hour without a task.
			- [x] Codex as an employee waits without asking its model (user, 2027-01-01). Seen in use: it looked every minute instead of every 5, and read about 147,000 tokens each time; the last ten minutes of waiting took its 5-hour limit from 95 to 97 %.
				- A button on the page "Agents" enters the command `riggy hold-codex` into Codex's settings. Codex runs it [when a turn stops](https://learn.chatgpt.com/docs/hooks), and it holds the turn until a task comes, for up to a day.
				- Without it, Codex is a one-time worker: it does one task, reports and stops, and the user writes "Work for Riggy" to it for the next one.
				- Tried with the real Codex as Zed starts it and a stand-in for its model: waiting for 11 minutes without a request, task, report, waiting again, stop, and the same without the command. Other commands in Codex's settings stay and stay confirmed.
				- What the user writes while it waits reaches it only with the next task, so they have to press stop first. Codex has no way to notice it earlier.
				- [ ] Seen with the real model in Zed
				- [ ] Codex as the employer still waits within its turn; the same command could hold it until a report comes (suggestion)
			- Corrected on the way: an employee that had stopped waiting and was asked to go on was told to stop again after its first call.
		- [x] Compacting between the parts of a task (user, 2026-12-31): when an employee has finished a part and its context is at least about half full, or it cannot tell how full it is, it reports the result so far to the employer, suggests compacting in its chat and with `speak`, and stops. The user compacts or lets it go on.
			- [x] The employer sees that the employee waits for the user, and does not take the silence for a fault.
			- [ ] Seen with a real agent in Zed
		- [x] Each Riggy on its own (user, 2026-12-31; built by Codex): `riggy "OpenCode" show up`, `appear`, `show STATE` and `say` address one Riggy, also before its agent is connected. A click on a tray icon, "View" and "Click-through" in its menu count only for this Riggy; speech stays one switch for all.
			- An agent's message still wakes its Riggy if "Wake up: With the first AI agent" is on, so one that was clicked away comes back when its agent next has something to say.
		- [ ] To be investigated (user, 2027-01-01): OpenCode 2.7.0 hung in the middle of a task, at "Run Command", while it answered in a new thread. Its database says that the command had ended after 37 seconds without an error, and that it then never asked its model again. So its thread stopped, not the command, and not because of a usage limit. Riggy only noticed the silence, after 20 minutes.
		- [ ] Handing over the whole present work: the main agent writes a full summary by rules that Riggy gives it, readable for every agent
		- Other ways, not taken: Riggy starts the employees itself over ACP; it works, but nobody sees them. With Riggy between Zed and the main agent, employees could be [cards in its thread](https://github.com/zed-industries/zed/pull/66078), which is still behind Zed's switch `acp-beta`.
	7. [x] A third Riggy for OpenCode (user, 2026-12-31): colour, voice, place on the desktop and tray icon as in 5.
		- [x] Exactly three for now, one per agent program. More come with several threads per agent (user, 2026-12-31).
		- [x] Colours from the logos (user, 2026-12-31): Codex has a white second colour of the body and a blue violet hologram (`#717EFD`, the average of the cloud), OpenCode the grey of its logo (`#4B4646`) and a white hologram. Claude Code keeps its own. Each can be changed and reset in Avatar.
		- [x] They stand in a row, Codex left of Claude Code and OpenCode left of Codex, until the user moves them.
		- [x] A Riggy also comes while its agent waits for tasks or works on one, and says so in its bubble, without a voice.
		- [x] Tested in the invisible Plasma session: all three at once, OpenCode with a delegated task, and leaving without disturbing the others
	8. [ ] Only once for all: the core, the speech server and the tools. Texts wait for each other, so two Riggys never speak at the same time.
	9. [ ] Tried out by the user in January 2027
	10. [x] "Work for the Riggy Collective" instead of "Work for Riggy" (user, 2027-01-01): every agent is a Riggy, the employer and the employees alike, as the many Bobs in the Bobiverse novels. Explained to the agents, on the page "Agents" and in the documents.
	11. [ ] Google Antigravity as a fourth agent with a Riggy of its own (user, 2027-01-01), before the common window
		- It speaks [ACP and takes the MCP servers of the editor](https://antigravity.google/docs/ide/extensions/acp), and its [`Stop` hooks](https://antigravity.google/docs/hooks) can let a turn go on, so it may wait for tasks as Codex does. (to be tried out)
		- The free plan has [Gemini Helium and Gemini Hydrogen with a weekly limit](https://antigravity.google/docs/plans); more by credits is only possible with a paid Google AI Pro or Ultra.
	12. [x] Bubbles and work notes (user, 2027-01-01), before 0.17.0
		- [x] Every Riggy suggests compacting at a finished step once its context is about half full or holds about 200,000 tokens, whichever comes first, or if it cannot tell (user, 2027-01-01). Half of a context of 1M would be too late, since every call reads the whole conversation again. The user still decides.
		- [x] Tasks have a short name, which the employer gives; the user sees it instead of the number.
		- [x] What Riggy says keeps the bubble, with 🔊 before the text. What Riggy only shows about tasks is a small flat label without a pointer, with 🛠️ before the task's name; it goes after about 8 seconds and never replaces a bubble.
		- [x] No name on the bubble of an agent that has a Riggy of its own. It stays for agents that borrow the Riggy of Claude Code.
		- [x] Agents write versions and numbers as they are ("0.1.0"): the bubble shows their text as it is, and Riggy turns it into words for the voice itself.
14. [ ] **Search**: `riggy-search`
	1. [x] One tool, `search`, with words, language, website and period. It replaces the four tools of the SearXNG server used so far and is there from the start in Claude Code, like `speak`.
	2. [x] SearXNG needs no Docker. The core starts it with the first search, talks to it through a socket file instead of an open port, and ends it when nobody has searched for a while.
		- [x] Tried out without Docker: ready after 0.9 seconds, 27 results after another second, at most 74 MB of memory. With the engines of Riggy alone it takes 95 MB.
		- [x] On NixOS the package brings it along, from nixpkgs
		- [x] There too Riggy can fetch a newer one, and the newer of the two is used (user, 2027-01-01): nixpkgs was two months behind, and DuckDuckGo blocked that version. On NixOS the fetched one needs [nix-ld](https://github.com/nix-community/nix-ld); without it, the trial fails and the one of the system stays.
		- [x] Everywhere else Riggy fetches it, see 4
	3. [x] What has proven itself so far stays: other engines step in below 5 results, `site:` returns only that website, and the agent is told how long to wait when engines are blocked. Yandex stays off.
		- [x] Tried on 2027-01-01 from the user's computer: Google and Mojeek answer, DuckDuckGo sometimes; Brave, Qwant, Yahoo and Startpage are blocked or broken. SearXNG has switched Mojeek and Startpage off by itself, and answers for such an engine with its usual ones, so Riggy's own settings name every engine.
		- [x] Why engines block (2027-01-01): Google blocks the user's IPv4 address but not the IPv6 one, which Docker's network does not have. DuckDuckGo takes older versions of SearXNG for a bot: 2026-12-29 got results in 6 of 7 searches, 2026-11-30 and 2026-10-25 in none.
	4. [x] Updates apart from Riggy's: when a search engine changes its page, it gives no results until SearXNG has followed. A workflow in this repository packs and tries the newest version once a week, and Riggy offers it like a voice model. It is the first part with a signature, see "Riggy in parts" in step 18.
		- [x] Pack of 53 MB with a Python of its own, tried on Ubuntu 22.04, Debian 12 and Fedora 42
		- [x] Riggy fetches it, checks the signature and tries it before it takes the place of the old one, so going back is not needed
		- [x] First run of the weekly workflow, with the key as a secret of the repository
	5. [x] Page "Search" in the settings: the switch, which search engines get the words, and the update, by click or once a day by itself (off by default)
	6. [x] `riggy search "WORDS"` shows the results on the command line.
	7. [x] The user can search with the same SearXNG in the browser, so no second one in Docker is needed. Off by default, at the same address as with Docker, `http://localhost:8888`. Both have settings of their own: the page keeps the user's in the browser, and agents name their search engines with each search.
	8. [ ] When search engines block (user, 2027-01-01), in this order:
		- [x] Agents use Riggy's search in the first place. The instructions, the tool and the rules say so.
		- [ ] Seen in use: Claude Code and Codex keep to it
		- [x] The search through a VPN, see step 19
			- [x] Measured on 2027-01-01 with a free server of Proton in the USA: Google, DuckDuckGo, Mojeek and Yahoo answer there as without it. Brave, which blocked the user's address at that time, answered 10 searches in a row. Qwant and Startpage answer neither way.
			- [ ] Seen in use: an agent asks first, and then searches through it
			- [ ] From the AppImage on another distribution
		- [x] Brave is no longer a choice (user, 2027-01-01): it hides most of its addresses from programs ([report](https://github.com/searxng/searxng/issues/6967)), and only 6 of 26 could be opened. SearXNG [works on an answer](https://github.com/searxng/searxng/pull/7035); if it comes, Brave can come back.
		- [x] Only Google and DuckDuckGo are on from the start; Mojeek, Startpage, Qwant and Yahoo are there for users who want them (user, 2027-01-01).
		- [x] Bing can be switched on in the search settings. Tried on 2027-01-01 with SearXNG 2026.12.29. The three searches returned ten pages each, with poor matches. The Cargo workspace search returned general Rust pages, the game and the town. The Landsat 9 search returned general NASA pages. The German passenger rights search returned railway booking pages, banks and news.
		- [x] If nothing helps, the agent tells the user which search engines do not answer, and asks whether it may use its own search, unless that is switched off.
15. [ ] **Reading and using pages, built anew**: `riggy-browser`
	1. [x] One tool for reading, `read_page`, with the address (or several), the part, "text" or "picture", and words to look for. It replaces `render_page`, `render_pages`, `web_url_read`, `fetch_url` and `fetch_urls`. `browser` and `show_page` stay. It is there from the start in Claude Code, like `speak`.
	2. [ ] The same way for every page
		1. [x] The text as Markdown in parts (1/n), as now
		2. [x] With it the numbers: how much text and how many pictures are shown, how many are not, and where the rest is (menus, banners, collapsed parts, drawings, videos)
			- Example: in [this table](https://modelcontextprotocol.io/extensions/client-matrix) all 88 check marks are small icons. The text lacks them and looks complete all the same, so icons that stand alone in a table cell count too.
		3. [x] In doubt, the whole page as pictures, in parts like the text. Floating bars are hidden, and pictures that load late are waited for. A part has 1280 × 1900 pixels, which the present Claude and Codex models take without making them smaller, and costs about 3,100 tokens in Claude.
			- [x] Tried out with the table above: the check marks can be read
		4. [x] After a bot check the agent browser, and if only the user can help, `show_page`, as now
			- [x] Frames and pictures work there too, tried with Vivaldi 8.3 in the invisible session
			- [x] A real bot check (Geizhals, 2027-01-01): it let nobody in while Riggy had already taken hold of the page. Now Riggy waits until the website has let the page in, and a new, empty browser gets in by itself.
			- [x] Pictures, also with a minimised window: Vivaldi draws only as much as fits into its window and repeats it below, so Riggy takes pieces and joins them.
	3. [x] The text marks where a picture is missing and in which part of the pictures it is, so that the agent does not have to look through all of them.
	4. [x] Each page is loaded once and kept for 10 minutes, unless the agent asks for it anew. As pictures it is loaded once more.
	5. [x] One pause per domain for all agents, also for `browser`: 1 second between two pages by default, adjustable in the settings. A plugin can ask for more; Geizhals stays at one page at a time. If a website answers that it was asked too often, no agent gets it for 10 minutes.
	6. [x] Plugins for single domains (2027-01-01), described in [plugins.md](plugins.md)
		- [x] `read_page` uses them by itself, without extra tools. Lists come as tables, together with the addresses of their filters. A page that leads to such a portal says so in its notes.
		- [x] A plugin is a folder with a short description (domains, pause, what to wait for, click or leave out) and, if needed, JavaScript that runs only inside the page, so that it cannot reach the user's files. Own plugins lie in the settings folder.
		- [x] The plugins are in a repository of their own, [riggy-plugins](https://github.com/Santuzius/riggy-plugins), and no part of Riggy or its releases (user, 2027-01-01): if the owner of a website wants a plugin to go, it is removed there, and every Riggy loses it with its next update. Riggy fetches them signed, like the search engine: page "Browser", by click or once a day by itself (off by default).
	7. [x] The 28 options of `render_page` are gone through one by one: what can happen by itself does, and what only a few pages need moves into plugins or to `browser`. Six are left.
	8. [x] All notes and labels in English
	9. [ ] The reader is written in Rust inside Riggy, without Node.js. The part that finds the text is JavaScript inside the page already; the rest replaces 3,800 lines of Python.
		- [x] First a trial, before anything else of this step (by Codex, 2027-01-01): 318 lines of Rust read an endless list and a simple page exactly as the present reader does. It took twice as long, since it started all of Vivaldi for every page; so the browser has to stay open between pages. Codex expects 3,500 to 5,000 lines for everything. Not tried: frames of other websites, PDFs, the other test pages.
		- [x] Built (2027-01-01), the part that works on the text by OpenCode: 74,264 comparisons with the original, all equal. All 17 test pages are read at least as completely as before, typically in 2 to 4 seconds; an endless list gives all 100 entries instead of 40, a PDF file that used to be refused opens, and all 88 check marks of the table above stand in the text.
		- [x] The browser without a window: on NixOS it comes with the package, elsewhere an installed Chrome, Chromium, Brave or Edge does it. Whoever has none of them fetches it with a click on the page "Browser" (2027-01-01), straight from Google: it is under Google's terms of service and not under a free licence, so Riggy does not pass it on. Tried out with the real download in the invisible session: ready 14 seconds after the click, then a page was read with it.
			- [ ] From the AppImage on a Debian and an Ubuntu without any browser. Ubuntu lets only programs it knows lock web pages in; the page should say so then. Riggy never starts the browser without that protection.
		- [x] Riggy starts, shows and ends the agent browser itself (2027-01-01); agent-web-renderer is no longer needed for it. The profile with the sign-ins stays where it is. Browser MCP's extension is only installed if Browser MCP is switched on; where it is already, it stays.
			- [x] Tried out in the invisible session with a new Vivaldi: three agents that need it at once get one browser, minimised after 3 to 4 seconds; `riggy browse`; its end after the last page, also when Riggy was killed; a desktop without KWin.
			- [ ] With the user's own profile, and with Chrome, Edge and Brave
		- [x] agent-web-renderer has gone from Riggy with the download above. It stays for computers without Riggy, such as those with Windows.
	10. [ ] [`agent-browser`](https://github.com/vercel-labs/agent-browser) by Vercel clicks and types instead of Browser MCP: one program, without Node.js, extension and the click on "Allow"
		- [x] First a trial: Vivaldi, several agents at once, sign-ins and bot checks have to work as well as now. Otherwise Browser MCP stays.
		- Result (2027-01-01, version 0.45.1 with a new Vivaldi in an invisible session): not usable as it is. Vivaldi's new tabs do not answer at first, and `agent-browser` hangs on them for 30 seconds. With a relay that waits a second it opens pages, and two agents at once stay apart. But in a minimised window text fields stay empty although it reports "Done", each click takes 5 seconds, and pictures hang; its own `tab keep live` does not help.
		- The browser itself is able to do it: with `Emulation.setFocusEmulationEnabled`, typing and clicking over DevTools arrive in a minimised Vivaldi within milliseconds.
		- [ ] Clicking and typing by Riggy itself, over the DevTools connection that reads pages already, instead of Browser MCP: no Node.js, no extension, no click on "Allow" (user, 2027-01-01)
			- [x] The agent gets a list of what can be used, not HTML: first the text of a page with the number of its fields and buttons, then the list when it wants to click, then only what has changed. Screenshots and points in them come last. Two studies speak for the list: [smaller models do better with it than with HTML](https://arxiv.org/html/2604.01535v1), and [agents with nothing but screenshots do clearly worse](https://arxiv.org/html/2508.13024v2).
			- [x] Tried out with a minimised Vivaldi in the invisible session: all kinds of fields, frames, web components, dragging, questions in windows of their own, new tabs, three agents at once, a React app, a map by points, and a Cloudflare check, which let it in. Browser MCP left fields empty in the user's minimised agent browser and clicked nothing there.
			- [x] KDE Plasma does not draw minimised windows, which also stopped the pictures of `read_page` in the agent browser. Now the window is open outside the screen while an agent uses it, transparent and below all others.
			- [x] Browser MCP can still be chosen in the settings file (`use_browser_mcp`).
			- [ ] Used for a while by the user's agents in their real agent browser. Then Browser MCP goes, with its extension and everything that ties it to the agent browser.
	11. [ ] The agents' own web tools can be switched off in the setup and the settings, so that only one tool per job is left: `WebSearch` and `WebFetch` [in Claude Code](https://code.claude.com/docs/en/permissions), `web_search` [in Codex](https://learn.chatgpt.com/docs/config-file/config-reference). Only if agents do not keep to the rule to use Riggy's (14.8); that is to be seen first (user, 2027-01-01).
16. [ ] **Library of skills**: `riggy-library`
	1. [ ] A trial first: do Claude Code and Codex load the skills that the instructions name, at the beginning and after compacting? Since 13.4 those that always apply stand in the rules, so it only concerns the others and agents without such a section.
	2. [x] One tool, `load_skills`, returns the texts of one or more skills and says where their files lie. The instructions name the skills that are always needed and describe every other one in a line.
	3. [x] One set for every agent (`temp-files-management`, `do-not-reinvent-the-wheel`) and one more for each agent (Claude Code: `common-sense-communication`). Built with 13.4, where the skills that always apply come into the rules of the agent.
	4. [ ] Skills stay folders with a `SKILL.md`. The user names a folder on the computer (built), or the address of a Git repository.
	5. [ ] Agents that know the [official extension for skills](https://modelcontextprotocol.io/extensions/skills/overview) get them this way too. Claude Code does, but [not the Agent SDK](https://code.claude.com/docs/en/mcp), on which the Claude agent in Zed is built, and for Codex it is an [open request](https://github.com/openai/codex/issues/48000). So the tool is the way that works everywhere.
	6. [ ] Agents neither look for skills on the internet nor install any. Riggy shows the user the text of a new skill, keeps exactly this version and asks again when it changes. The reason: [over 9,000 fake skills](https://thehackernews.com/2026/12/nearly-5000-fake-ai-agent-skills-flood.html) on skills.sh were made to steal passwords, and [all three scanners](https://blog.trailofbits.com/2026/06/03/the-sorry-state-of-skill-distribution/) there could be bypassed.
	7. [ ] No marketplace is built in. Whoever wants [Agensi](https://www.agensi.io/llms.txt) (a sign-in, partly paid skills, always in their latest version) adds its own MCP server to the agent.
	8. [x] Skills in the library are taken out of the agents' own folders, so that none is loaded twice. Riggy has a folder of its own for them, `~/.config/riggy/skills`, which is the default from 0.17.0 on.
17. [ ] **Virtual desktop**: `riggy-desktop`
	1. [ ] An agent starts programs with windows, clicks, types and looks at them without touching the user's screen. The scripts with which Riggy is tested do this already, but they are no part of Riggy.
	2. [ ] [`agent-kwin`](https://github.com/isac322/agent-kwin) behind it instead of an own one. It does the same as a finished MCP server (MIT licence, one program of 5 MB) and needs KDE Plasma 6.
		- [x] Tried on 2027-01-01 with version 1.1.0: KCalc worked by its list of controls, by clicks and by keys, on two invisible desktops at once. First picture after 1.3 seconds, a click takes 0.05 seconds, 234 MB of memory with KCalc. On NixOS it has to be started directly, not through `steam-run`.
	3. [ ] One desktop per agent, without sound, which ends with its agent
	4. [ ] The setup says that it is no protection: programs on it can reach the user's files and the network.
	5. [ ] Afterwards the test session in `temp/2026-12-24_trials/` goes (user, 2027-01-01): Riggy itself is then tested on such a desktop.
18. [ ] **Shipping**
	1. [ ] Three packs: program, avatar, room. A build without the room offers only the mascot.
	2. [ ] AppImage built in an Ubuntu container as in Syncative (`appimage/`, `scripts/build-appimage.sh`): core, view, speech server, search engine, reader. The MCP servers are available as commands.
		- [x] Core, view and speech server
		- [x] SearXNG is not part of it: Riggy fetches it when the user wants it (step 14.4)
		- [ ] The reader as part of the core. So far it is installed apart from Riggy with `uv tool install`, on NixOS too.
	3. [ ] Riggy in parts (idea of the user): one program that fetches its other parts itself, instead of separate packages to install
		- [ ] The AppImage holds core, speech server, view and room. Setup and settings are drawn by the view, so it cannot be left out. The room takes up about half of the AppImage today and stays in it for now (user, 2026-12-31); whether it becomes a part of its own is decided later.
		- [ ] Fetched when the user switches the feature on, and updated apart from Riggy: search engine (built), plugins for websites (built), voice model (built).
		- [ ] Riggy names a new version and what changed; the user updates with one click or lets it happen by itself. The version before stays, to go back to if the new one does not start. Without the user's consent Riggy asks nobody for updates.
		- [ ] Riggy accepts only parts with its own signature, and never an older version than the present one, except when the user goes back.
	4. [ ] `CREDITS.md` and the About page: the four CC BY models, the room, Godot, Rust crates, Qwen3-TTS, and from steps 14 to 17 SearXNG, Python and what else is shipped then.
	5. [x] Nix: package from the released AppImage as in Syncative (`nix/package-bin.nix`). The module no longer runs the speech server as a service.
	6. [ ] New README with screenshots and setup, first about what Riggy does for agents, then about the mascot
		- [x] `doc/release.md` and release script, as in Syncative
	7. [ ] First full release. Until then only pre-releases, from 0.2.0 on.
	8. [x] Another agent goes through the terms of everything that Riggy's tools use (user, 2027-01-01), once the pre-release with the new web tools is installed (user, 2027-01-01): they make the work easier, and it shows whether another agent gets along with them and follows their instructions. Search engines, websites with plugins, Google's browser, VPN providers. With the exact passages and their addresses, so that they can be checked.
		- [x] Codex read the terms of 25 services. Mojeek, Startpage and Yahoo do not allow programs or want to be asked first; they stay off from the start. The plugin for Recruitee uses an interface that is documented as needing a key.
		- [x] Google: SearXNG asks the search element of another website (`CX` in its `google_cse.py`). The terms with "no automated queries" address whoever runs such an element, and that is neither Riggy nor its user. What counts for the user are Google's general terms, which forbid automated access against `robots.txt`, and that of `cse.google.com` allows nearly nothing. SearXNG has this engine on from the start, as Riggy has.
19. [ ] **The user's VPN for every tool of Riggy** (user, 2027-01-01), before 0.17.0
	1. [x] [wireproxy](https://github.com/windtf/wireproxy) comes with Riggy and connects with a WireGuard file, which the user downloads from Proton or another provider. Only Riggy's tools go through it, not the whole computer as with Proton's own programs.
	2. [x] Page "VPN": "Ask me" (default), "When blocked" or "Always". With "Always" nothing falls back to the usual connection.
	3. [x] Several files: if one is blocked, broken or expired, the next is tried. Only when none helps does the agent say so and ask for its own search.
	4. [x] Reading pages, for each website on its own. For an hour Riggy remembers which ways a website has blocked. A website that only asks to slow down is waited for.
		- [x] Order: directly, then through each VPN, then in the agent browser. With "Always" only the VPNs, and the agent browser only if an agent asks for it and the user has named the website (19.5).
		- [x] Each page is already in a context of its own, and [such a context can have its own proxy](https://chromedevtools.github.io/devtools-protocol/tot/Target/#method-createBrowserContext). Chromium [knows no password for SOCKS 5](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md). wireproxy's HTTP proxy takes one, but leaves connections to websites that do not exist open without an answer. So Riggy opens a port of its own for the browser, lets in only programs of the same user, and tells wireproxy the password.
		- [x] What Riggy fetches itself, such as PDF files and a website's own Markdown, goes the same way as the page.
		- [x] WebRTC told websites the real address past the VPN; the browser for reading is now started without that.
		- [ ] Seen in use: a website that really blocks this computer, and an agent that asks first
	5. [x] The agent browser with the user's sign-ins only for websites that the user names, never by itself: a sign-in from another country can look like a stolen account.
		- [x] One browser has one profile, so a context of its own would lose the sign-ins. A [PAC script](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md) chooses the proxy by website, and needs no password at Riggy's own port. The browser can outlive Riggy, so the port is remembered. Another list counts from the browser's next start.
		- [x] Each named website has a VPN of its own, chosen by the user (user, 2027-01-01), and never another one: an account should not change its country by itself. If that VPN does not work, the website does not load.
		- [x] A second lock: if the script fails, Chromium goes directly (found by Codex, seen with Vivaldi 8.3). `--host-resolver-rules` hides the named websites from the direct way, then they do not load at all.
		- [x] Tried out with Vivaldi, an empty profile and two countries (2027-01-01): the named website through its VPN, another one directly; without Riggy the named one does not load; after a restart of Riggy it does again; another VPN counts at once.
		- [ ] Seen in use with a real sign-in
	6. [ ] Later tools too, such as papers from arXiv
	7. [x] Proton's free plan allows several connections at once: tried with three countries (2027-01-01).
	8. [x] Review of 19.1 to 19.4 by Codex (user, 2027-01-01): 12 findings, one of them about something that was never released. Fixed by Codex as well:
		- [x] "Always" without a file lets nothing out; now it falls back to the usual connection
		- [x] "Always" and a page in the user's own network: what it loads from the internet goes through a VPN or not at all
		- [x] Smaller ones: variables for exceptions from proxies, who listens before the password is told, rights of the files with the password, a limit for connections, and whether "too many requests" is remembered
		- [x] A page that refuses on every way is tried in the agent browser at last, except with "Always"
		- Kept: a search engine that says "too many requests" is asked through the next VPN, since that was the reason for the VPN

## Late game

- [ ] A common window instead of the room (user, 2027-01-01): an ordinary interface in which the mascots are the avatars of their agents, as Riggy is in the settings window today
	- Godot or iced: Godot recommended, since the mascots are Godot models with shaders and animations of their own; iced could show them only as recorded pictures. The settings window can grow into it. (suggestion)
	- Waits until a pre-release with all the tools is installed (user, 2027-01-01)
	- [ ] What it shows is still to be discussed, also whether the room then leaves the program (about half of the AppImage).

In descending priority:

1. [ ] Several agents at the same time, beyond the simple version of step 13
	1. [ ] One Riggy per session instead of one per agent program; places for the first three, see the corrections before step 8
		- [ ] Mascot mode: a setting in the tray menu and in the settings window, either one mascot per agent, as in step 13, or one mascot that takes on the colour of the agent it shows
	2. [ ] Riggy as [ACP proxy](https://agentclientprotocol.com/rfds/proxy-chains) between Zed and the agents: exact states without the agent's help
	3. [ ] Agents send each other messages like a user, through `riggy-mcp`, which marks them as coming from an agent and not from the user; visible to the user and with a limit against endless loops
		- [ ] A task board (user, 2026-12-31): employers put tasks on it and employees accept them; perhaps visible for the user as a Kanban board
	4. [ ] "Speaking" and "brainstorming" animations in pairs and groups
	5. [ ] Context of the agents, through the ACP proxy
		- [ ] Show how full the context of each agent is, as the Zed editor does, for the user and for a main agent ([`usage_update`](https://agentclientprotocol.com/rfds/session-usage))
		- [ ] Another choice for "Compacting", by the agent: instead of suggesting it, the agent calls a tool of `riggy-mcp`. Riggy sends `/compact` into that agent's own chat once its turn is over, the same way as messages between agents, and then a message to go on. Off by default; to be tried out whether agents think of it. Claude Code does not let the model [call `/compact` itself](https://code.claude.com/docs/en/skills).
			- Open: a smallest number of tokens in the context before an agent may compact, or the agents decide on their own. Riggy would know the number the same way as the Zed editor (point above).
		- [ ] A main agent can have the contexts of its subordinate agents compacted at a good moment ([`compaction_update`](https://agentclientprotocol.com/rfds/session-compaction) reports the result)
	6. [ ] Limits of the subscriptions, optional like the context
		- [ ] Show how much of each limit is used and when it resets, for the user and for a main agent, through the ACP proxy ([`quota/status`](https://agentclientprotocol.com/rfds/quotas-and-limits), still a draft). Where an agent does not send it: [`account/rateLimits/read`](https://developers.openai.com/codex/app-server) of Codex, [`rate_limits`](https://code.claude.com/docs/en/statusline) in the status line of Claude Code. Hooks only tell that a limit was hit ([`StopFailure`](https://code.claude.com/docs/en/hooks)), not how much is left.
		- [ ] Compact in time: at 95 % of a limit (default for the $20 plans of Claude and Codex, adjustable) the agent compacts its context while there is still room for it, then the main agent or the user is told which limit it is and when it resets.
		- [ ] Switch "Continue with another provider", off by default: after compacting, Riggy's main session goes on with another agent that has not hit its limit. Riggy hands over the summary of the compaction in an automatic message, without a language model; an agent that reports no summary writes one before.
	7. [ ] Shared compactions (user, 2026-12-31): agents compact by rules set in Riggy and store the summary there through MCP, so that another agent or a later session can load it. A first part is the handover in step 13.6.
		- Reason: Codex shows no summary. In its session log the summary is encrypted, and OpenAI calls it [opaque and not intended to be human-interpretable](https://developers.openai.com/api/docs/guides/compaction). The messages before it stay readable in the log.
		- Claude Code hands its summary to a [`PostCompact` hook](https://code.claude.com/docs/en/hooks) (`compact_summary`). Codex would write a readable one through a tool of Riggy before it compacts. (suggestion)
		- [ ] Calculate what is cheaper (user): one compaction prompt of our own for all agents, perhaps taken from OpenCode or Pi, or the compaction of each agent. The cache decides: Claude Code's request for the summary repeats the conversation and [reads it from the cache while that is warm](https://code.claude.com/docs/en/prompt-caching). A prompt of our own should do the same if the agent itself answers it as its next turn; another model would have to read everything anew. (to be checked by measuring)
		- [ ] Try [deja-vu](https://vshulcz.github.io/deja-vu/) before building a store: it reads the session logs the agents already keep. (suggestion)
	8. [ ] "Initializing": as soon as the user sends a message, Riggy shows a loading ring (short segments that light up one after the other) until the first `speak`, without voice or bubble; the room's monitor says "Initializing". Perhaps later (user, 2026-12-31).
		- Tried out with Claude Code 2.1.355: a [hook](https://code.claude.com/docs/en/hooks) of the type `mcp_tool` on `UserPromptSubmit` calls a tool of the agent's own `riggy-mcp`, even one that is missing in `tools/list`, about a second before the tool search. It needs an entry in the user's `~/.claude/settings.json`, which the settings page for agents would offer to copy.
		- An agent that works or waits keeps its state, since the hook also fires when a background agent reports. Without a `speak` Riggy is idle after about a minute, and it does not wake up from this.
2. [ ] Roles in the GUI
	1. [ ] Agent, role and a simplified avatar in its colours on the linked monitor, e.g. "Codex, reviewer"
	2. [ ] Suggestions from the [Artificial Analysis API](https://artificialanalysis.ai/data-api/docs): own key of the user, 100 requests per day in the free plan, source must be named
3. [ ] Tools of other MCP servers, such as arXiv, through `riggy-library`, so that they too are set up only once. It would save no context, since Claude Code and Codex load tool descriptions only when they need them.
4. [ ] More environments with their own interactions
	1. [ ] ["Neon Room" by heimerdinger on RenderHub](https://www.renderhub.com/heimerdinger/neon-room), derived by script as well, with a book to scan and a light chain to switch
		- [ ] Downloaded by hand; `location neon room.zip`, SHA-256 `b7674be7a6a906ca0fdc058a62c194ec44afcb1829c063881c6ec37c3e4f983c`
		- [ ] Russian names of objects, materials and images to English
		- [ ] From 1.55 million to at most 0.5 million triangles, the 764 objects joined by material; new texture coordinates for the six desk monitors, whose text is mirrored; main camera as in the reference picture
		- [ ] Decision of the user about a public release: the [licence](https://www.renderhub.com/info/3d-content-licensing) allows it, but the author recommends personal, non-commercial and fan projects only, because the origin of some objects is no longer known. Credit: "Scene by Heimerdinger".
5. [ ] Humanoid avatars with proper base bodies and animations, behind `AvatarRig`

Priority still open:

- [ ] Any program on a monitor of the room, for example from the virtual desktop of step 17
- [ ] Reduced Android version
	- [ ] with remote control of the desktop Riggy

## Default colours

| Setting | Value |
|---|---|
| Hologram | `#F67400`, strength 1.0 |
| Lights on the body | colour of the hologram, strength 1.0 |
| Body: primary paint, eyelids | `#212121` |
| Body: secondary paint | `#763613` |
| Nozzles, dark stripes | `#0C0C0C` |
| Camera focus scale | colour of the hologram |
| Eyelid arrows, fixed focus index, stickers, valve, nozzle markings, light stripes | `#FA9708` |
| Plain eyelids, stripes, nozzles | off |

## States

| State | Set by | Riggy | Linked monitor |
|---|---|---|---|
| Idle | Riggy, 30 seconds after `done`, `question` or `plan`, or without an agent | floats, looks around; a small tick, question mark or sheet stays in the corner of its hologram | the state and the last message, without an agent Riggy's ring |
| Speaking | Riggy, while sound plays | turns to the user; ring and ray follow the voice | the state and the last message |
| `working` | agent | "thinking" movements, a slideshow of code, diagrams and networks as hologram | the state and the last message |
| `waiting` | agent | shows a clock, then is idle with a small clock, then plays with itself | the state and the last message |
| `question` | agent | turns to the user and waits | the state and the last message |
| `plan` | agent | as with `question` | the state and the last message |
| `done` | agent | short nod, then as idle | the state and the last message |

## Verification

- **Every commit:** `cargo fmt --check`, clippy, `cargo test --workspace`, headless Godot import.
- **Conversation without Godot (step 4):** a scripted MCP client and a fake speech server run through working, question and done; the test compares the events and the exact text sent to the speech server.
- **Pronunciation (step 4):** test tables, then 20 sentences per language by ear with the user.
- **Mascot (step 6):** in an invisible KWin session: zoom from smallest to largest and back, no picture has Riggy at its edge; window hints and a click on the window underneath are checked. Then on the real desktop with both screens.
- **Room and states (steps 7 and 8):** pictures of every state in both formats for approval; memory and frame rate against the targets of step 2.
- **Browser (step 10):** an agent opens a page behind a sign-in and calls `show_page`, the window comes to the front, the user signs in, the agent reads the page, the tab closes. Reading alone never brings a window to the front.
- **Toolbox (step 12):** a scripted MCP client goes through every server, switched on and off. Switched off, a server offers nothing, and no program runs behind it.
- **Two agents (step 13):** Claude Code and Codex work and speak at the same time. Every message and state reaches the right session, and Codex does not ask before `speak`.
- **Search (step 14):** the same 20 searches in Riggy and in the setup used so far, in German and English, with and without `site:`.
- **Reading (step 15):** the 17 test pages of `compare`, and the table with the 88 check marks, which the numbers have to report. Two agents on the same domain: at least 1 second between their pages.
- **Library (step 16):** ten new sessions of each agent, and each one loads its skills before it begins and again after compacting.
- **Virtual desktop (step 17):** an agent uses a program with a window while nothing changes on the user's screen; afterwards nothing is left running.
- **AppImage (step 18):** starts on NixOS and in Ubuntu, Debian and Fedora containers; after quitting, no speech server, search engine or browser is left running.

## Needed from the user

- Step 13: Codex installed and signed in, then everyday work with both agents.
- Steps 14 and 15: switching over the present setup. The containers for SearXNG and fetcher end, the one for arXiv stays, and the instructions and skills that name the tools used so far are rewritten.
- Step 16: which skill belongs to which set.
- Step 18: publishing the release.
