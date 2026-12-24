# Architecture

Riggy consists of two programs. `riggy` is the core: it talks to the agents, speaks and sits in the tray. `riggy-view` is a Godot program that shows Riggy on the desktop or in a room. This page is binding: code that does not fit it is changed, not excepted. What is already built and what comes next is in the [plan](plan.md).

## Processes

```text
agents (Claude Code, Codex, …)
   │  one riggy-mcp per agent
   ▼
riggy (core) ──┬── tray icon
   │           ├── speech server (child process)
   │           └── virtual screen with Vivaldi (child processes)
   │  riggy.sock: events out, requests in (JSON lines, versioned)
   ▼
riggy-view (Godot): desktop mascot | room 16:9 | room 9:16
```

- **The core runs without a view.** Speech, tray and agent browser keep working while no view is open. At most one view runs at a time.
- **A view can be closed or crash at any time.** Closing it frees its video memory. The core plays all sound itself and sends the view only what it needs to move Riggy.
- **Child processes end with the core**, even if it crashes. Nothing Riggy started is left running after it quits.
- **The core decides, the view shows.** A view holds no state that would be missed after a restart. What the user does in it (a setting, a click on a monitor) goes to the core as a request and comes back as an event.

## Layers

Each layer is a crate of its own in `crates/`, so a use that is not listed here does not compile:

| Layer | Holds | May use |
|---|---|---|
| `domain` | types, state rules, port traits, the messages between the processes; no I/O | nothing |
| `services` | use cases: agent sessions, speech queue, pronunciation, settings, setup, monitor assignment | `domain` |
| `infrastructure` | adapters behind the ports: speech server, sound, files, downloads, autostart, view process, virtual screen, browser | `domain` |
| `inbound` | what calls Riggy from outside: MCP server, socket, tray, command line | `domain`, `services` |
| `view` | the Godot extension: windows, avatar, room, monitors, GUI | `domain`; its start-up module also `infrastructure` |
| `app` | start-up of the program `riggy` | all |

- Adapters are chosen only where a process starts: `app/src/main.rs` and `view/src/start.rs`. A test fails if any other file in `view` names an adapter. There are no further exceptions.
- Services know ports, never adapters, so their tests run with fakes.
- Godot nodes hold no rules. They show what the core reports and send requests.

## Gaps left open on purpose

Each gap is a trait or a manifest without unused code behind it:

| Gap | Now | Later |
|---|---|---|
| `AvatarRig` (mood, gaze, voice, colours; no drone terms) | drone | humanoids |
| Agent sessions with ID, name, role, avatar and monitor | one Riggy shows the latest session | one Riggy per agent |
| `AgentEvents` | `speak` tool of the MCP server | ACP proxy, hooks |
| Environment manifest (cameras, monitors, spots, lights) | neon room, placeholder room | more rooms |
| `ScreenSource` (picture out, input in) | virtual screen with Vivaldi | any program |
| `CoreLink` | socket | same process on Android |

## Where things go

| Task | Place |
|---|---|
| A new state of Riggy | rule in `domain`, movement and monitor content in Godot files, instruction for the agents in the MCP server |
| A new setting | type and default in `domain`, storage in `services`, control in the settings scene; the tray only gets it if it is needed daily |
| A new way for agents to reach Riggy | adapter in `inbound` behind `AgentEvents` |
| Another speech server or browser | adapter in `infrastructure` behind the existing port |
| How something looks or moves | Godot scene, shader or animation, not Rust |
