//! The user's skills, and when agents get each of them.

use godot::classes::{HSeparator, OptionButton, VBoxContainer};
use godot::obj::{Gd, NewAlloc};
use riggy_domain::settings::Settings;
use riggy_domain::skills::{SkillOutline, SkillSettings, SkillUse, shortened};

use crate::settings::rows::{Page, SharedDesk, label, option_button, row};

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
    page.group("No agent gets a skill yet");
    page.group_while(|desk| !desk.settings().hand_out_skills());
    page.add(&label(
        "Switch on \"Load your skills\" under \"MCP servers\", or Riggy's section in the rules of an agent under \"Agents\".",
        "Hint",
    ));

    page.group("Library");
    page.group_while(|desk| desk.settings().hand_out_skills());
    page.text(
        "Folder",
        "With a folder for each skill; empty for the one of Riggy",
        SkillSettings::USUAL_FOLDER,
        |s| &mut s.skills.folder,
    );

    page.group("Your skills");
    page.group_while(|desk| desk.settings().hand_out_skills());
    page.add(&label(
        "\"Always\" puts the whole skill into Riggy's section in the rules of an agent, or lets the agent load it first where there is no section. \"When needed\" needs \"Load your skills\" under \"MCP servers\": the agent then knows what the skill is for and loads it for a task that fits.",
        "Hint",
    ));
    list(&mut page);
    page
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
