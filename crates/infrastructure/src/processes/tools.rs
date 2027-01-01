//! Programs of others that agents reach through Riggy.

use std::io::{self, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;

use riggy_domain::ports::{Pipes, ToolProgram};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::child::bound_child;
use crate::files::replace;

pub struct PipedProgram {
    name: &'static str,
    /// The program with its arguments.
    command: Vec<String>,
    /// What it gets besides Riggy's own variables.
    variables: Vec<(&'static str, String)>,
    /// Where its tools are kept.
    folder: PathBuf,
}

/// The tools of a program in their file. Another command is another program, with other tools.
#[derive(Serialize, Deserialize)]
struct Known {
    command: Vec<String>,
    tools: Vec<Value>,
}

impl PipedProgram {
    pub fn new(name: &'static str, command: Vec<String>, folder: PathBuf) -> Self {
        Self {
            name,
            command,
            variables: Vec::new(),
            folder,
        }
    }

    pub fn with(mut self, variable: &'static str, value: Option<String>) -> Self {
        self.variables.extend(value.map(|value| (variable, value)));
        self
    }

    fn tools_file(&self) -> PathBuf {
        self.folder.join(format!("{}.json", self.name))
    }
}

impl ToolProgram for PipedProgram {
    fn name(&self) -> &str {
        self.name
    }

    fn is_installed(&self) -> bool {
        command(&self.command).is_ok()
    }

    fn start(&self) -> Result<Pipes, String> {
        let mut command = command(&self.command)?;
        // In a group of its own, since a Ctrl+C in the agent's terminal would end it before its tabs are closed.
        command
            .envs(self.variables.iter().cloned())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .process_group(0);
        let (sender, pipes) = mpsc::channel();
        // The program ends with the thread that has started it, so that one waits for its end.
        std::thread::spawn(move || match bound_child(&mut command) {
            Ok(mut child) => {
                let ends = child.stdin.take().zip(child.stdout.take());
                let pipes = ends.map(|(input, output)| Pipes {
                    input: Box::new(input),
                    output: Box::new(BufReader::new(output)),
                });
                let _ = sender.send(pipes.ok_or_else(|| "it has no pipes".into()));
                let _ = child.wait();
            }
            Err(err) => {
                let _ = sender.send(Err(err.to_string()));
            }
        });
        pipes.recv().map_err(|err| err.to_string())?
    }

    fn known_tools(&self) -> Option<Vec<Value>> {
        let text = std::fs::read_to_string(self.tools_file()).ok()?;
        let known: Known = serde_json::from_str(&text).ok()?;
        (known.command == self.command).then_some(known.tools)
    }

    fn keep_tools(&self, tools: &[Value]) {
        let known = Known {
            command: self.command.clone(),
            tools: tools.to_vec(),
        };
        let written = serde_json::to_string(&known)
            .map_err(io::Error::from)
            .and_then(|text| replace(&self.tools_file(), &text));
        if let Err(err) = written {
            eprintln!("riggy: cannot keep the tools of {}: {err}", self.name);
        }
    }
}

/// `words` as a command, or the name of the program that is not installed. Programs that the desktop starts often lack the user's own folder in `PATH`, where `uv tool install` puts them.
pub fn command(words: &[String]) -> Result<Command, String> {
    let (program, arguments) = words.split_first().ok_or("there is no command")?;
    let file = installed(program.as_ref());
    let mut command = Command::new(file.ok_or_else(|| format!("{program} is not installed"))?);
    command.args(arguments);
    Ok(command)
}

/// The file of a program that is given by its path or its name, if it is on this computer.
pub fn installed(program: &Path) -> Option<PathBuf> {
    let own = std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/bin"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    program_file(program, std::env::split_paths(&path).chain(own))
}

/// The file of a program that is named by its path or lies in one of `folders`.
fn program_file(program: &Path, folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_program = |file: &PathBuf| {
        file.metadata()
            .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    };
    if program.components().count() > 1 {
        Some(program.into()).filter(is_program)
    } else {
        folders.map(|folder| folder.join(program)).find(is_program)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, Write};

    use super::*;

    fn program(words: &[&str]) -> PipedProgram {
        let folder = std::env::temp_dir().join(format!("riggy-tools-{}", std::process::id()));
        PipedProgram::new(
            "Test",
            words.iter().map(|&word| word.into()).collect(),
            folder,
        )
    }

    #[test]
    fn the_tools_are_kept_for_this_command_only() {
        let tools = [serde_json::json!({ "name": "browser" })];
        assert_eq!(program(&["one"]).known_tools(), None);
        program(&["one"]).keep_tools(&tools);
        assert_eq!(program(&["one"]).known_tools().unwrap(), tools);
        assert_eq!(program(&["one", "more"]).known_tools(), None);
        std::fs::remove_dir_all(program(&[]).folder).unwrap();
    }

    #[test]
    fn a_program_answers_until_its_input_is_closed() {
        let cat = program(&["cat"]);
        assert!(cat.is_installed());
        let mut pipes = cat.start().unwrap();
        writeln!(pipes.input, "Hello").unwrap();
        let mut line = String::new();
        pipes.output.read_line(&mut line).unwrap();
        assert_eq!(line, "Hello\n");
        drop(pipes.input);
        assert_eq!(pipes.output.read_line(&mut line).unwrap(), 0);
    }

    #[test]
    fn a_missing_program_is_named() {
        for missing in ["riggy-no-such-program", "/no/such/program"] {
            let missing_program = program(&[missing]);
            assert!(!missing_program.is_installed());
            assert_eq!(
                missing_program.start().err().unwrap(),
                format!("{missing} is not installed")
            );
        }
    }
}
