//! What the user keeps for agents: skills, and rules that count for all projects.

use std::io;
use std::path::Path;

use riggy_domain::ports::AgentFiles;
use riggy_domain::rules::with_section;
use riggy_domain::skills::Skill;

use super::folders::in_home;
use super::replace;

/// The file every skill consists of.
const SKILL: &str = "SKILL.md";
/// What else lies in the folder of a skill without being for the agent.
const ABOUT: [&str; 2] = ["README", "LICENSE"];

pub struct UsersAgentFiles;

impl AgentFiles for UsersAgentFiles {
    fn skills(&self, folder: &str) -> Vec<Skill> {
        let folders = std::fs::read_dir(in_home(folder)).into_iter().flatten();
        let mut skills: Vec<_> = folders
            .flatten()
            .filter_map(|folder| skill(&folder.path()))
            .collect();
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        skills.dedup_by(|a, b| a.name == b.name);
        skills
    }

    fn keep_section(&self, file: &str, section: Option<&str>) -> Result<(), String> {
        let file = in_home(file);
        let fault = |err: &dyn std::fmt::Display| format!("{}: {err}", file.display());
        // The rules may be kept elsewhere: the target changes, and the link stays.
        let target = if file.is_symlink() {
            std::fs::canonicalize(&file).map_err(|err| fault(&err))?
        } else {
            file.clone()
        };
        let rules = match std::fs::read_to_string(&target) {
            Ok(rules) => Some(rules),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(fault(&err)),
        };
        let before = rules.as_deref().unwrap_or_default();
        let after = with_section(before, section).map_err(|err| fault(&err))?;
        if after == before {
            return Ok(());
        }
        if !target.parent().is_some_and(Path::is_dir) {
            return Err(fault(&"there is no such folder"));
        }
        let is_locked = |file: &Path| file.metadata().is_ok_and(|m| m.permissions().readonly());
        if is_locked(&target) {
            return Err(fault(&"the file is write-protected"));
        }
        replace(&target, &after).map_err(|err| fault(&err))
    }
}

/// The skill in this folder, if there is one.
fn skill(folder: &Path) -> Option<Skill> {
    let file = folder.join(SKILL);
    let text = std::fs::read_to_string(&file).ok()?;
    let others = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let has_more = others
        .map(|other| other.file_name().to_string_lossy().into_owned())
        .any(|name| {
            name != SKILL && !name.starts_with('.') && !ABOUT.iter().any(|it| name.starts_with(it))
        });
    let name = folder.file_name()?.to_string_lossy();
    Some(Skill::read(
        &text,
        &name,
        file.to_string_lossy().into(),
        has_more.then(|| folder.to_string_lossy().into()),
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = format!("riggy-agents-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn with(&self, file: &str, text: &str) -> String {
            let file = self.0.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file.to_string_lossy().into()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_folder_with_instructions_is_a_skill() {
        let folder = Folder::new("skills");
        folder.with("b/SKILL.md", "---\nname: b\n---\nB");
        folder.with("b/README.md", "About b");
        folder.with("a/SKILL.md", "---\nname: a\n---\nA");
        let script = folder.with("a/scripts/do.py", "");
        folder.with("notes/README.md", "No skill");
        let skills = UsersAgentFiles.skills(&folder.0.to_string_lossy());
        let names: Vec<_> = skills.iter().map(|skill| &*skill.name).collect();
        assert_eq!(names, ["a", "b"]);
        assert!(script.starts_with(skills[0].folder.as_ref().unwrap()));
        assert_eq!(skills[1].folder, None);
        assert_eq!(UsersAgentFiles.skills("/nowhere/at/all"), []);
    }

    #[test]
    fn a_link_to_the_rules_stays_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let folder = Folder::new("rules");
        let real = folder.with("kept/rules.md", "Be brief.\n");
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o600)).unwrap();
        let link = folder.0.join("AGENTS.md");
        symlink(&real, &link).unwrap();
        let section = riggy_domain::rules::section(
            riggy_domain::agent_programs::AgentProgram::Codex,
            &riggy_domain::settings::Settings::default(),
            &[],
        );
        let link_name = link.to_string_lossy();
        UsersAgentFiles
            .keep_section(&link_name, Some(&section))
            .unwrap();
        assert!(link.is_symlink());
        let rules = std::fs::read_to_string(&real).unwrap();
        assert_eq!(rules, format!("Be brief.\n\n{section}\n"));
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        UsersAgentFiles.keep_section(&link_name, None).unwrap();
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "Be brief.\n");
    }

    #[test]
    fn an_agent_that_is_not_there_gets_no_file() {
        let folder = Folder::new("missing");
        let file = folder.0.join(".codex/AGENTS.md");
        let name = file.to_string_lossy();
        assert_eq!(UsersAgentFiles.keep_section(&name, None), Ok(()));
        assert!(UsersAgentFiles.keep_section(&name, Some("text")).is_err());
        assert!(!file.parent().unwrap().exists());
    }
}
