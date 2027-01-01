//! Agents hand work to each other.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::McpServer;

use super::adding;
use crate::settings::rows::{Page, SharedDesk};

const EMPLOYERS: [(&str, AgentProgram); AgentProgram::ALL.len()] = {
    let mut named = [("", AgentProgram::HOST); AgentProgram::ALL.len()];
    let mut number = 0;
    while number < named.len() {
        let agent = AgentProgram::ALL[number];
        named[number] = (agent.name(), agent);
        number += 1;
    }
    named
};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Teamwork");
    page.switch(
        "Hand work to each other",
        "Start another agent yourself and write \"Work for the Riggy Collective\" to it. The employer, which is one agent of your choice, can then send it tasks and gets its reports",
        |s| &mut s.servers.delegating,
    );

    adding(&mut page, McpServer::Delegating);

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
    page
}
