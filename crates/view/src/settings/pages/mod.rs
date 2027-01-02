//! The sections of the menu and their pages, one file per page.

mod about;
pub mod agent;
pub mod fetching;
pub mod general;
mod look;
pub mod mascot;
pub mod riggies;
pub mod servers;
mod skills;
pub mod speech;
mod vpn;
pub mod whole;
mod words;

use riggy_domain::agent_programs::AgentProgram;

use super::rows::{Page, SharedDesk};

/// An entry of the menu. Its pages are tabs if there are several.
pub struct Section {
    pub name: &'static str,
    pub tabs: Vec<Tab>,
}

pub struct Tab {
    pub name: &'static str,
    pub page: Page,
    /// Whose Riggy stands above the page, for those with its colours.
    pub riggy: Option<AgentProgram>,
    /// It is there only while the user works with this agent.
    pub agent: Option<AgentProgram>,
}

/// The sections in the order of the menu.
pub fn sections(desk: &SharedDesk) -> [Section; 8] {
    let section = |name, tabs| Section { name, tabs };
    let tab = |name, build: fn(SharedDesk) -> Page| Tab {
        name,
        page: build(desk.clone()),
        riggy: None,
        agent: None,
    };
    let agents = AgentProgram::ALL.map(|agent| Tab {
        name: agent.name(),
        page: agent::page(desk.clone(), agent),
        riggy: Some(agent),
        agent: Some(agent),
    });
    let look = Tab {
        riggy: Some(AgentProgram::HOST),
        ..tab("Look", look::page)
    };
    [
        section("General", vec![tab("General", general::page)]),
        section("Mascot", vec![tab("On the desktop", mascot::page), look]),
        section(
            "Speech",
            vec![tab("Voice", speech::page), tab("Word list", words::page)],
        ),
        section(
            "MCP servers",
            vec![
                tab("Speaking", servers::speaking::page),
                tab("Search", servers::search::page),
                tab("Browser", servers::browser::page),
                tab("Skills", servers::library::page),
                tab("Teamwork", servers::teamwork::page),
                tab("Desktop", servers::desktop::page),
            ],
        ),
        section("Agents", agents.into()),
        section("Skills", vec![tab("Skills", skills::page)]),
        section("VPN", vec![tab("VPN", vpn::page)]),
        section("About", vec![tab("About", about::page)]),
    ]
}
