//! What all agents are to know: the user's skills, and the section that Riggy keeps in the agents' own files with rules.

use godot::classes::{HSeparator, OptionButton, VBoxContainer};
use godot::obj::{Gd, NewAlloc};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::McpServer;
use riggy_domain::rules::RulesSettings;
use riggy_domain::settings::Settings;
use riggy_domain::skills::{SkillOutline, SkillSettings, SkillUse, shortened};

use super::setup::{agents, skills};
use crate::settings::desk::Desk;
use crate::settings::entries::Server;
use crate::settings::rows::{Page, Part, SharedDesk, label, option_button, row};

const USES: [(&str, SkillUse); 6] = [
    ("Off", SkillUse::Off),
    ("When needed", SkillUse::WhenNeeded),
    ("Always", SkillUse::Always),
    ("Always in Claude Code", SkillUse::AlwaysClaudeCode),
    ("Always in Codex", SkillUse::AlwaysCodex),
    ("Always in Antigravity", SkillUse::AlwaysAntigravity),
];
/// As much of a description as fits into two lines.
const DESCRIPTION: usize = 110;

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Rules for your agents");
    page.add(&label(
        "Every agent reads a file with your rules when it starts. Riggy can keep a section there that tells it to use Riggy, and that holds the skills that always apply. What you write around this section stays; changes inside it are lost, since Riggy writes it anew.",
        "Hint",
    ));
    rules(
        &mut page,
        (AgentProgram::ClaudeCode, RulesSettings::CLAUDE_CODE),
        |s| &mut s.rules.claude_code.on,
        |s| &mut s.rules.claude_code.path,
    );
    rules(
        &mut page,
        (AgentProgram::Codex, RulesSettings::CODEX),
        |s| &mut s.rules.codex.on,
        |s| &mut s.rules.codex.path,
    );
    rules(
        &mut page,
        (AgentProgram::Antigravity, RulesSettings::ANTIGRAVITY),
        |s| &mut s.rules.antigravity.on,
        |s| &mut s.rules.antigravity.path,
    );

    page.group("Library");
    skills(&mut page);
    page.text(
        "Folder",
        "With a folder for each skill; empty for the one of Riggy",
        SkillSettings::USUAL_FOLDER,
        |s| &mut s.skills.folder,
    );
    page.only_while(|desk| desk.settings().hand_out_skills());

    page.group("Your skills");
    page.group_while(|desk| desk.settings().hand_out_skills());
    page.add(&label(
        "\"Always\" puts the whole skill into the section with rules, or lets the agent load it first where there is no section. \"When needed\" needs the library: the agent then knows what the skill is for and loads it for a task that fits.",
        "Hint",
    ));
    list(&mut page);

    page.group("Agents that know the library");
    page.group_while(|desk| desk.settings().servers.library);
    page.add(&label(
        "Each agent has to know it once. Start it anew afterwards.",
        "Hint",
    ));
    agents(&mut page, |desk| vec![library(desk)]);
    page
}

/// Riggy's server for skills.
pub(super) fn library(desk: &Desk) -> Server {
    (McpServer::Library, desk.offer().servers.library.clone())
}

/// Whether Riggy keeps its section for this agent, and in which file.
fn rules(
    page: &mut Page,
    (agent, usual): (AgentProgram, &str),
    on: Part<bool>,
    path: Part<String>,
) {
    let name = agent.name();
    let hint = format!("Riggy keeps its section in the rules of {name}");
    page.switch(name, &hint, on);
    page.text("File", "Empty for the usual one", usual, path);
    page.only_while(move |desk| *on(&mut desk.settings().clone()));
    let mut trouble = label("", "Hint");
    page.add_below(&trouble);
    page.keep_fresh(move |desk| {
        let troubles = &desk.offer().rules_trouble;
        let reason = troubles.iter().find(|(whose, _)| *whose == agent);
        trouble.set_visible(reason.is_some());
        if let Some((_, reason)) = reason {
            trouble.set_text(&format!("This does not work: {reason}."));
        }
    });
}

/// The skills in the user's folder, each with the choice when agents get it.
fn list(page: &mut Page) {
    let mut rows = VBoxContainer::new_alloc();
    rows.set_theme_type_variation("Rows");
    page.add(&rows);
    let desk = page.desk();
    let mut shown: Option<Vec<SkillOutline>> = None;
    let mut choices: Vec<Gd<OptionButton>> = Vec::new();
    page.keep_fresh(move |state| {
        let skills = &state.offer().skills;
        // The rows stay while they are right: one of the choices may be open just now.
        if shown.as_ref() != Some(skills) {
            shown = Some(skills.clone());
            choices.clear();
            for mut old in rows.get_children().iter_shared() {
                old.queue_free();
            }
            for skill in skills {
                if !choices.is_empty() {
                    rows.add_child(&HSeparator::new_alloc());
                }
                let choice = choice(&desk, &skill.name);
                let what = shortened(&skill.description, DESCRIPTION);
                rows.add_child(&row(&skill.name, &what, &choice));
                choices.push(choice);
            }
            if skills.is_empty() {
                let nothing = "There is no skill in this folder.";
                rows.add_child(&label(nothing, "Hint"));
            }
        }
        for (skill, choice) in skills.iter().zip(&mut choices) {
            let present = state.settings().skills.use_of(&skill.name);
            let number = USES.iter().position(|(_, value)| *value == present);
            choice.select(number.map_or(-1, |number| number as i32));
        }
    });
}

/// When agents get the skill with this name.
fn choice(desk: &SharedDesk, skill: &str) -> Gd<OptionButton> {
    let mut control = option_button();
    for (written, _) in USES {
        control.add_item(written);
    }
    let (desk, skill) = (desk.clone(), skill.to_owned());
    control.signals().item_selected().connect(move |chosen| {
        let (_, value) = USES[chosen as usize];
        let change = |settings: &mut Settings| {
            settings.skills.uses.insert(skill.clone(), value);
        };
        desk.borrow_mut().change(change);
    });
    control
}
