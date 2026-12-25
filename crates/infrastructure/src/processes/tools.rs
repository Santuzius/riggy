//! Programs of others that agents reach through Riggy.

use std::io::BufReader;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;

use riggy_domain::ports::{Pipes, ToolProgram};

use super::child::bound_child;

pub struct PipedProgram {
    name: &'static str,
    /// The program with its arguments.
    command: Vec<String>,
}

impl PipedProgram {
    pub fn new(name: &'static str, command: Vec<String>) -> Self {
        Self { name, command }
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
}

/// `words` as a command, or the name of the program that is not installed. Programs that the desktop starts often lack the user's own folder in `PATH`, where `uv tool install` puts them.
pub fn command(words: &[String]) -> Result<Command, String> {
    let (program, arguments) = words.split_first().ok_or("there is no command")?;
    let own = std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/bin"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&path).chain(own);
    let mut command = Command::new(
        program_file(program, folders).ok_or_else(|| format!("{program} is not installed"))?,
    );
    command.args(arguments);
    Ok(command)
}

/// The file of a program that is named by its path or lies in one of `folders`.
fn program_file(program: &str, folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_program = |file: &PathBuf| {
        file.metadata()
            .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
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
        PipedProgram::new("Test", words.iter().map(|&word| word.into()).collect())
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
