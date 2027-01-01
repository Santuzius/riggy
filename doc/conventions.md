# Conventions

## Language
- Everything in the repository is English: code, comments, names of objects, materials and files in Blender and Godot, documents, commit messages. Only what Riggy says or shows to the user exists in other languages too.
- One continuous line per paragraph, list item or comment; the editor wraps it. Break a line only where the break means something.

## Code
- Rust follows `rustfmt` with its defaults: `cargo fmt --check` stays clean, and `cargo clippy --workspace --all-targets` has no warnings.
- No GDScript. Logic is Rust; how something looks and moves are Godot files (scenes, shaders, animations), so it can be seen and changed in the editor.
- A function is named after what it returns (`free_area`, `spoken_text`), a name that holds several values is plural.
- Which layer may use which: [architecture.md](architecture.md#layers). A rule in the way of a feature is discussed and changed there first.

## Tests
- A test comes with the behaviour it checks. Services are tested with fakes behind the ports, pronunciation with one table per language.
- A test never needs the speech server, a graphics card, the network or the licensed room. Checks that do need them are described on the page of their topic.
- Screenshots and window tests run in an invisible session, never on the user's desktop without asking.

## Commits
- Work happens on `main`; one commit per logically separate change, and each commit builds.
- `:gitmoji: Imperative summary` of about 50 characters, with a body only if the reason is not obvious. The subject describes the change itself, never a step of the plan. Codes: [gitmoji.dev](https://gitmoji.dev).
- A finished point is removed from the [plan](plan.md) in the same commit; what lasts of it goes into its decisions or the other pages of `doc/`.

## Files
- Models, textures and scenes in this repository must allow being passed on; their credits and license text are committed with them, in the same folder, and [LICENSING.md](../LICENSING.md) lists them. That file must not be called `LICENSE.md`, or GitHub no longer lists Riggy as AGPL. Anything else belongs in `assets/private/`, which git ignores.
- Temporary files go to `temp/`, also ignored, one dated folder per task.
- `archive/*` branches and the tag `bevy-final` are read-only: the version before the rebuild. Code taken over from there is named in the commit.
