//! Which agents the user works with. Each of them has a Riggy.

use godot::classes::{CheckButton, HBoxContainer};
use godot::obj::NewAlloc;
use riggy_domain::agent_programs::AgentProgram;

use super::agent::main_colour;
use crate::settings::rows::{Page, label};

/// A switch for each of them, with the main colour of its Riggy.
pub fn switches(page: &mut Page) {
    for agent in AgentProgram::ALL {
        let mut colour = main_colour(page, agent);
        let mut switch = CheckButton::new_alloc();
        let desk = page.desk();
        switch.signals().toggled().connect(move |on| {
            desk.borrow_mut()
                .change(|settings| settings.agents.use_agent(agent, on));
        });
        let mut controls = HBoxContainer::new_alloc();
        controls.add_child(&colour);
        controls.add_child(&switch);
        page.row(agent.name(), "", &controls);
        page.keep_fresh(move |desk| {
            let is_used = desk.settings().agents.used.contains(&agent);
            switch.set_pressed_no_signal(is_used);
            colour.set_visible(is_used);
        });
    }
    page.add(&label(
        "One that speaks with Riggy is added by itself. Other agents share the Riggy of Claude Code.",
        "Hint",
    ));
}
