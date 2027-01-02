//! Agents hand work to each other.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::McpServer;
use riggy_domain::settings::Settings;

use super::adding;
use crate::settings::rows::{Page, SharedDesk, option_button};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Teamwork");
    switch(&mut page);

    adding(&mut page, McpServer::Delegating);

    page.group("Working together");
    page.group_while(|desk| desk.settings().servers.delegating);
    employer(&mut page);
    page.switch(
        "Linear workflow",
        "One agent works at a time, so that you can follow everything: the employer gives out one task and waits for the report before it goes on",
        |s| &mut s.agents.linear,
    );
    page
}

/// Whether agents hand work to each other.
pub fn switch(page: &mut Page) {
    page.switch(
        "Hand work to each other",
        "Start another agent yourself and write \"Work for the Riggy Collective\" to it. The employer, which is one agent of your choice, can then send it tasks and gets its reports",
        |s| &mut s.servers.delegating,
    );
}

/// Which of the user's agents hands out the work.
pub fn employer(page: &mut Page) {
    let mut agents = option_button();
    let desk = page.desk();
    agents.signals().item_selected().connect(move |chosen| {
        desk.borrow_mut().change(|settings| {
            if let Some(&agent) = offered(settings).get(chosen as usize) {
                settings.agents.employer = agent;
            }
        });
    });
    page.row(
        "Employer",
        "The agent that hands out tasks. The others are its employees: they do tasks and cannot hand out any",
        &agents,
    );
    let mut shown = Vec::new();
    page.keep_fresh(move |desk| {
        let offered = offered(desk.settings());
        if shown != offered {
            agents.clear();
            for agent in &offered {
                agents.add_item(agent.name());
            }
            shown = offered;
        }
        let employer = desk.settings().agents.employer;
        let chosen = shown.iter().position(|&agent| agent == employer);
        agents.select(chosen.map_or(-1, |number| number as i32));
    });
}

/// Those the user works with, and the present employer in any case.
fn offered(settings: &Settings) -> Vec<AgentProgram> {
    let agents = &settings.agents;
    let is_offered =
        |agent: &AgentProgram| agents.used.contains(agent) || agents.employer == *agent;
    AgentProgram::ALL.into_iter().filter(is_offered).collect()
}
