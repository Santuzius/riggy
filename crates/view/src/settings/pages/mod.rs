//! The sections of the menu and their pages, one file per page.

mod about;
mod agent;
mod fetching;
mod general;
mod look;
mod mascot;
mod servers;
mod skills;
mod speech;
mod vpn;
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
}

/// The number of the section that opens at the very first start, since a new Riggy has every feature off.
pub const SERVERS: usize = 3;

/// The sections in the order of the menu.
pub fn sections(desk: &SharedDesk) -> [Section; 8] {
    let section = |name, tabs| Section { name, tabs };
    let tab = |name, build: fn(SharedDesk) -> Page| Tab {
        name,
        page: build(desk.clone()),
        riggy: None,
    };
    let agents = AgentProgram::ALL.map(|agent| Tab {
        name: agent.name(),
        page: agent::page(desk.clone(), agent),
        riggy: Some(agent),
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
