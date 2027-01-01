# Terms of use

What the terms of other services say about the way Riggy uses them, read on 2027-01-01 with the eyes of one person in Germany who uses Riggy on their own computer. This is the reading of developers and not legal advice, and terms change: read them again before something here is relied on for a new feature.

## Agents

Nothing was found that puts the user's accounts at risk, as long as Riggy keeps to these rules:

- **The user signs in**, in the program of the agent's maker and with their own account. Riggy never reads, stores or passes on tokens or passwords, and never shares an account.
- **The agents' programs stay as their makers ship them.** Riggy uses only what they offer for extensions: MCP servers, rules files, hooks and background commands.
- **What one agent writes goes to another only for the user's own work**, never to train a model.
- **Riggy stays a local program.** A hosted or paid version would need a new look at all of this.

| Agent | What its terms allow | What to watch |
|---|---|---|
| Claude Code | The user may [sign in to the unmodified program](https://code.claude.com/docs/en/legal-and-compliance) with their own subscription, also where another platform hosts it. Other developers may not offer that sign-in themselves or handle its tokens. | In the EEA and Switzerland the consumer terms are for [non-commercial use only](https://www.anthropic.com/legal/consumer-terms). |
| Codex | Local and open-source programs may [use its app server with the user's sign-in](https://learn.chatgpt.com/docs/app-server), commercial and hosted services never. | OpenAI recommends moving to "Sign in with ChatGPT". The terms forbid [extracting output by program](https://openai.com/policies/eu-terms-of-use/), which is worded broadly; passing on a report for the user's own work is not named. |
| OpenCode | Its free chat models [require OpenCode itself](https://opencode.ai/docs/console/models/), which is what runs here. | Only for the user's [own internal use](https://opencode.ai/legal/terms-of-service), and no second account to get around limits. It also forbids extracting output by program. |
| Google Antigravity | [Its terms](https://antigravity.google/terms/) name and permit what Riggy and Zed do: another interface through ACP, use as a tool or subagent of another agent, MCP servers, rules, skills and hooks. | Its sign-in tokens may not be used in other programs. |

**Conversations and training**, for the user to decide:

- Claude Code, Codex and Antigravity may use conversations to improve their models unless the user changes that in the settings of the account. Anthropic does so even then with [feedback and conversations flagged for safety](https://www.anthropic.com/legal/consumer-terms).
- In OpenCode it depends on the model: some free ones [keep nothing, others use the data to improve the model](https://opencode.ai/docs/console/models/).

**Names and colors:** Riggy names the agents in plain text and shows none of their logos. Whether a mascot may wear colors taken from a logo is not clearly settled:

- OpenCode wants its colors used [for the logo and the wordmark only](https://opencode.ai/brand).
- Google does not want its [distinctive color combinations](https://about.google/brand-resource-center/guidance/) imitated.
- OpenAI wants [a name, logo and design that cannot be confused](https://openai.com/brand/) with its own.
- Anthropic's pages say nothing about colors on something that is not its logo.

The colors stay for now. If one of them objects, its mascot gets others.

## Search engines

| Engine | State | What its terms say |
|---|---|---|
| Google | on | Unclear. SearXNG asks the address of Google's Programmable Search Element. The [terms for websites that embed it](https://support.google.com/programmable-search/answer/1714300?hl=en) forbid automated queries and mixing its results with others. Whether they bind somebody who searches on their own computer is open. Google's `robots.txt` for that address allows nearly nothing. |
| DuckDuckGo | on | Its [acceptable use policy](https://duckduckgo.com/acceptable-use) forbids disturbing the service and access without authorization, but does not name programs that search. |
| Qwant | off | Unclear: the general terms forbid unauthorized access and do not name programs that search. |
| Mojeek, Startpage, Yahoo | off, with a warning | They do not allow programs or want to be asked first. |
| Google Scholar, Semantic Scholar | off, with a warning | Their `robots.txt` closes the addresses used to programs. |
| PubMed | off, with a warning | Programs are welcome, with [at most three requests per second](https://www.ncbi.nlm.nih.gov/books/NBK25497/). Software that uses it has to show its users NCBI's disclaimer and copyright notice. |

The sources for the engines with a warning are in [Interfaces](interfaces.md#for-agents-search), as are the limits of arXiv and OpenAlex.

- Semantic Scholar also has [an official interface](https://www.semanticscholar.org/product/api) that is open to programs without a key. Riggy does not use it yet.
- SearXNG's own licence says nothing about the search engines: being allowed to run it is not being allowed to ask them.

## VPN and browser

- **A VPN protects the user's address.** It is never a way to ask more often than a service allows. Riggy also never uses it to get around the block of an engine with a warning.
- **Proton VPN** permits automated access as long as the traffic [cannot be told from that of a human user](https://proton.me/legal/terms). Whether an agent that reads single pages fits that is unclear, so the pauses between requests matter here too.
- **Chrome for Testing**, the browser for reading, is made for automation. Google says it should only be used for [trustworthy content](https://developer.chrome.com/docs/automation-and-testing/chrome-for-testing), while agents may open any page. Riggy never starts it without the protection that locks web pages in.
