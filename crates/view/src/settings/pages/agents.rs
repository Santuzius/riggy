//! What Riggy tells the agents.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::settings::Suggestions;

use super::setup::{skills, telling, web, work};
use crate::settings::rows::{Page, SharedDesk, label};

const SUGGESTIONS: [(&str, Suggestions); 3] = [
    ("No", Suggestions::Off),
    ("Write it", Suggestions::Suggest),
    ("Write and say it", Suggestions::SuggestAloud),
];

const EMPLOYERS: [(&str, AgentProgram); 3] = [
    ("Claude Code", AgentProgram::ClaudeCode),
    ("Codex", AgentProgram::Codex),
    ("OpenCode", AgentProgram::OpenCode),
];

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("What they can use");
    telling(&mut page);
    web(&mut page);
    skills(&mut page);
    work(&mut page);
    page.add(&label(
        "What is switched off offers agents nothing, and no program runs for it. Their entries for Riggy can stay. Claude Code notices a change at once, other agents may need a new start.",
        "Hint",
    ));
    page.group("Working together");
    page.group_while(|desk| desk.settings().servers.delegating);
    page.choice(
        "Employer",
        "The agent that hands out tasks. The others are its employees: they do tasks and cannot hand out any",
        &EMPLOYERS,
        |s| &mut s.agents.employer,
    );
    page.switch(
        "Linear workflow",
        "One agent works at a time, so that you can follow everything: the employer gives out one task and waits for the report before it goes on",
        |s| &mut s.agents.linear,
    );
    page.group("Instructions");
    page.group_while(|desk| desk.settings().servers.speaking);
    page.switch(
        "How to speak",
        "When and how briefly to speak. Switch it off if you have written your own instructions",
        |s| &mut s.agents.instructions,
    );
    page.switch(
        "Speak while working",
        "The agent also says when its plan changes, when it waits and when it goes on. Its first and last message and its questions are always spoken. Switch it off if that is too much, or for small models",
        |s| &mut s.agents.speak_while_working,
    );
    page.only_while(|desk| desk.settings().agents.instructions);
    page.choice(
        "Suggest a thinking level",
        "The agent names another level when the kind of work changes",
        &SUGGESTIONS,
        |s| &mut s.agents.thinking,
    );
    page.choice(
        "Good moments to compact",
        "When a step is finished and its context can be summarised without a loss",
        &SUGGESTIONS,
        |s| &mut s.agents.compacting,
    );
    page.add(&label(
        "An agent reads its instructions when it starts, so a change counts for the next one.",
        "Hint",
    ));
    page
}
