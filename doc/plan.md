# Plan

Riggy is a collection of features for AI agents ("QoX": quality of life, information and experience), set up and controlled in one place and fit for almost every agent. The mascot and the window are features like the others, and the user chooses them.

- This page holds only what is open. A finished point is removed in the commit that finishes it. What lasts of it goes into "Decisions" or the other pages of `doc/`.
- The finished steps of the rebuild are in the [last full version](https://github.com/Santuzius/riggy/blob/94181ae/doc/plan.md) of this page. Step numbers in older commits mean that version.
- *(suggestion)* marks an idea of Claude that the user has not agreed to yet.

## Next, in this order

1. [ ] **The common window**: an ordinary interface in which the mascots are the avatars of their agents. First it is discussed what it shows; most of the later ideas need it.
	- In Rust and Godot, grown out of the settings window. Layout agreed with the user on 2027-01-02:
		- Look: light and dark, similar to Syncative: flat greys, thin borders, small corners
		- Sidebar: "Collective" (or "Overview" while `riggy-agents` is off), then each agent with its tray icon and its state; at the bottom adding an agent, settings and About
		- Collective: a compact chat of all agents with timestamps and their tray icons; every message can be marked and copied
		- Page of an agent: its Riggy in the middle, tabs at the bottom: Riggy (a plain icon of ring and dot), messages, … , voice, look. The accents of the window take on the main colour of the chosen agent.
		- Grey accents for the Collective; "Repeat", "Hide" and "Sleep" at the top right of an agent, "Speech" and "Hide all" for all; notes in the chat on handed-out tasks; the settings open in place of the sidebar with an arrow back (suggestion)
		- "Add agent" is there only while a supported agent is missing.
		- Messages are saved on this computer: off, until the next day, 7, 14 or 30 days. 30 days is the default and recommended; the setup asks too.
		- Without agents the sidebar has only "Overview" and "Add agent", and the page says what to do next. Agents that have only other servers, such as the search, are in the sidebar, and the page says that they write here once "Speaking" is on, with a button for that. (suggestion)
	- Steps, each with its tests and a commit:
		1. [ ] **History in the core.** Domain: `history.rs` with an entry (number, time, name of the agent, and either a text with language and state, or a task handed to an employee) and the intervals; `[messages] keep` in the settings with its own `Change`. Services: entries come from `spoke`, `shows` and, through a new method of `AgentEvents`, from `send_task`; not from what the user lets Riggy say. Infrastructure: one JSON line per entry in `messages.jsonl` in the state folder, readable only for the user; old ones go at the start and while Riggy runs; "off" deletes the file and keeps the chat until Riggy ends. The time of day comes from the crate `jiff`. The settings window gets the whole history when it joins, and each new entry as an event.
		2. [ ] **The look.** Both themes with the greys, borders, corners and sizes of Syncative, also for settings, setup and bubbles; icons from Tabler (MIT, into `CREDITS.md` and "About"); accents that take on a colour while Riggy runs.
		3. [ ] **The frame.** Sidebar, page header with its buttons, and the settings in place of the sidebar with an arrow back. The window is called "Riggy", no longer "Riggy: Settings". Which page is open on "Settings" in the tray and in the setup stays as it is.
		4. [ ] **The chat**, for the Collective and as the tab "Messages" of an agent: texts in a row under one name, days, marking over a part of a text, copying and hearing a message. It stays at the bottom unless the user has scrolled up, and shows older messages in portions.
		5. [ ] **The page of an agent**: Riggy live with its state and its last text, then the tabs. What the settings have for one agent moves there: voice, look and place, rules and the waiting command of Codex. "Role" comes with the roles.
		6. [ ] **The interval** in the settings and in the setup; empty pages; "Add agent"
		7. [ ] Pictures in light and dark, small and large window, with none, one and four agents; the full check; `interfaces.md` and `architecture.md`
	- [ ] Settings, for all and for each agent
	- [ ] Later in the setup: skills, with download of recommended ones, and the files with global rules (user, 2027-01-02)
	- [ ] A button that enters or removes recommended permissions for Antigravity and OpenCode, whose own are stricter than those of Claude Code and Codex, with a warning (user, 2027-01-02)
	- [ ] Agents: watching them, managing them, giving them roles, e.g. "Codex, reviewer". Each agent program has one role, as it has one Riggy; "employer" and "employee" are the first two.
	- [ ] Plots
	- [ ] Characteristics of the models and suggestions for roles from the [Artificial Analysis API](https://artificialanalysis.ai/data-api/docs): own key of the user, 100 requests per day in the free plan, source must be named
	- [ ] Which of the ideas under "Later" come with it
2. [ ] **Pre-release** with the window, after the user's approval

## To be seen in use

- [ ] Codex as an employee: answers the user first, asks for bot checks, and its texts are spoken to the end
- [ ] Claude Code and Codex search with Riggy and not with their own search. Only if they do not: a switch in the settings that turns off `WebSearch` and `WebFetch` [in Claude Code](https://code.claude.com/docs/en/permissions) and `web_search` [in Codex](https://learn.chatgpt.com/docs/config-file/config-reference).
- [ ] Codex speaks only once when it waits for tasks, and writes how to let it wait again
- [ ] Employees wait without asking their model, and suggest compacting between the parts of a task
- [ ] How well DeepSeek in OpenCode does real tasks, and how much of the main agent's limit that saves
- [ ] Scientific search, built into 0.18.0. Then the container for arXiv ends, and the skill `sci-text-research` names Riggy's way instead.
- [ ] VPN: an agent asks first, then searches or reads a website that really blocks this computer; a real sign-in through a VPN
- [ ] Clicking and typing by Riggy itself in the user's agent browser. Then Browser MCP goes, with its extension and everything that belongs to it.
- [ ] The agent browser with Chrome, Edge and Brave
- [ ] Claude Code and Codex load the skills that the instructions name, at the beginning and after compacting
- [ ] The AppImage on another distribution: VPN, and the browser for reading on a Debian and an Ubuntu without any browser. Ubuntu lets only programs it knows lock web pages in; the page should say so then. Riggy never starts the browser without that protection.
- [ ] Google Antigravity with Riggy in Zed: speaking, tools, and waiting for a task for hours
- [ ] Programs with windows: whether agents use their own desktop and keep clicking for the end; with GTK, Electron and a browser, and on another distribution with KDE Plasma 6
- [ ] Windows, macOS and GNOME

## Before the first full release

- [ ] Riggy in parts: one program that fetches its other parts itself when the user switches a feature on. Search engine, plugins, voice model and browser for reading are built.
	- [ ] Riggy names a new version and what changed; the user updates with one click or lets it happen by itself. The version before stays, to go back to if the new one does not start. Without the user's consent Riggy asks nobody for updates.
	- [ ] Riggy accepts only parts with its own signature, and never an older version than the present one, except when the user goes back.
- [ ] Skills from the address of a Git repository. Riggy shows the user the text of a new skill, keeps exactly this version and asks again when it changes.
- [ ] Plugins for websites can be chosen one by one, for example only Geizhals (user, 2027-01-01)
- [ ] PubMed: show NCBI's disclaimer and copyright notice, which its [rules for software](terms.md#search-engines) ask for
- [ ] `CREDITS.md` and the About page complete: models, Godot, Rust crates, Qwen3-TTS, SearXNG, Python and what else is shipped
- [ ] New README with screenshots and setup, first about what Riggy does for agents, then about the mascot
- [ ] Review of the whole code (suggestion)
- [ ] First full release

Small points:

- [ ] OpenCode 2.7.0 hung in the middle of a task, at "Run Command", while it answered in a new thread. The command had ended after 37 seconds without an error, and OpenCode then never asked its model again. Riggy only noticed the silence, after 20 minutes. To be investigated.
- [ ] If no Riggy runs yet, the one that Codex starts lacks the variables of the desktop (`DISPLAY`, `WAYLAND_DISPLAY` …) and cannot show itself. No problem as long as Riggy starts at sign-in.
- [ ] Codex as the employer waits within its turn; `riggy hold-codex` could hold it until a report comes. (suggestion)
- [ ] [agent-web-renderer](https://github.com/Santuzius/agent-web-renderer), for computers without Riggy: trial on Windows with Edge by the user, then the branch `installed-browser` into `main`. The branch stays, as released versions of Riggy link to it.
- [ ] The old browser profile in `~/.config/agent-browser/` is deleted once the user has checked the sign-ins in the new one.

## Later

In descending priority; most of it appears in the common window.

1. [ ] One Riggy and one role per session instead of one per agent program, so that one Codex develops while another reviews. Not before one per program works well: several threads, models and mascots at once are hard to manage (user, 2027-01-01).
	- [ ] Mascot mode: either one mascot per agent, or one that takes on the colour of the agent it shows
2. [ ] Riggy as [ACP proxy](https://agentclientprotocol.com/rfds/proxy-chains) between Zed and the agents: exact states without the agent's help
3. [ ] Agents send each other messages like a user, marked as coming from an agent, visible to the user and with a limit against endless loops
	- [ ] A task board: employers put tasks on it and employees accept them; perhaps visible for the user as a Kanban board
4. [ ] "Speaking" and "brainstorming" animations in pairs and groups
5. [ ] Context of the agents, through the ACP proxy
	- [ ] How full it is, for the user and for a main agent ([`usage_update`](https://agentclientprotocol.com/rfds/session-usage))
	- [ ] Compaction by the agent, off by default: it calls a tool of Riggy, which sends `/compact` into its chat once its turn is over, and then a message to go on. Claude Code does not let the model [call `/compact` itself](https://code.claude.com/docs/en/skills). Open: a smallest number of tokens before an agent may compact, or the agents decide on their own.
	- [ ] A main agent can have the contexts of its employees compacted ([`compaction_update`](https://agentclientprotocol.com/rfds/session-compaction) reports the result).
6. [ ] Limits of the subscriptions, optional
	- [ ] How much of each is used and when it resets ([`quota/status`](https://agentclientprotocol.com/rfds/quotas-and-limits), still a draft). Otherwise [`account/rateLimits/read`](https://developers.openai.com/codex/app-server) of Codex and [`rate_limits`](https://code.claude.com/docs/en/statusline) in the status line of Claude Code. Hooks only tell that a limit was hit ([`StopFailure`](https://code.claude.com/docs/en/hooks)).
	- [ ] Compact in time: at 95 % of a limit (adjustable) the agent compacts while there is still room for it, then the main agent or the user is told which limit it is and when it resets.
	- [ ] Switch "Continue with another provider", off by default: after compacting, the main session goes on with another agent. Riggy hands over the summary without a language model; an agent that reports none writes one before.
7. [ ] Shared compactions: agents compact by rules set in Riggy and store the summary there, so that another agent or a later session can load it, also to hand over the whole present work
	- Codex shows no summary: OpenAI calls it [opaque and not intended to be human-interpretable](https://developers.openai.com/api/docs/guides/compaction). It would write a readable one through a tool of Riggy before it compacts (suggestion). Claude Code hands its summary to a [`PostCompact` hook](https://code.claude.com/docs/en/hooks).
	- [ ] Calculate what is cheaper: one compaction prompt of our own for all agents, or the compaction of each agent. The cache decides: Claude Code [reads the conversation from it while it is warm](https://code.claude.com/docs/en/prompt-caching); another model would have to read everything anew.
	- [ ] Try [deja-vu](https://vshulcz.github.io/deja-vu/) before building a store: it reads the session logs the agents already keep. (suggestion)
8. [ ] "Initializing": a loading ring from the user's message until the first `speak`, without voice or bubble. Perhaps.
	- Tried out with Claude Code 2.1.355: a [hook](https://code.claude.com/docs/en/hooks) of the type `mcp_tool` on `UserPromptSubmit` calls a tool of the agent's own server about a second before the tool search. It needs an entry in `~/.claude/settings.json`. An agent that works or waits has to keep its state, since the hook also fires when a background agent reports.
9. [ ] Tools of other MCP servers through `riggy-library`, so that they too are set up only once. It would save no context, since Claude Code and Codex load tool descriptions only when they need them.
10. [ ] Humanoid avatars with proper base bodies and animations, behind `AvatarRig`
11. [ ] A button on Antigravity's tab under "Agents" that lets it use Riggy's tools without asking each time, as it does by default even on "Auto". It enters only rules for Riggy's own servers and its waiting command into [`permissions`](https://antigravity.google/docs/permissions/?tab=cli) of `~/.gemini/antigravity-cli/settings.json`, and takes them out again. Claude Code and Codex do not need it.

Priority open: a reduced Android version, with remote control of the Riggy on the desktop.

Only if the room comes back:

- The Riggy of the third agent in a square on the console monitor, as in a video call; a planet in the corner of the window bay; any program on a monitor, for example from the virtual desktop
- ["Neon Room" by heimerdinger](https://www.renderhub.com/heimerdinger/neon-room) as a second one. What has to be done to it is in the last full version of this page, linked above.

## Decisions

Engine and processes; the details are in [Architecture](architecture.md):

- **MCP servers only** connect agents, for skills too, since almost every agent understands them. What only single programs offer (hooks, ACP) comes later, except the command that lets Codex wait.
- **One small server per job**, all from one program, each with a switch: `riggy`, `riggy-search`, `riggy-browser`, `riggy-library`, `riggy-agents`, `riggy-desktop`. Claude Code takes [4,096 characters](https://code.claude.com/docs/en/mcp) of instructions from each.
- **The tools run in the core**, once for all agents: one search engine, one reader, one browser, one pause per domain.
- **Godot 4.7** with the Mobile renderer, for the settings too; **Rust** through godot-rust, no GDScript. Android support of godot-rust is experimental.
- **X11 mode** (Xwayland) for the mascots: in Wayland mode Godot has no click-through, no "keep above" and no positioning ([DisplayServer](https://docs.godotengine.org/en/4.7/classes/class_displayserver.html)).
- **The [guided setup](interfaces.md#the-guided-setup)** is the first part of the common window (user, 2027-01-02). It has no button that accepts all recommended settings at once, since what reaches far, such as the desktops for agents, should not go through unread. Zed comes first and is recommended, since one entry there counts for all agents in it.
- **No room for now** (user, 2027-01-01): it cost much work and made little easier. It may come back; branch `archive/room` and tag `room-2027-01` keep it.
- **The avatar is in this repository** under CC BY 4.0, which [forbids technical locks](https://creativecommons.org/licenses/by/4.0/legalcode.txt), so it is never encrypted. Raw files whose licence forbids passing them on never come into it.

Search, pages and VPN:

- **Google and DuckDuckGo** are on from the start, Qwant can be switched on. All that are on are asked every time, and one that blocks goes through the VPN if the user allows it (user, 2027-01-02). Yandex never.
- **Engines with a warning** (user, 2027-01-01): Mojeek, Startpage, Yahoo, Google Scholar, Semantic Scholar and PubMed are off until the user switches them on, each with a note of [what speaks against it](interfaces.md#for-agents-search). The user also chooses the one way for each, directly or through one of their VPNs: that protects their address and gets around no block.
- **No Brave:** it [hides most of its addresses from programs](https://github.com/searxng/searxng/issues/6967). It can come back if [SearXNG's answer](https://github.com/searxng/searxng/pull/7035) does.
- **No Bing:** tried on 2027-01-01, three searches returned nothing on the topic, and [others report the same](https://github.com/searxng/searxng/issues/6937). It can come back if SearXNG finds an answer.
- **Terms** of the agents, search engines and VPN were read on 2027-01-01; what follows from them is in [Terms of use](terms.md). Google stays on although its terms are unclear, as in SearXNG itself.
- **Plugins for websites** stay in [their own repository](https://github.com/Santuzius/riggy-plugins) and out of Riggy's releases, so that one can be removed for everybody if a website's owner wants that.
- **Papers** need neither a plugin nor the [arXiv server](https://github.com/blazickjp/arxiv-mcp-server) used before (user, 2027-01-01): SearXNG finds them and keeps its engines up to date, and `read_page` reads them with their formulas as LaTeX. Of 372 saved calls of that server none was for citations, alerts or BibTeX; 38 read the LaTeX source, which Riggy does not replace. arXiv [allows one request every three seconds](https://info.arxiv.org/help/api/tou.html) for all computers of a user together, so the VPN must never be a way to ask more often.
- **The browser for reading** comes straight from Google: it is not under a free licence, so Riggy does not pass it on. Vivaldi's [licence](https://vivaldi.com/privacy/vivaldi-end-user-license-agreement/) forbids distributing it, so Riggy only links to it.
- **VPN:** a website with a sign-in gets one only if the user names it, and then always the same one, since a sign-in from another country can look like a stolen account. A website that only asks to slow down is waited for.

Agents:

- **One Riggy per agent program**, and texts are spoken one after the other.
- **Employees** are started by the user in conversations of their own, where the user sees them. Not taken: Riggy starts them itself over ACP, since nobody would see them. [Channels](https://code.claude.com/docs/en/channels-reference) of Claude Code do not work in Zed.
- **Desktops for agents** come from [agent-kwin](https://github.com/isac322/agent-kwin) instead of an own program, one for each agent. Its tool for the user's own desktop is left out, so an agent cannot reach it that way.
- **Compacting** is suggested at a finished step once the context is about half full or holds about 200,000 tokens; the user decides.
- **Skills:** agents neither look for skills on the internet nor install any, and there is no marketplace: [over 9,000 fake skills](https://thehackernews.com/2026/12/nearly-5000-fake-ai-agent-skills-flood.html) on skills.sh were made to steal passwords. The [official extension for skills](https://modelcontextprotocol.io/extensions/skills/overview) does not reach the Claude agent in Zed or [Codex](https://github.com/openai/codex/issues/48000) yet, so a tool loads them.
