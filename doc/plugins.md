# Plugins for websites
`read_page` reads every page in the same way. Some websites need more: their lists hide behind filters, or they have a list of everything that only programs see. A plugin tells Riggy how such a website wants to be read. Agents do not notice it, they get a better text.

The ones for everybody are in a repository of their own, [riggy-plugins](https://github.com/Santuzius/riggy-plugins), which also lists the websites. Riggy has none of them inside: the user downloads them on the page "Browser" of the settings, and updates them there by click or once a day by itself (`updates` in `[reading]`, off by default). So a plugin can be changed or removed without a new Riggy. They lie in `~/.local/share/riggy/plugins`, in a folder named after the time of their version, which the next version replaces as a whole. Riggy takes only a pack with its signature, and never an older one. Without plugins it reads those websites like any other.

## A plugin of your own
Put a folder into `~/.config/riggy/plugins/`. A folder with the same name as a downloaded one takes its place. It counts from the next page on, without a restart; read the page with `anew`, since Riggy keeps pages for 10 minutes. A mistake in it is told in the notes of every page that is read.

The folder holds a description, `plugin.toml`:

```toml
name = "My shop"
websites = ["shop.example"]

[[pages]]
address = '^/search\?'
leave_out = [".advert"]
script = "list.js"
```

| In the file | |
|---|---|
| `name` | how the notes call the website |
| `websites` | its domains; subdomains belong to them |
| `marks` | for websites under any domain: regular expressions, one of which is in the HTML of the page |
| `pause` | the fewest seconds between two pages; the user's setting counts if it is longer |
| `one_at_a_time` | `true`: the next page waits until the one before is read, and all `websites` count as one |

Each `[[pages]]` is a kind of page; the first one that fits counts:

| In `[[pages]]` | |
|---|---|
| `address` | a regular expression for what follows the domain, beginning with `/`; without it every page fits |
| `add` | what the address gets at its end unless it is there, such as `all=true` |
| `agent_browser` | `true`: open it in the agent browser at once, since others get a question for humans |
| `wait_for` | an element without which the page is not there yet |
| `press` | elements to click, one after the other |
| `leave_out` | elements that are no part of the text |
| `script` | a file in the same folder that makes the text |

Elements are named by CSS selectors, and regular expressions are those of Rust's [`regex`](https://docs.rs/regex/latest/regex/#syntax). With `[[hints]]`, pages of other websites lead to this one: if `found` fits their HTML and `unless` does not fit the same place, the agent gets `text` as a note, in which `$1` stands for the first group of `found`.

## Scripts
A script is one function in JavaScript. It runs in the page after everything above, and what it returns takes the place of the text that Riggy would find:

```js
async (page, tools) => {
  const lamps = [...document.querySelectorAll('.lamp')];
  return { text: tools.table(lamps.map((lamp) => ({ Lamp: tools.text(lamp, 'h2'), Price: tools.text(lamp, '.price') }))), notes: [`${lamps.length} lamps`] };
}
```

- `page` has the `address` and the number of list `pages` that the agent wants. `tools` are the helpers in [`tools.js`](../crates/infrastructure/src/web_pages/scripts/tools.js), for tables, links and requests.
- `text` is Markdown. Without it, or if the script fails, Riggy reads the page like any other and says so.
- It can do what a script of the page could do, and nothing else: it cannot reach the user's files. In the browser for reading, which knows no sign-ins, the page's own rules against foreign requests are off. In the agent browser they stay, but there a script also acts with the user's sign-ins, so read what you take from others.
