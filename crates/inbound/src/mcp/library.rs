//! The tool `load_skills`: hands the user's skills to every agent, whether it knows skills or not.

use std::sync::Mutex;

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::McpServer;
use riggy_domain::settings::Settings;
use riggy_domain::skills::{Skill, shortened};
use serde_json::{Value, json};

use super::{Agent, Effect, Present, Tools, annotations, failed, text};

/// Characters that the descriptions of all skills share in the instructions, so that no agent cuts the last ones off.
const DESCRIPTIONS: usize = 3000;
/// The longest skill that a call returns, in bytes. Agents cut off results that are much longer.
const LONGEST: usize = 60_000;

/// The user's skills at this moment.
pub type Shelf<'a> = dyn Fn() -> Vec<Skill> + Sync + 'a;

pub struct Library<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    skills: &'a Shelf<'a>,
    /// The tools as the agent knows them.
    told: Mutex<Vec<Value>>,
}

impl<'a> Library<'a> {
    pub fn new(agent: Agent<'a>, settings: &'a Present<'a>, skills: &'a Shelf<'a>) -> Self {
        Self {
            agent,
            settings,
            skills,
            told: Mutex::default(),
        }
    }

    /// The skills that this agent may load, those first that it has to; none if the user has switched them off.
    fn offered(&self) -> Option<(Vec<Skill>, Vec<Skill>)> {
        let settings = (self.settings)();
        settings.servers.library.then(|| {
            let name = self.agent.caller().name;
            offered(&settings, &(self.skills)(), &name)
        })
    }

    fn list(&self) -> Vec<Value> {
        let offered = self
            .offered()
            .map(|(first, others)| [first, others].concat());
        let skills = offered.filter(|skills| !skills.is_empty());
        skills.map(|skills| tool(&skills)).into_iter().collect()
    }

    fn load(&self, arguments: &Value) -> Value {
        let Some((first, others)) = self.offered() else {
            return failed("The user has switched skills off in Riggy's settings.");
        };
        let skills = [first, others].concat();
        // Some agents write a single name without a list.
        let names: Vec<&str> = match &arguments["names"] {
            Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
            Value::String(name) => vec![name],
            _ => Vec::new(),
        };
        let find = |name: &&str| skills.iter().find(|skill| skill.name == *name);
        let unknown: Vec<&str> = names
            .iter()
            .filter(|name| find(name).is_none())
            .copied()
            .collect();
        if names.is_empty() || !unknown.is_empty() {
            let there = listed(&skills);
            return failed(format!(
                "No such skill: {}. There are: {there}.",
                unknown.join(", ")
            ));
        }
        let loaded: Vec<String> = names.iter().filter_map(find).map(written).collect();
        text(loaded.join("\n\n---\n\n"))
    }
}

impl Tools for Library<'_> {
    const NAME: &'static str = McpServer::Library.name();
    const TITLE: &'static str = "Riggy's library";
    const SIDE_BY_SIDE: bool = false;

    fn meet(&self, agent: &str) {
        self.agent.meet(agent);
    }

    fn instructions(&self) -> Option<String> {
        let (first, others) = self.offered()?;
        instructions(&first, &others)
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        let list = self.list();
        self.told.lock().unwrap().clone_from(&list);
        (list, false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        (tool == "load_skills").then(|| self.load(arguments))
    }

    fn adapt(&self) -> bool {
        let list = self.list();
        let mut told = self.told.lock().unwrap();
        let is_other = *told != list;
        *told = list;
        is_other
    }

    fn leave(&self) {
        self.agent.leave();
    }
}

/// The skills for the agent with this name: those that it has to load at the beginning, and the others. What stands in its rules already is left out.
fn offered(settings: &Settings, skills: &[Skill], agent: &str) -> (Vec<Skill>, Vec<Skill>) {
    let mut programs = AgentProgram::ALL.into_iter();
    let program = programs.find(|program| program.name() == agent);
    let (always, needed) = settings.skills.sorted(skills, program);
    let has_rules = program.is_some_and(|program| settings.rules.file(program).is_some());
    let first = always.into_iter().filter(|_| !has_rules).cloned();
    (first.collect(), needed.into_iter().cloned().collect())
}

fn listed(skills: &[Skill]) -> String {
    let names: Vec<_> = skills.iter().map(|s| format!("`{}`", s.name)).collect();
    names.join(", ")
}

/// What the agent is told to do; none if there is no skill for it.
fn instructions(first: &[Skill], others: &[Skill]) -> Option<String> {
    let mut parts = Vec::new();
    if !first.is_empty() {
        parts.push(format!("Load these skills with `load_skills` before your first answer, and again after your context was compacted; they always apply: {}.", listed(first)));
    }
    if !others.is_empty() {
        parts.push(format!("Before a task that one of these skills of the user fits, load it with `load_skills`, once per conversation: {}.", listed(others)));
        let share = DESCRIPTIONS / others.len();
        let lines: Vec<_> = others
            .iter()
            .map(|skill| {
                let what = shortened(&skill.description, share.saturating_sub(skill.name.len()));
                format!("- `{}`: {what}", skill.name)
            })
            .collect();
        parts.push(lines.join("\n"));
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

fn tool(skills: &[Skill]) -> Value {
    json!({
        "name": "load_skills",
        "description": format!("Load skills of the user: instructions for one kind of task each, which you then follow. There are: {}.", listed(skills)),
        "inputSchema": {
            "type": "object",
            "properties": {
                "names": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "The names of the skills." },
            },
            "required": ["names"],
        },
        "annotations": annotations(Effect::None),
    })
}

/// The skill as the agent gets it.
fn written(skill: &Skill) -> String {
    let Skill {
        name, text, file, ..
    } = skill;
    if text.len() > LONGEST {
        return format!("Skill `{name}`: it is too long for this answer. Read it in parts: {file}");
    }
    let place = skill.folder.as_ref().map(|folder| {
        format!("\n\nThe files it names are in `{folder}`; read them there when you need them.")
    });
    format!("Skill `{name}`{}\n\n{text}", place.unwrap_or_default())
}

/// The help of `riggy mcp library`, with the skills of these settings.
pub fn help(settings: &Settings, skills: &[Skill]) -> String {
    let (first, others) = offered(settings, skills, "");
    format!(
        "riggy mcp library: MCP server (stdio) with the tool `load_skills(names)`, which hands the user's skills to the agent.\n\nUsage: riggy mcp library [--help]\n\n# Instructions for the agent\n\n{}\n",
        instructions(&first, &others).unwrap_or_else(|| "There is no skill.".into())
    )
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::AgentId;
    use riggy_domain::skills::SkillUse;

    use super::super::fakes::FakeEvents;
    use super::super::{Changes, INSTRUCTIONS_LIMIT, serve};
    use super::*;

    fn skill(name: &str, description: &str, text: &str) -> Skill {
        let text = format!("---\nname: {name}\ndescription: {description}\n---\n{text}");
        let file = format!("/skills/{name}/SKILL.md");
        Skill::read(&text, name, file, Some(format!("/skills/{name}")))
    }

    fn settings() -> Settings {
        let mut settings = Settings::default();
        settings.servers.library = true;
        settings.skills.uses = [
            ("talk".into(), SkillUse::AlwaysClaudeCode),
            ("old".into(), SkillUse::Off),
        ]
        .into();
        settings
    }

    fn shelf() -> Vec<Skill> {
        vec![
            skill("jobs", "Find jobs", "Search."),
            skill("old", "", "Old."),
            skill("talk", "Talk well", "Be brief."),
        ]
    }

    /// The replies to an agent with this name that greets, asks for the tools and loads these skills.
    fn replies(settings: &Settings, agent: &str, names: &Value) -> Vec<Value> {
        replies_with(settings, agent, names, &shelf)
    }

    fn replies_with(settings: &Settings, agent: &str, names: &Value, shelf: &Shelf) -> Vec<Value> {
        let events = FakeEvents::default();
        let present = || settings.clone();
        let library = Library::new(Agent::new(&events, AgentId(1), Vec::new()), &present, shelf);
        let lines = [
            ("initialize", json!({ "clientInfo": { "name": agent } })),
            ("tools/list", json!({})),
            (
                "tools/call",
                json!({ "name": "load_skills", "arguments": { "names": names } }),
            ),
        ];
        let input: String = lines
            .iter()
            .map(|(method, params)| {
                let line = json!({ "id": 1, "method": method, "params": params });
                format!("{line}\n")
            })
            .collect();
        let mut output = Vec::new();
        serve(&library, &Changes::default(), input.as_bytes(), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        let replies = output.lines().map(|l| serde_json::from_str(l).unwrap());
        replies
            .map(|mut reply: Value| reply["result"].take())
            .collect()
    }

    fn said(result: &Value) -> &str {
        result["content"][0]["text"].as_str().unwrap()
    }

    #[test]
    fn an_agent_learns_of_its_skills_and_loads_them() {
        let [hello, tools, loaded] =
            &replies(&settings(), "claude-code", &json!(["jobs", "talk"]))[..]
        else {
            panic!("other replies");
        };
        let told = hello["instructions"].as_str().unwrap();
        assert!(told.starts_with("Load these skills"));
        assert!(told.contains("always apply: `talk`."));
        assert!(told.ends_with("`jobs`.\n\n- `jobs`: Find jobs"));
        assert_eq!(tools["tools"][0]["annotations"]["readOnlyHint"], true);
        assert!(!tools.to_string().contains("`old`"));
        assert!(said(loaded).contains("Search.\n\n---\n\nSkill `talk`"));
        assert!(said(loaded).contains("`/skills/talk`"));
        assert!(loaded["isError"].is_null());
    }

    #[test]
    fn what_stands_in_the_rules_is_not_told_twice() {
        let mut settings = settings();
        settings.rules.claude_code.on = true;
        let hello = &replies(&settings, "Claude Code", &json!([]))[0];
        assert!(!hello.to_string().contains("talk"));
        // The other one has it for its tasks.
        let hello = &replies(&settings, "codex-mcp-client", &json!([]))[0];
        assert!(hello.to_string().contains("- `talk`: Talk well"));
    }

    #[test]
    fn a_wrong_name_is_answered_with_the_right_ones() {
        let loaded = &replies(&settings(), "Codex", &json!(["old"]))[2];
        assert_eq!(loaded["isError"], true);
        assert!(said(loaded).contains("`jobs`, `talk`"));
        let single = &replies(&settings(), "Codex", &json!("jobs"))[2];
        assert!(said(single).contains("Search."));
    }

    #[test]
    fn switched_off_it_offers_nothing() {
        let [hello, tools, loaded] = &replies(&Settings::default(), "Codex", &json!(["jobs"]))[..]
        else {
            panic!("other replies");
        };
        assert!(hello["instructions"].is_null());
        assert_eq!(tools["tools"], json!([]));
        assert_eq!(loaded["isError"], true);
    }

    #[test]
    fn antigravity_sees_its_always_on_skills_unless_the_rules_already_hold_them() {
        let mut settings = settings();
        settings
            .skills
            .uses
            .insert("talk".into(), SkillUse::AlwaysAntigravity);
        let hello = &replies(&settings, "antigravity-client", &json!([]))[0];
        assert!(
            hello["instructions"]
                .as_str()
                .unwrap()
                .contains("always apply: `talk`.")
        );

        settings.rules.antigravity.on = true;
        let hello = &replies(&settings, "antigravity-client", &json!([]))[0];
        assert!(!hello.to_string().contains("talk"));
        let hello = &replies(&settings, "Codex", &json!([]))[0];
        assert!(hello.to_string().contains("- `talk`: Talk well"));
    }

    #[test]
    fn an_oversized_shelf_stays_within_the_wire_instruction_limit() {
        let shelf = || {
            (0..400)
                .map(|id| skill(&format!("skill-{id}"), "説明", ""))
                .collect()
        };
        let reply = &replies_with(&settings(), "antigravity-client", &json!([]), &shelf)[0];
        let instructions = reply["instructions"].as_str().unwrap();
        assert!(instructions.chars().count() <= INSTRUCTIONS_LIMIT);
        assert!(instructions.ends_with('…'));
    }

    #[test]
    fn many_long_descriptions_fit_into_the_instructions() {
        let skills: Vec<_> = (0..40)
            .map(|number| skill(&format!("skill-{number}"), &"word ".repeat(200), ""))
            .collect();
        let told = instructions(&[], &skills).unwrap();
        assert!(told.chars().count() <= 4096, "{}", told.chars().count());
        assert!(told.contains("- `skill-39`: word"));
    }
}
