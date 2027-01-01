//! One page per MCP server: whether it is on, how an agent gets to know it, and what belongs to it.

pub mod browser;
pub mod desktop;
pub mod library;
pub mod search;
pub mod speaking;
pub mod teamwork;

use godot::classes::control::SizeFlags;
use godot::classes::text_server::AutowrapMode;
use godot::classes::{DisplayServer, HBoxContainer};
use godot::obj::{NewAlloc, Singleton};
use riggy_domain::messages::{McpServer, Request};

use crate::settings::desk::Desk;
use crate::settings::entries::{Entry, entries};
use crate::settings::rows::{Page, button, label, option_button};

/// How long a button says that it has done its work, in seconds.
const THANKS: f64 = 2.0;

/// What an agent has to be told so that it knows this server, while that is on: a button that copies it, and one that enters it where Riggy can do this.
fn adding(page: &mut Page, server: McpServer) {
    page.group("Add it to your agents");
    page.group_while(move |desk| desk.settings().servers.has(server));
    let mut agents = option_button();
    for Entry { agent, .. } in entries(server, &[]) {
        agents.add_item(agent);
    }
    let desk = page.desk();
    agents.signals().item_selected().connect(move |chosen| {
        desk.borrow_mut().add_to(chosen as usize);
    });
    page.row(
        "Agent",
        "Each one has to know this server once. Start it anew afterwards",
        &agents,
    );

    let mut place = label("", "Hint");
    place.set_h_size_flags(SizeFlags::EXPAND_FILL);
    place.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let mut text = label("", "Entry");
    text.set_autowrap_mode(AutowrapMode::ARBITRARY);
    let written = text.clone();
    let copy = button("Copy", || {});
    let pressed = copy.clone();
    copy.signals().pressed().connect(move || {
        DisplayServer::singleton().clipboard_set(&written.get_text());
        let mut button = pressed.clone();
        button.set_text("Copied");
        let timer = button.get_tree().create_timer(THANKS);
        timer.signals().timeout().connect_other(&button, |button| {
            button.set_text("Copy");
        });
    });
    let desk = page.desk();
    let mut enter = button("Enter it", move || {
        let mut desk = desk.borrow_mut();
        if let Some(agent) = entry(&desk, server).program {
            desk.ask(Request::Enter { agent, server });
        }
    });
    let mut line = HBoxContainer::new_alloc();
    line.add_child(&place);
    line.add_child(&enter);
    line.add_child(&copy);
    page.add(&line);
    page.add_below(&text);
    let mut outcome = label("", "Hint");
    page.add_below(&outcome);
    page.keep_fresh(move |desk| {
        agents.select(desk.adds_to() as i32);
        let entry = entry(desk, server);
        place.set_text(entry.place);
        text.set_text(&entry.text);
        let program = entry.program;
        let can_enter = program.is_some_and(|agent| desk.offer().agents.contains(&agent));
        enter.set_visible(can_enter);
        let told = program.and_then(|agent| desk.entered(agent, server));
        outcome.set_text(told.unwrap_or_default());
        outcome.set_visible(told.is_some());
    });
}

/// What the agent that the user has chosen has to be told about this server.
fn entry(desk: &Desk, server: McpServer) -> Entry {
    let mut entries = entries(server, desk.offer().servers.start(server));
    entries.swap_remove(desk.adds_to())
}
