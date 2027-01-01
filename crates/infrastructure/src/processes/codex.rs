//! Codex runs commands of the user at the end of each turn ([Stop hooks](https://learn.chatgpt.com/docs/hooks)), and the turn goes on as long as they run, without a request to its model. Riggy enters one of its own there with Codex's own server, which also confirms it: Codex skips commands that nobody has confirmed.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use riggy_domain::agent_programs::HOLD_CODEX;
use serde_json::{Value, json};

use super::tools::installed;
use crate::files::folders;

/// How long Codex may hold a turn, in seconds: a day.
const LONGEST: u32 = 24 * 60 * 60;
/// How long its server may take to answer. It usually needs less than a second.
const PATIENCE: Duration = Duration::from_secs(20);

/// The program, from the system or the one that the Zed editor has fetched.
pub fn program() -> Option<PathBuf> {
    installed(Path::new("codex")).or_else(|| of_zed(&folders::data()))
}

fn of_zed(data: &Path) -> Option<PathBuf> {
    let modules = data.join("zed/external_agents/registry/npx/codex-acp/node_modules/@openai");
    let inside = |folder: PathBuf| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path())
    };
    inside(modules)
        .flat_map(|package| inside(package.join("vendor")))
        .map(|build| build.join("bin/codex"))
        .find_map(|file| installed(&file))
}

fn settings_file() -> PathBuf {
    let own = std::env::var_os("CODEX_HOME").map(PathBuf::from);
    let folder = own.unwrap_or_else(|| folders::in_home("~/.codex"));
    folder.join("config.toml")
}

fn settings() -> Result<Value, String> {
    let file = settings_file();
    match std::fs::read_to_string(&file) {
        Ok(text) => read(&text).map_err(|err| format!("{}: {err}", file.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(err) => Err(format!("{}: {err}", file.display())),
    }
}

fn read(settings: &str) -> Result<Value, String> {
    toml::from_str(settings).map_err(|err: toml::de::Error| err.message().to_owned())
}

/// Whether Codex runs `command` at the end of each turn.
pub fn is_held(command: &str) -> bool {
    settings().is_ok_and(|settings| is_confirmed(&settings, command))
}

/// Whether the command stands in Codex's settings, is confirmed and not switched off.
fn is_confirmed(settings: &Value, command: &str) -> bool {
    let Some(states) = settings["hooks"]["state"].as_object() else {
        return false;
    };
    let is_on = |group: usize, place: usize| {
        let place = format!("config.toml:stop:{group}:{place}");
        states.iter().any(|(key, state)| {
            key.ends_with(&place) && state["trusted_hash"].is_string() && state["enabled"] != false
        })
    };
    groups(settings).iter().enumerate().any(|(number, group)| {
        let hooks = group["hooks"].as_array().into_iter().flatten();
        hooks
            .enumerate()
            .any(|(place, hook)| hook["command"] == command && is_on(number, place))
    })
}

/// The commands at the end of a turn, as they stand in the settings.
fn groups(settings: &Value) -> Vec<Value> {
    let groups = settings["hooks"]["Stop"].as_array();
    groups.cloned().unwrap_or_default()
}

/// Whether Riggy has entered this command.
fn is_riggys(hook: &Value) -> bool {
    let command = hook["command"].as_str().unwrap_or_default();
    command.split(' ').next_back() == Some(HOLD_CODEX)
}

/// These groups with `command` at the end, or without it. One of an earlier Riggy in another place goes in any case, and everything else stays.
fn with_command(groups: Vec<Value>, command: Option<&str>) -> Vec<Value> {
    let others = groups.into_iter().filter_map(|mut group| {
        let hooks = group["hooks"].as_array_mut()?;
        let before = hooks.len();
        hooks.retain(|hook| !is_riggys(hook));
        (hooks.len() == before || !hooks.is_empty()).then_some(group)
    });
    let own = command.map(|command| {
        json!({ "hooks": [{
            "type": "command",
            "command": command,
            "timeout": LONGEST,
            "statusMessage": "Asking Riggy for tasks",
        }] })
    });
    others.chain(own).collect()
}

/// Has Codex run `command` at the end of each turn, or not any more.
pub fn hold(command: &str, is_on: bool) -> Result<(), String> {
    let mut server = Server::started()?;
    let groups = with_command(groups(&settings()?), is_on.then_some(command));
    let before = server.hooks()?;
    let groups = if groups.is_empty() {
        Value::Null
    } else {
        groups.into()
    };
    let state = |hook: &Value| format!("hooks.state.{}", hook["key"]);
    let old = before.iter().filter(|hook| is_riggys(hook));
    let old = old.map(|hook| (state(hook), Value::Null));
    let edits: Vec<_> = old.chain([("hooks.Stop".into(), groups)]).collect();
    server.write(&edits)?;
    // Codex confirms a command by its place, which others may have changed by this.
    let confirmed: Vec<_> = before.iter().filter(|hook| is_trusted(hook)).collect();
    let now = server.hooks()?;
    let is_own = |hook: &Value| is_on && hook["command"] == command;
    let was_confirmed = |hook: &Value| {
        let mut confirmed = confirmed.iter();
        confirmed.any(|known| known["currentHash"] == hook["currentHash"])
    };
    let edits: Vec<_> = now
        .iter()
        .filter(|hook| hook["eventName"] == "stop" && !is_trusted(hook))
        .filter(|hook| is_own(hook) || was_confirmed(hook))
        .map(|hook| {
            let place = format!("{}.trusted_hash", state(hook));
            (place, hook["currentHash"].clone())
        })
        .collect();
    if !edits.is_empty() {
        server.write(&edits)?;
    }
    if is_held(command) == is_on {
        Ok(())
    } else {
        Err("Codex has not taken it over".into())
    }
}

fn is_trusted(hook: &Value) -> bool {
    hook["trustStatus"] == "trusted"
}

/// Codex's own [server](https://learn.chatgpt.com/docs/app-server) for other programs, which changes its settings as it does itself.
struct Server {
    child: Child,
    input: ChildStdin,
    answers: Receiver<Value>,
    asked: u64,
}

impl Server {
    fn started() -> Result<Self, String> {
        let program = program().ok_or("Codex is not installed")?;
        let mut child = Command::new(program)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| err.to_string())?;
        let ends = child.stdin.take().zip(child.stdout.take());
        let (input, output) = ends.ok_or("it has no pipes")?;
        let (sender, answers) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str(&line) else {
                    continue;
                };
                if sender.send(message).is_err() {
                    return;
                }
            }
        });
        let mut server = Self {
            child,
            input,
            answers,
            asked: 0,
        };
        let client = json!({ "name": "riggy", "version": env!("CARGO_PKG_VERSION") });
        server.ask("initialize", &json!({ "clientInfo": client }))?;
        server.send(&json!({ "method": "initialized" }))?;
        Ok(server)
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.input, "{message}").map_err(|err| err.to_string())
    }

    fn ask(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        self.asked += 1;
        let id = self.asked;
        self.send(&json!({ "id": id, "method": method, "params": params }))?;
        let until = Instant::now() + PATIENCE;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let answer = self.answers.recv_timeout(left);
            let mut answer = answer.map_err(|_| "Codex does not answer")?;
            // It tells other things in between.
            if answer["id"] != id {
                continue;
            }
            if let Some(reason) = answer["error"]["message"].as_str() {
                return Err(reason.into());
            }
            return Ok(answer["result"].take());
        }
    }

    /// The commands that Codex knows, with their places and whether they are confirmed.
    fn hooks(&mut self) -> Result<Vec<Value>, String> {
        // Projects can have some of their own.
        let folder = std::env::home_dir().unwrap_or_default();
        let listed = self.ask("hooks/list", &json!({ "cwds": [folder] }))?;
        let hooks = listed["data"][0]["hooks"].as_array();
        Ok(hooks.cloned().unwrap_or_default())
    }

    fn write(&mut self, edits: &[(String, Value)]) -> Result<(), String> {
        let edit = |(place, value): &(String, Value)| json!({ "keyPath": place, "value": value, "mergeStrategy": "replace" });
        let edits: Vec<_> = edits.iter().map(edit).collect();
        let wanted = json!({ "edits": edits, "reloadUserConfig": true });
        self.ask("config/batchWrite", &wanted).map(|_| ())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND: &str = "riggy hold-codex";

    #[test]
    fn only_a_confirmed_command_counts() {
        let settings = |state: &str| {
            let text = format!(
                "model = \"a\"\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"beep\"\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"{COMMAND}\"\n{state}"
            );
            read(&text).unwrap()
        };
        let state = |place: &str, more: &str| {
            settings(&format!(
                "[hooks.state.\"/home/me/.codex/config.toml:stop:{place}\"]\ntrusted_hash = \"sha256:a\"\n{more}"
            ))
        };
        assert!(is_confirmed(&state("1:0", ""), COMMAND));
        assert!(!is_confirmed(&state("1:0", ""), "/other/riggy hold-codex"));
        assert!(!is_confirmed(&state("1:0", "enabled = false"), COMMAND));
        // This one confirms the other command.
        assert!(!is_confirmed(&state("0:0", ""), COMMAND));
        assert!(!is_confirmed(&settings(""), COMMAND));
        assert!(!is_confirmed(&json!({}), COMMAND));
    }

    #[test]
    fn the_commands_of_the_user_stay() {
        let hook = |command: &str| json!({ "type": "command", "command": command });
        let group = |commands: &[&str]| {
            let hooks: Vec<_> = commands.iter().map(|command| hook(command)).collect();
            json!({ "hooks": hooks })
        };
        let before = vec![
            group(&["beep", "'/old place/Riggy.AppImage' hold-codex"]),
            group(&["riggy hold-codex"]),
            group(&["riggy repeat"]),
        ];
        let without = [group(&["beep"]), group(&["riggy repeat"])];
        assert_eq!(with_command(before.clone(), None), without);
        let with = with_command(before, Some(COMMAND));
        assert_eq!(with[..2], without);
        assert_eq!(with[2]["hooks"][0]["command"], COMMAND);
        assert_eq!(with_command(with.clone(), Some(COMMAND)), with);
        assert!(with_command(vec![with[2].clone()], None).is_empty());
    }
}
