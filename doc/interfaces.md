# Interfaces

How agents, users and other programs reach Riggy.

Each of the six servers below has a switch in the settings, kept as `speaking`, `browsing`, `searching`, `library`, `delegating` and `desktop` under `[servers]` in `settings.toml`. A new Riggy has all of them off until the user switches them on; where the file does not name a switch, as after an update from 0.13, `speaking` and `browsing` are on, the others off. A server that is switched off lists no tools, gives no instructions and lets go of its programs; tabs that agents have opened are closed. The agents' entries can stay. Connected agents get `notifications/tools/list_changed` at once, but not all of them follow it: Codex sees the change in its next session. Instructions come only when an agent starts.

## For agents: the voice
`riggy mcp` is an MCP server over stdin and stdout, one per agent. Agents know it as `riggy`. The program itself only connects the agent to the core, where the server runs; if Riggy is restarted, it connects again with the next call. It has one tool:

| `speak` | |
|---|---|
| `text` | what Riggy says; Riggy itself takes care of Markdown, numbers and abbreviations |
| `language` | the code of a language that is switched on in the settings, at first `en` and `de` |
| `state` | what the agent does from now on: `working`, `waiting` (for something it has started, not for the user), `question`, `plan` or `done` |
| `user` | only if the user's message says so: `arrives` for a greeting, `leaves` for a goodbye; [Riggy wakes and sleeps](#awake-and-asleep) with it |

It returns at once with "Delivered." if the user can hear the text or read it in a bubble, and otherwise with "Not delivered."; how they get it is their choice, so the agent only learns a reason if it can do something about it. The state is taken over in both cases. The agent's session starts with its first call and ends with its connection. 30 seconds after `question`, `plan` or `done` Riggy shows another agent that still works, and without one it is idle, with a small question mark, sheet or tick in the corner of its hologram, while the tray keeps the state; `working` and `waiting` stay until the agent says something else. While an agent waits, Riggy shows a clock for 20 to 30 seconds, is idle with a small clock for 15 to 30 seconds, and then plays games with itself, each for one to three minutes and to the end of a round. The core remembers which messages came while a view was open: when the view starts again, Riggy only hints at those with the small sign, without a bubble. The 30 seconds count from the moment the user could see the message.

Riggy uses the name the client sends when it opens its MCP connection to choose a voice. In Settings → Speech, "Claude Code", "Codex", "OpenCode" and "Antigravity" each have a voice selector, tempo, effects and a Listen button. In a new Riggy each has a voice of its own; after an update from a version without them they follow the default settings until they are changed. Changing any of these controls gives that agent its own settings, while Reset makes it follow the default again. The voice model, pause between texts and audio dimming are shared. Command-line speech and other agents use the default voice. The separate settings are saved under `[agent_voices.claude_code]`, `[agent_voices.codex]`, `[agent_voices.opencode]` and `[agent_voices.antigravity]` in `settings.toml`.

The server also tells the agent what to do, each part with a switch in the settings: [how to speak](../crates/inbound/src/mcp/instructions/speaking.md), whether to speak [also while working](../crates/inbound/src/mcp/instructions/while_working.md) or [only the first and the last message](../crates/inbound/src/mcp/instructions/only_first_and_last.md), [when to compact the context](../crates/inbound/src/mcp/instructions/compacting.md), if wanted [also aloud](../crates/inbound/src/mcp/instructions/compacting_aloud.md), [which thinking level fits](../crates/inbound/src/mcp/instructions/thinking.md), that too [aloud](../crates/inbound/src/mcp/instructions/thinking_aloud.md) if wanted, and [to pass on greetings and goodbyes](../crates/inbound/src/mcp/instructions/greeting.md). `riggy mcp --help` prints the same text for agents that ignore it. Riggy sends at most 4,096 characters of instructions per MCP server, since Claude Code cuts off the rest. The first paragraph has to stand alone within 246 characters: Codex 0.179 shows its model no more than that until the model has loaded a tool of the server, and gives it the whole text only then. The same goes for the other servers.

Every tool of Riggy's servers says what it can change ([hints](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations) of MCP): tools that read pages or skills nothing, `speak` only Riggy, `show_page` opens a page, `browser` can do anything on one. Agents use this to decide whether to ask the user before a call, and which calls may run at the same time. `speak` also asks Claude Code to load it [from the start](https://code.claude.com/docs/en/mcp), since every turn begins with it.

## For agents: web pages
`riggy mcp browser` is a second MCP server, for agents that need web pages. They know it as `riggy-browser`. Riggy reads pages and uses them itself. It also starts the agent browser, an installed Vivaldi, Chrome, Edge, Brave or Chromium with a profile of its own:

| Tools | From | Needs |
|---|---|---|
| `read_page` | Riggy | a browser without a window: `chrome-headless-shell` next to Riggy or in `PATH`, or else Chrome, Chromium, Brave or Edge, or else the one that the user downloads on the tab "Browser" |
| `browser` for clicking and typing | Riggy | the agent browser |
| `show_page` | Riggy | the agent browser |

Tools whose program is missing are not offered. The list comes at once, even while the programs still start, since the core keeps the tools they had the last time in `~/.cache/riggy`; if they have other ones now, the agent hears of it with `notifications/tools/list_changed`. To learn them, the core starts each program once as soon as the tools for web pages are switched on.

Calls run side by side, so a slow page holds no other up. An agent waits at most 50 seconds for a call. What takes longer runs on, and the agent gets the result when it calls again with the same arguments; five minutes after it was ready, such a call starts anew. A program that ends is started again with the next call.

| `read_page` | |
|---|---|
| `address`, or `addresses` for up to 8 pages | a web page or a PDF file, `http://` or `https://`, or a key such as `L7` from an earlier text |
| `part` | which part of the text (20,000 characters each) or of the pictures (1280 × 1900 pixels each) |
| `as` | `text`, or `picture` for how the page looks |
| `find` | only the lines with these words, or with what fits them as a regular expression, each with its heading, its page in a PDF file and, in a table, the names of its columns; the footer of the page counts too |
| `pages` | for a list that goes on on further pages: how many of them, up to 20 |
| `anew` | load the page again although it is kept |
| `through_vpn` | `true` once the user has agreed that a page which blocks this computer is read through their VPNs |
| `browser` | `"agent"` to read with the user's sign-ins. With VPN use set to "Always", this is available only for websites that the user assigned to a VPN |

- **What it does by itself:** it runs the page's scripts, scrolls to the end and presses "Load more" as long as that adds something, opens what is folded, reads frames, and turns menus into tables. If the website offers the page as Markdown, that is taken, unless much is missing in it.
- **What the text lacks** is told in the notes before it: how many letters are left out and where they stand, and how many pictures there are. A picture leaves a mark such as `(picture 3: a map)` in the text, where 3 is the part of the page as pictures in which it can be seen. Symbols that stand alone in the cell of a table count too, with the name they have in the page's code, such as `check`.
- **Kept for 10 minutes:** a page is loaded once for all its parts, and for all agents.
- **Single websites:** [plugins](plugins.md) know how to read some of them, such as shops and the job portals of employers, and return their lists as tables. The user downloads them on the tab "Browser", and can add own ones.
- **Pause:** between two pages of the same website lies 1 second, whichever agents ask for them, also for those that an agent opens with `browser`. Settings → Browser, or `pause` in `[reading]`; a plugin can ask for more. If a website answers that it was asked too often, no agent gets it for the next 10 minutes.
- **Who reads:** a browser without a window and with an empty profile, started with the first page and ended after 5 minutes without one. Each page gets a session of its own. Riggy talks to it over two pipes, so that no other program can reach it. The [VPN settings](#the-users-vpn) decide which ways Riggy tries. When the website still wants proof of a human in the agent browser, Riggy tells the agent to show it to the user. Riggy touches a page there only after the website has let it in, since such checks also look for the tools of developers.
- **On a computer without such a browser** the user downloads one on the tab "Browser": Chrome's stable version without a window, 132 MB, from the [list that Google keeps for programs](https://github.com/GoogleChromeLabs/chrome-for-testing). It comes straight from Google, under whose terms of service and not under a free licence it is, so Riggy does not pass it on and it has no signature of Riggy; the encrypted connection tells where it is from, and each file has a checksum. It lies in `~/.local/share/riggy/browser` and is taken only after it has started on this computer. That needs some libraries of the system, and the right to lock web pages in, which Ubuntu gives only to programs it knows; the page names what is missing. New versions come by click, or once a day with `browser_updates` in `[reading]`, which is off by default. As soon as the system has a browser for reading, that one is used and the download deleted.

`browser` takes `commands`, one per line, in the language of [Browser MCP](https://browsermcp.io), which is close to Playwright's: `goto`, `click`, `fill`, `select`, `check`, `press`, `wait`, `snapshot`, `find`, `get`, `tab`, `screenshot` and more; the tool describes them all.

- **What the agent sees:** no HTML but a list of what can be used, such as `e5 textbox "Name" = "Ada"`, made from the tree that browsers keep for assistive technology. It reaches into frames and web components, and names things that react to a click although their HTML does not say so. `e5` stays the same as long as the element is there. After each call the agent only gets what has changed; of a new page it gets the list if it is short, or else the number of things on it.
- **What the list does not show,** such as a map, can be seen with `screenshot` and clicked with a point of the picture: `click 640,320`.
- **How it clicks:** over DevTools, at the place of the element, after bringing it into view. The user's pointer and keyboard are not involved. If something lies over the element, it is not clicked, and the agent hears what it is. Questions of the page in a window of their own are declined unless the agent has allowed it before the step.
- **While the window is minimised:** KDE Plasma draws no minimised windows, so pages would stand still and no picture could be taken. As long as an agent uses the browser, and for 8 seconds after that, its window is open outside the screen instead, transparent and below all others, without ever becoming the active one. On other desktops it stays minimised; clicking and typing work there too, but there may be no pictures.
- **Keys** reach only the tab in front, so agents that press keys at the same time take turns for that moment. Everything else runs side by side.

| `show_page` | |
|---|---|
| `url` | a web page, `http://` or `https://` |
| `reason` | `sign_in` or `check` if the agent cannot go on without the user, `result` if the user asked for the page |
| `text`, `language` | what Riggy says about it |

The page opens in a new tab of the agent browser, whose window comes to the front. With `sign_in` and `check` the agent's state becomes `question`. The page belongs to the agent whose server `riggy` was started by the same program and has the same name; without one it gets a session of its own until it speaks.

Nothing has to be cleaned up by the agent:

| What | Closes |
|---|---|
| tabs the agent has opened with `browser` | 30 seconds after `done`, 5 minutes after their last use while it works, or at once when the agent leaves or the user quits Riggy; not while it waits for the user (`question`, `plan`) |
| a page of `show_page`, and tabs the user has opened | only when the user closes them |
| the agent browser | 5 minutes after its last page was closed (a small program of Riggy sees to this, also after Riggy has ended); not while a file is downloaded |

If a helper of the agent still uses a tab after `done`, the 5 minutes count. Sign-ins survive the end of the browser.

The agent browser listens for DevTools at port 9333 of this computer only, but every program on it can use the browser there, with the user's sign-ins. Its profiles and its `settings.json`, where `port` chooses another port, are in `~/.config/riggy/agent-browser`, or in `~/.config/agent-web-renderer` if agent-web-renderer has started it before. Both programs then share it.

Browser MCP can be chosen in `settings.toml` for clicking and typing, as before version 0.17; it needs its extension in the agent browser and Node.js 20 or later:

```toml
[browser]
use_browser_mcp = true
browser_mcp = ["nix-shell", "-p", "nodejs", "--run", "npx --yes @browsermcp/mcp@2.4.0"]
```

## For agents: search
`riggy mcp search` is the MCP server for finding web pages. Agents know it as `riggy-search`. It has one tool:

| `search` | |
|---|---|
| `words` | what to search for |
| `language` | only pages in this language, as a code such as `de`; without it all |
| `website` | only pages of this website, with or without a path, such as `github.com`; `site:` among the words does the same |
| `period` | only pages from the last `day`, `week`, `month` or `year` |
| `scientific` | `true` for papers and books only, see below; goes with neither `website` nor `period` |
| `through_vpn` | `true` once the user has agreed that search engines which block this computer are asked through their VPNs |

It returns up to 20 pages with title, address and excerpt. All search engines that are on are asked at the same time, and the best page of each answer comes first, then the second of each. Google and DuckDuckGo are on from the start; the user can add Qwant and the engines with a warning, see below. Pages of other websites are left out, since not every search engine keeps to `website`. If nothing is found and search engines are blocked, the answer names them and says when to try again. Agents are told to use this search and not their own one. If the search engines do not answer, they tell the user which ones and [ask](../crates/inbound/src/mcp/instructions/unanswered.md) before they use their own search. Results whose address a search engine hides are left out. Brave [hides most of them](https://github.com/searxng/searxng/issues/6967) and is no choice for that reason.

**Scientific search:** OpenAlex, Crossref, arXiv and Open Library are asked at the same time, each on its own. The best result of each comes first, then the second of each, 20 at most. What they know about the same work, by its DOI, is put together: authors, year, journal, kind, DOI, a PDF file that is free to read, and the beginning of the abstract.

- arXiv gets at most one request every three seconds, as [its terms](https://info.arxiv.org/help/api/tou.html) want it, and is asked for all the words instead of any of them. Data sets are left out, as are books of Open Library whose title and authors contain fewer than half of the words.
- OpenAlex gives each network [$0.10 a day without a key](https://help.openalex.org/api/authentication/), and a search costs $0.001: about 100 searches a day. After that the other three answer alone. A VPN is never used to get around such a limit, only if a source blocks this computer.
- Google Scholar, Semantic Scholar and PubMed have a warning, see below.
- In the terminal: `riggy search scientific "WORDS"`.

**Engines with a warning** are off from the start, and only the user can switch them on, on the tab "Search". Where a permission is needed, the settings say so, and Riggy assumes that a user who switches the engine on has it:

| Engine | What speaks against it |
|---|---|
| Mojeek | its [terms](https://www.mojeek.com/about/terms.html) allow programs only to users of its API or with its permission |
| Startpage | its [terms](https://www.startpage.com/en/terms-of-service/) forbid automated access |
| Yahoo | its [terms](https://legal.yahoo.com/ie/de/yahoo/terms/otos/index.html) want to be asked for permission first |
| Google Scholar | its [`robots.txt`](https://scholar.google.com/robots.txt) closes the search to programs, and it mostly blocks them |
| Semantic Scholar | its [`robots.txt`](https://www.semanticscholar.org/robots.txt) closes the address that SearXNG asks |
| PubMed | [allows programs](https://www.ncbi.nlm.nih.gov/home/about/policies/), but knows only medicine and biology, and its newest papers come first instead of the best |

The user chooses one way for each of them: directly, or through one of their VPNs. It is the only one: if the engine blocks it or the VPN does not work, Riggy tries no other, since that would be getting around the block. The engine is left out, and the others go on. `through_vpn` changes nothing for them. If VPNs are used "Always", an engine without a choice takes the first one.

Behind it is [SearXNG](https://docs.searxng.org), a program of its own. The NixOS package brings it along as `searxng-run`, next to Riggy, and one in `PATH` counts as well. The user can also download it on the tab "Search", and the newer of the two is used; see below. The core starts it with the first search, which takes about a second, and ends it when nobody has searched for 10 minutes. It listens on a file in Riggy's folder for running programs, not on a port. It knows only the search engines and sources above, unless the user searches with it too. Agents cannot choose others with SearXNG's `!`, as in `!google`: Riggy takes it out. What it reports is in `~/.local/state/riggy/search.log`, which starts anew each time.

The user switches single search engines and scientific sources on and off on the tab "Search"; `without` names those that are off, `with` the scientific sources with a warning that are on, and `ways` the WireGuard file for each that is not asked directly:

```toml
[servers]
searching = true

[search]
without = ["Mojeek", "Qwant", "Yahoo"]
with = ["PubMed"]
updates = true
in_browser = true
port = 8888

[search.ways]
Startpage = "~/Downloads/proton-us.conf"
```

With `in_browser`, off by default, the user can search too: SearXNG's own page is then at `http://localhost:8888`. Only programs on this computer reach it, but all of them, also those of other users. Riggy keeps the port itself and passes everything on to the same SearXNG that the agents use, so it starts with the first visit and ends after 10 minutes without one. It then knows all its usual search engines except Yandex. The user chooses among them on that page, which keeps the choice in the browser; agents still ask only those named on Riggy's page "Search". If another program uses the port, Riggy tries again every few seconds; another `port` can be set in the file. The page works also while `searching` is off.

Search engines that block this computer can be asked through the user's VPN, see below. The user's own searches in the browser do not use it.

SearXNG has to follow the search engines when they change their pages, so it is a part of its own with updates apart from Riggy's. It comes from the release [`searxng`](https://github.com/Santuzius/riggy/releases/tag/searxng) of Riggy's repository, brings its own Python, and lies in `~/.local/share/riggy/search`, in a folder named after its day. Riggy looks for a new version when the user presses "Download" or "Update", or once a day with `updates`, which is off by default. It takes only a pack with Riggy's signature, never an older one, and only one that has started on this computer; until then the present one stays. A search that runs meanwhile keeps the old one, the next takes the new one.

## The user's VPN
Riggy's search and `read_page` can go through a VPN. The system and its other programs notice nothing of it. The user names one or more WireGuard files on the page "VPN". Any provider that has such files will do, such as [Proton VPN](https://protonvpn.com/support/wireguard-configurations).

```toml
[vpn]
files = ["~/Downloads/proton-us.conf", "~/Downloads/proton-nl.conf"]
use = "ask"
```

| `use` | |
|---|---|
| `ask` | the default: if search engines or a website block this computer, the agent says so and [asks the user](../crates/inbound/src/mcp/instructions/needs_vpn.md), then tries it again with `through_vpn`; nothing but its word keeps it to that |
| `when-blocked` | Riggy uses the VPN by itself as soon as search engines or a website block this computer |
| `always` | nothing is searched or read without a VPN, even if none of them works; only computers in the user's own network are reached directly |

When "Always" is set and there are no WireGuard files, Riggy leaves public pages and search engines alone. The VPN page still lets the user change the setting or name a file.

The files are tried in their order. In the search a search engine that blocks this computer is asked again through the first VPN, also if the others have found enough. Riggy goes on to the next VPN as long as the engine stays silent and fewer than 5 pages have been found. If a VPN server does not answer within 7 seconds, its VPN is left out for 2 minutes or until the file changes, and the page "VPN" says so. If other searches are still using the old settings when the wait ends, Riggy tries the other ways. If none helps, the agent hears why and [asks the user](../crates/inbound/src/mcp/instructions/unanswered.md) before it uses its own search.

Pages are read for each website on its own.

- A proof-of-human check, a refusal with error 403 or 451, or silence can lead to the next allowed VPN. A name that cannot be found ends the read. After proof-of-human checks or when all the answers are refusals, Riggy tries the agent browser if the VPN setting allows it. Silence alone ends the read with the reason.
- Riggy remembers which ways a website has blocked for an hour. It gives the other ways priority and can go straight to the agent browser when the same website already needed it. After a minute without success it begins no further VPN attempt.
- A website that returns 429 is left alone for 10 minutes on every route.
- In "Always", a page from the user's own network can still open directly. Public redirects, frames and other requests from that page need a VPN. The same rule applies when Riggy fetches a PDF or Markdown. Chromium's proxy rules use the name or address written in each URL. The browser for reading disables WebRTC traffic that would go around the proxy. [Chromium proxy rules](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md)
- The notes name the VPN used to reach the page, since prices and the language may be those of another country.

On the VPN page the user can choose a WireGuard file for each website that the agent browser opens through a VPN. A name also covers its subdomains, and the most specific entry wins. The site goes through its chosen VPN and fails if that file is unavailable. Some sites ask the user to confirm a sign-in from another country. A new VPN choice applies to new connections. After adding or removing a name, close the agent browser once so it starts with the new list.

```toml
[vpn.signed_in]
"example.org" = "~/vpn/nl.conf"
```

In the agent browser, each request is routed by its own hostname. Resources from other websites go directly unless those websites have VPN entries of their own. A browser extension or managed policy can choose its own proxy settings. If another program takes the local SOCKS port while Riggy is away, the still-running browser can use that listener, and Riggy's tools refuse named sites if Riggy cannot reclaim the port.

[wireproxy](https://github.com/windtf/wireproxy) runs each VPN while Riggy uses it and for 5 minutes after the last use. Current reads and searches can finish if the WireGuard file changes or a later check fails. The program listens on a port of this computer with a password. Riggy checks the owner of the SOCKS listener and its chosen method before telling it the password, then checks the authentication reply. Chromium does not support a SOCKS password, so Riggy gives it a local port for programs of the same user, with at most 256 connections and a deadline for each greeting. Riggy passes the WireGuard file by its path. The generated settings that contain passwords are accessible only to the same user. [Chromium SOCKS support](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md)

## For agents: skills and rules
A skill is a folder with a `SKILL.md`: a header with `name` and `description`, then instructions for one kind of task ([specification](https://agentskills.io/specification)). The user names one folder that holds them all, by default `~/.config/riggy/skills`, which no agent reads by itself, so that none lists them twice, and chooses for each skill when agents get it: `off`, `when-needed`, `always`, `always-claude-code`, `always-codex` or `always-antigravity`. A choice naming one agent means "when needed" for the others. They get them in two ways:

- **The library**, `riggy mcp library`, is an MCP server of its own; agents know it as `riggy-library`. Its instructions name the skills that are there when needed, with as much of their descriptions as fits. Its one tool, `load_skills(names)`, returns the texts and says where the other files of a skill lie. A skill of more than 60,000 bytes is only named with its file, since agents cut off long results. The skills are read anew with every call.
- **Work between agents**, `riggy mcp agents`, is one as well; agents know it as `riggy-agents`. One agent program is the employer (`employer` under `[agents]`, Claude Code by default), all others are employees, and each gets only the instructions and tools of its role. The user starts an employee in a conversation of its own and writes "Work for the Riggy Collective" to it: every agent here is a Riggy, the employer as much as its employees. The employee calls `wait_for_task(model, folder, report?)`, which registers it, delivers the report on its last task, and gives it the next one or says how to wait for it. `report_progress(text, waits_for_user?)` tells how a task goes; with `waits_for_user` the employee stops until the user has answered it, and its silence does not count meanwhile. Between two parts of a task it does so to suggest compacting, if its context is at least about half full or holds about 200,000 tokens and `compacting` under `[agents]` is not `off`. The employer uses `list_employees()`, `send_task(employee, name, task)`, where `name` is a few words that the user sees instead of the task's number, and `wait_for_reports()`. Agents do not wait with calls, since their models would read the whole conversation again each time. They run `riggy wait for reports as "AGENT"` as the employer and `riggy wait for tasks as "AGENT"` as an employee: Claude Code, OpenCode and Antigravity in the background, where the end of the command wakes them after their turn; Codex as the employer within its turn, since nothing would wake it. Antigravity runs the command outside its [terminal sandbox](https://antigravity.google/docs/sandbox/), which hides Riggy's socket and, with ACP build 1.6.2, does not start on NixOS (`exec /proc/self/exe: no such file or directory`). In Zed, the end of a command in the background woke it after 90 seconds. As an employee, Codex ends its turn and is held there by `riggy hold-codex` (see below) until a task comes. Codex without this command and other agents without a waiting command wait with calls of up to 45 seconds for 10 minutes at most, and stop at once after a task. The user writes "Work for the Riggy Collective" to the employee again. With `linear` under `[agents]`, on by default, it is told to give out one task at a time and to wait for the report before it goes on. Tasks and reports are kept only while the core runs and both agents are connected.
- **Holding Codex:** Codex runs commands of the user [when a turn stops](https://learn.chatgpt.com/docs/hooks) and asks its model nothing meanwhile. A button on Codex's tab under "Agents" enters `riggy hold-codex` there, or takes it out, through Codex's own [server for other programs](https://learn.chatgpt.com/docs/app-server), and confirms it, since Codex skips commands that nobody has confirmed. Everything else in its settings stays. Codex is found in `PATH` or where the Zed editor keeps it. The command reads from Codex which conversation it is, and `riggy-agents` knows this from Codex's calls. It returns at once if this conversation is no employee, works on a task or has stopped waiting, or if no core runs. Otherwise it waits up to a day for a task and then has Codex call `wait_for_task`. What the user writes meanwhile reaches Codex only after the command, so they press stop first, also to compact; the employee has then stopped waiting. Codex writes this into its conversation each time it begins to wait, with the sentence that lets it wait again.
- **A section in the agent's rules**, the file it reads at the start of every conversation: `~/.claude/CLAUDE.md` for Claude Code, `~/.codex/AGENTS.md` for Codex and [`~/.gemini/AGENTS.md`](https://antigravity.google/docs/rules/#global-rules) for Antigravity. The user can choose another file. The section "Auto-generated by Riggy" tells the agent which of Riggy's servers to use, and holds the whole text of the skills that always apply. An agent without this section gets their names from the library, to load them before its first answer.

The core compares the section with the settings and the skills every half second and writes it only if it differs, so changes made in it by hand are lost. It finds it by the comments `<!-- Riggy's section begins -->` and `<!-- Riggy's section ends -->`; everything around them stays, and if only one of them is left, it writes nothing and the settings say so. Where the file is a link, its target changes. If the user switches the section off or names another file, it is taken out; while Riggy does not run, it stays as it is. Codex reads [32 KiB of rules](https://learn.chatgpt.com/docs/agent-configuration/agents-md.md) by default, those of the project included.

```toml
[servers]
library = true

[rules.codex]
on = true
path = ""      # empty for ~/.codex/AGENTS.md

[skills]
folder = "~/my-skills"

[skills.uses]
common-sense-communication = "always-claude-code"
```

A test core writes into the real files too if its settings name none and its `HOME` is that of the user.

## For agents: programs with windows
`riggy mcp desktop` is an MCP server for agents that need a program with a window, for example to test one. They know it as `riggy-desktop`. Each agent gets a desktop of its own in the memory of the computer: the user neither sees nor hears it, and mouse, keyboard and clipboard there are not the user's. It needs KDE Plasma 6.

Behind it is [agent-kwin](https://github.com/isac322/agent-kwin) 1.1.0, a program of its own under the MIT licence, which starts KWin without a screen. It comes along with Riggy (`nix/agent-kwin.nix`), and one in `PATH` counts as well. The program runs from the first call, the desktop from the first `app_launch` or `session_start`, and both end with the agent, with everything on them. On the test computer a program is there after about a second, and a desktop with a calculator took 234 MiB.

Riggy passes on 19 of its 29 tools, without the descriptions of their results: to start programs and read what they print, to list, click and type into what windows contain, to move windows, to take pictures, and for the clipboard. Left out are `session_connect`, which would take over the user's own desktop, and tools that hardly any task needs. `session_start` is only for a desktop other than the usual one: 1440 × 900 pixels, one screen, an empty home folder that goes with the desktop. With `home: "host"` programs get the user's settings. A text of more than 20,000 characters is cut.

- **It is no protection.** Programs there run as the user: they can change the user's files and use the network. Agents are [told so](../crates/inbound/src/mcp/instructions/desktop.md), and that pictures and clicking on points are the last option.
- **Two graphics cards:** Riggy names the card with the user's screen first (`KWIN_RENDER_NODES`), unless that variable is set. Otherwise KWin may take the other one, and what programs draw with the graphics card stays black.

## Command line
| Command | Effect |
|---|---|
| `riggy` | starts the core; a second one ends at once |
| `riggy say "TEXT" [in LANGUAGE]` | speaks a text and waits until it has been played, for example `riggy say "Hallo" in German`; without a language in English. Without the quotation marks a text that itself ends in "in German" loses these words |
| `riggy say [--language CODE] TEXT` | the same with a code such as `de`; here all other words are text |
| `riggy repeat` | says again what an agent has said last, in its language, and shows its state again, also if the agent has left meanwhile; texts of `riggy say` do not count |
| `riggy "AGENT" repeat` | the same for this agent, like "Repeat" in the menu of its tray icon; Claude Code stands for all agents without a Riggy of their own |
| `riggy --asleep` | starts with every Riggy asleep, including those whose agents connect later |
| `riggy settings` | opens the settings, like "Settings" in the tray |
| `riggy browse [URL]` | brings the agent browser to the front, like "Agent browser" in the tray, with URL in a new tab if given; starts it if needed and works without a running core |
| `riggy search "WORDS" [in LANGUAGE] [through VPN]` | searches the web like an agent and prints what was found; without a language in all of them. It works also while the server for agents is switched off, and needs a running core |
| `riggy show STATE` | shows Riggy as it is at `working`, `waiting`, `question`, `plan`, `done` or `idle`, until an agent speaks again |
| `riggy show speaking ["TEXT"] [in LANGUAGE]` | the same as `say`, with a text of its own if there is none |
| `riggy "AGENT" appear`, `riggy "AGENT" show up` | wakes and shows that Riggy in its current state, even before its agent starts a session |
| `riggy "AGENT" show STATE` | calls that Riggy and shows the state or `idle` until its own agent speaks |
| `riggy "AGENT" say "TEXT" [in LANGUAGE]`, `riggy "AGENT" show speaking ["TEXT"] [in LANGUAGE]` | calls that Riggy and uses its voice and hologram |
| `riggy wait for reports as "AGENT"` | waits until a task that this agent has handed to another one has ended, and prints the report together with what the employee has told meanwhile. It also ends if the employee leaves, if it has been silent for 20 minutes, or if no task is open. If it is stopped, the reports stay for the next one. It needs a running core |
| `riggy wait for tasks as "AGENT"` | waits until this employee has to call `wait_for_task`: a task is there, or it has waited long enough. It does not take the task, so none gets lost if it is stopped. `AGENT` is the name of the employee, such as "Codex 2". It needs a running core |
| `riggy hold-codex` | for Codex, which starts it at the end of each turn and describes the turn in its input; see "Holding Codex" |
| `riggy mcp` | the MCP server with the voice; it starts the core, asleep, if none runs |
| `riggy mcp browser` | the MCP server for web pages; the same applies |
| `riggy mcp search` | the MCP server for finding web pages; the same applies |
| `riggy mcp library` | the MCP server for skills; the same applies |
| `riggy mcp agents` | the MCP server for work that agents hand to each other; the same applies |
| `riggy mcp desktop` | the MCP server for programs with windows; the same applies |
| `riggy-mcp`, `riggy-browser` | the servers for the voice and for web pages, for entries of agents made before 0.14 |

The agent name can be Claude Code, Codex, OpenCode or Antigravity, with any capitalization. Quoting the name is optional, including for `riggy claude code show idle`. A Riggy called without a session stays until a tray click puts it away. If its agent starts a session, the Riggy stays until that session ends.

## Mouse on the mascot
Only while click-through is off in the tray, and only on Riggy itself; clicks beside it go to the window underneath.

On the desktop, Claude Code, Codex, OpenCode and Antigravity each get a mascot of their own when they first have something to show or work on a task from another agent, and take it along when they disconnect. Other agents borrow the one of Claude Code. The first of those in use also comes without its agent when the user starts Riggy, shows it or clicks the icon while no agent is there, and then stays until an agent speaks. What an agent says is in a bubble after 🔊, with the agent's name only if it borrows the Riggy of Claude Code. What it works on for another agent is a small label without a pointer: 🛠️ and the name of the task, with a ✓ when it is done. The label is seen for 8 seconds, and only once there is no bubble. Sessions of the same program share a mascot. Each mascot keeps its own size, position and direction, and the mouse acts on the one under it.

| Action | Effect |
|---|---|
| drag with the left button | Riggy flies after the mouse and lands where it is let go; the place is kept per screen |
| drag with the right button | turns Riggy in every direction; this is where it sees the user from now on, so it looks there while it speaks, asks or shows a plan |
| wheel | changes the size |
| click on the × of a bubble | closes it: the message counts as seen, so Riggy goes on to the small sign, and it is not spoken any further. Texts of other agents are still spoken |

The core keeps the result in `settings.toml` under `[view.agent_places.<agent>]`. Mascots that nobody has moved yet stand in a loose group in the bottom right corner, with space for a text bubble between the upper and the lower ones; on a screen that is too small for it, or beside mascots that have been moved, they stand next to the others. What counts for all mascots is under `[view.mascot]`: `card` (`power-saving` or `strongest`), the graphics card Riggy is drawn on, and `flight_time` (0.8), the seconds it needs to catch up with the mouse that drags it; it also sets how fast Riggy flies in and out. `desktop_light` (off) gives Riggy soft light from the sides in the colours next to it on the screen; only Plasma tells them, and only then the settings offer it. `look_at_pointer` (on) lets an idle Riggy look at the mouse pointer while that moves near it, also on Plasma only; `pointer_distance` (0.75) is how far from the middle of Riggy that is, in widths of Riggy, and `pointer_speed` (1, from 0.25 to 2) how fast Riggy turns to it. `bubbles` (`always`, `without-voice` or `never`) shows what Riggy is told to say in a text bubble above it, for 30 seconds, in letters of `bubble_text` (17) pixels; on Plasma it stays longer while the mouse pointer is on it, and Riggy does not look at the pointer then; `without-voice` means while speech is off or the voice does not work. `[view.look]` holds the other colours and the strengths, and `movement` (0.7, up to 1.5), how strongly it moves while it stays where it is; 1 is as the animations are designed.

## Settings
"Settings" in the tray opens the settings window. Every change counts at once.

All mascots share one look and have two colours of their own, those of their agent's logo until the user changes them. The first is for the hologram, body lights, focus scale, bubble frame and ring of the tray icon. On a light panel a nearly white ring is drawn in grey. The second is for the body paint.

| Agent | Hologram | Body paint |
|---|---|---|
| Claude Code | `#F67400` | `#763613` |
| Codex | `#717EFD` | `#FFFFFF` |
| OpenCode | `#FFFFFF` | `#4B4646` |
| [Antigravity](https://antigravity.google/favicon.svg) | `#00B95C` | `#3186FF` |

The tab of each agent keeps them as `holo_color` and `paint_secondary` under `[view.agent_colors.<agent>]`. The agent is `claude_code`, `codex`, `opencode` or `antigravity`. Up to version 0.18 those of Claude Code were in `[view.look]` and `[view.mascot]`; Riggy takes them over from there.

The menu has sections, and the pages of a section are tabs:

| Section | Tab | Content |
|---|---|---|
| General | | the agents the user works with, each with its main colour; start at login, whether Riggy wakes with a greeting and with the first agent, light or dark colours; the guided setup, export, import and reset of all settings |
| Mascot | On the desktop | where the Riggies are seen, click-through, flight time, graphics card, text bubbles, light from the desktop, looking at the mouse pointer and from which distance |
| | Look | the colours that all share, brightness and movement in place |
| Speech | Voice | whether Riggy speaks, pause, whether and how much other programs get quieter while Riggy speaks (on, 40 %; needs PipeWire with `pw-dump` and `pw-cli`) and whether calls do, too (off), default voice, languages, voice model, address of another speech server |
| | Word list | how words are spoken, per voice model and language, with a button to hear each; switch for the default word list that comes with Riggy ([large model](../crates/infrastructure/src/files/default_words.toml), [small model](../crates/infrastructure/src/files/default_words_small.toml)). The user's own words win over it, and one with the same text on both sides leaves a default word as it is. |
| MCP servers | Speaking, Search, Browser, Skills, Teamwork, Desktop | one tab per server: its switch and, while it is on, how an agent gets to know it, then its settings |
| Agents | one per agent program in use | size, place and the two colours of its Riggy; its voice; Riggy's section in its rules; for Codex also the command that lets it wait |
| Skills | | the folder of the user's skills, and when agents get each skill |
| VPN | | the user's WireGuard files and their order, when they are used, and the websites for which the agent browser takes one |
| About | | version, authors and licenses |

- **The settings of the servers:** "Speaking" has what Riggy tells the agents. "Search" has the search engines, how those with conditions are reached, the update of SearXNG, and the search page for the user. "Browser" has the pause between pages, the browser for reading, plugins, which browser the agents use, signing in, hiding it from the taskbar and its extensions. "Teamwork" has the employer and the linear workflow.
- **A voice** has a tempo and an effect (radio, radio strong, tinny, intercom, hologram; none by default) with its strength (100 %, from 25 to 150 %) and that of its background noise. In a new Riggy each agent has a voice of its own; one without follows the default voice.
- **The Riggy above "Look" and the tabs of the agents** shows their colours and can be turned with the right mouse button; that turns only this one and is not kept.

`colors` under `[view]` (`system`, `light` or `dark`) sets the colours of the text bubbles and the settings, also while Riggy runs. `system` follows the desktop and is dark if that does not say what it wants. The tray icon always follows the panel, and the light on Riggy the desktop.

### The guided setup
At the first start the settings open by themselves with the guided setup in place of the menu. It asks for the most important settings and is built of the same parts as the pages:

| Step | What it asks |
|---|---|
| Welcome | whether to import settings, which then leads straight to "Connect your agents" |
| Your Riggies | which agents the user works with, and the main colour of each |
| Abilities | web search, web pages, programs with windows, and with two or more agents teamwork |
| Mascots | whether the Riggies are seen on the desktop |
| Speech | whether they read aloud, with the download, the voice of each and the languages |
| Connect your agents | one entry for all chosen servers, Riggy's section in the rules, and the command that lets Codex wait; left out while no server is on |
| Ready | start at login |

- **What an earlier choice excludes is left out.** The command for Codex, also in the settings, needs teamwork, Codex and a second agent.
- **"(recommended)"** marks what is a good choice for most users. What reaches far, such as the desktops for agents, has a warning instead, and nothing accepts everything at once.
- **The greeting:** in the step "Mascots" the chosen Riggies stand at both sides of the window and greet in bubbles, without speech. If the window leaves them no space, as in full screen, the setup gets narrower. They answer a "Yes", leave after a "No", and leave when the user goes on.
- **`set_up`** in `settings.toml` says that the user has come to the end of the setup. Until then it opens at every start and cannot be skipped, since a new Riggy has everything switched off and would do nothing. "Set up again" begins with the present settings and has a button back to them; "Reset to defaults" puts them back first and keeps the word list, VPN files and downloads.

An exported file holds the settings and the user's words. An import never changes the program that Riggy starts for Browser MCP, since the file may come from someone else.

The tab of each server shows what has to be entered where: for Zed first, which [forwards its servers](https://zed.dev/docs/ai/mcp) to the agents in it, then for the agents in use, as a command for Claude Code, Codex and Antigravity and as a text for OpenCode and others. The text can be marked and copied in part, but not changed. "Enter it" runs the command if `claude`, `codex` or `agy` is in `PATH` or `~/.local/bin`. Claude Code keeps an entry that has the same name already. Codex and Antigravity replace it.

With Antigravity in Zed, you can copy the Zed entry to the editor's `settings.json`. Antigravity accepts those MCP servers for the ACP session. The Antigravity entry uses `agy mcp add` for all projects and writes to `~/.gemini/config/mcp_config.json`. ACP build 1.6.2 sent `antigravity-client` in both MCP discovery and initialization to a locally configured test server before sign-in. [ACP setup](https://antigravity.google/docs/ide/extensions/acp/#mcp-servers) and [MCP configuration](https://antigravity.google/docs/mcp/).

The voice model comes from [Hugging Face](https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF), in two sizes: `model = "large"` (1.26 GB) or `"small"` (0.86 GB) under `[speech]`. A download that was stopped goes on where it ended, and its files are checked before they are used. `model_folder` names another folder with the same files.

## Awake and asleep
A sleeping Riggy takes its figure away and stops its current and queued speech. The voice server stops when every Riggy sleeps. Speech from the user can play while any Riggy is awake.

| Riggy wakes | Riggy falls asleep |
|---|---|
| when the user greets its agent (`with_greeting`) | after a goodbye (`with_greeting`) all sleep when no agent works any more, the last text has been spoken and 10 seconds have passed |
| when its agent has something to say that is not only `done` (`with_agent`) | |
| by a click on the tray icon | by a click on the tray icon |
| when the user shows it or switches speech on while every Riggy sleeps | |
| when the user starts Riggy | |

Both switches are under `[start]` in `settings.toml` and on at first. If the user writes to an agent again after the goodbye, Riggy stays. An agent that has said nothing for 30 minutes does not count as working. If speech and view are both switched off, a click on the tray icon shows Riggy on the desktop.

The first agent starts Riggy if it does not run. The login does the same if enabled. Both use `riggy --asleep`. If neither switch can wake it, Riggy starts awake.

## Tray icons

Each Riggy has an icon while its agent has a session or it has been called by name. While none is there, a single icon with a grey ring keeps the menu within reach. The tooltip shows the Riggy’s speech status and its agent’s state.

| Part | Filled | Only an outline |
|---|---|---|
| ring, in the agent's hologram colour | speech is on | speech is off |
| dot, white on a dark panel and dark on a light one | this Riggy has a visible figure | this Riggy has no visible figure |

When a Riggy has no visible figure, its ring dims and brightens with the loudness of its own speech. Clicking an icon puts that Riggy to sleep or wakes it. The tray’s speech switch is shared. In a tray’s View menu, Off hides that Riggy without stopping its voice. Mascot on the desktop shows it again. The Place choice on the settings page changes the view for all Riggies and clears individual hides. Tray Click-through applies to that mascot. The settings page switch applies to all of them.

`view.shown` keeps whether the mascots are shown, `view.hidden` lists individual Riggies switched off, and `view.agent_click_through` holds the choices that override the common `view.click_through`.

## Files
| File | Content |
|---|---|
| a file of the user's choice | an export: the settings under `[settings]`, the user's own words under `[words]` and `[words_small]`. VPNs are only named, since their files hold private keys. An import adds the words to the user's lists and replaces the settings, except the program for Browser MCP: a file from someone else must not choose what Riggy starts. |
| `~/.config/riggy/settings.toml` | all [settings](../crates/domain/src/settings/mod.rs). Edits count within two seconds; a file with a mistake is ignored, and put aside as `settings.toml.broken` when Riggy writes the next change. |
| `~/.config/riggy/words.toml`, `words_small.toml` | the user's word lists for the large and the small voice model: how words are pronounced, per language. The settings change single entries and leave remarks as they are. A file may be a symbolic link: the settings then change its target. `words_small.toml` begins as a copy of `words.toml`, unless that is a link. |
| `~/.config/autostart/riggy.desktop` | exists while `at_login` is set |
| `~/.local/share/qwentts/models/` | the voice model; files that end in `.part` are not complete yet |
| `~/.local/state/riggy/messages.jsonl` | what agents have told the user and which tasks they have given each other, one line of JSON each, readable only for the user. `keep` under `[messages]` in `settings.toml` says for how long: `off`, `day` (until the next day), `7_days`, `14_days` or `30_days` (default). With `off` the file is deleted, and the messages are there until Riggy ends. |
| `~/.local/state/riggy/speech-server.log` | what the speech server reports |

The folders follow `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_STATE_HOME`.

## Socket
The core listens on `$XDG_RUNTIME_DIR/riggy/riggy.sock`. Without that variable, as in the servers that Codex starts, `/run/user/UID` takes its place. Each line is one JSON object: clients send requests, the core sends events, both defined in [`messages.rs`](../crates/domain/src/messages.rs). The first request says who connects:

```json
{"hello":{"protocol":8,"client":"view"}}
```

A view first gets the present state and then every change; so does the window with the settings (`"client":"settings"`). After the hello of an agent (`"client":{"agent":"speaking"}`, `{"agent":"browsing"}`, `{"agent":"searching"}`, `{"agent":"library"}`, `{"agent":"delegating"}` or `{"agent":"desktop"}`) the lines are messages of MCP in both directions instead. `ancestors` in the hello names the processes that started the client, its parent first; the core uses it to tell which servers belong to the same agent.

`shown` holds one entry per program, identified by `session.name`. Each has its own state, text and `known` flag. The first entry is the one for a shared avatar, so the order changes as agents speak and rest. An empty list means idle. A new message or a repeat gets a new `message` number even when the words are the same. A change to another program leaves this number alone. An entry with `preview` set is an unnamed trial or a repeat of a departed agent’s message. A named trial goes to the program named by its entry. `figures` says which mascots should be visible, independently of `shown`. `asleep` lists sleeping programs and indicates whether all are asleep.

Both ends of `speaking` and every `loudness` measurement carry the program name, even after the agent has gone. For an unnamed command-line utterance the program is null. A view joining during playback gets `speaking` with `already_playing` set, so that it can follow the voice without opening an old bubble. Version 4 through 7 agent relays can reconnect after an update because they exchange only MCP messages after the hello. The view and settings clients use version 8.

## Environment variables
| Variable | Effect |
|---|---|
| `RIGGY_SOCKET` | another path for the socket, so a test core runs next to the real one |
| `RIGGY_VIEW` | the program that shows Riggy, instead of the `riggy-view` next to `riggy` |
| `RIGGY_SETTINGS` | set by the core: this `riggy-view` shows nothing but the settings |
| `RIGGY_STILL` | for test pictures: Riggy stands still in its default pose on the desktop |
