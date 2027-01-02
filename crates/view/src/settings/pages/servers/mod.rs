//! One page per MCP server: whether it is on, how an agent gets to know it, and what belongs to it.

pub mod browser;
pub mod desktop;
pub mod library;
pub mod search;
pub mod speaking;
pub mod teamwork;

use godot::classes::control::SizeFlags;
use godot::classes::{DisplayServer, HBoxContainer};
use godot::obj::{NewAlloc, Singleton};
use riggy_domain::messages::{McpServer, Request};
use riggy_domain::settings::Settings;

use crate::settings::entries::{Entry, Host, entry};
use crate::settings::rows::{Page, button, entry_field, label, option_button, show_entry};

/// How long a button says that it has done its work, in seconds.
const THANKS: f64 = 2.0;

/// What an agent has to be told so that it knows this server, while that is on.
fn adding(page: &mut Page, server: McpServer) {
    page.group("Add it to your agents");
    page.group_while(move |desk| desk.settings().servers.has(server));
    entering(page, move |settings| {
        let is_on = settings.servers.has(server);
        is_on.then_some(server).into_iter().collect()
    });
}

/// What an agent has to be told so that it knows these servers: a button that copies it, and one that enters it where Riggy can do this.
pub fn entering(page: &mut Page, servers: impl Fn(&Settings) -> Vec<McpServer> + Clone + 'static) {
    let mut hosts = option_button();
    let desk = page.desk();
    hosts.signals().item_selected().connect(move |chosen| {
        let mut desk = desk.borrow_mut();
        let offered = Host::offered(desk.settings());
        if let Some(&host) = offered.get(chosen as usize) {
            desk.enter_in(host);
        }
    });
    page.row(
        "Where",
        "One entry in Zed counts for all agents in it; any other agent needs one of its own. Start it anew afterwards",
        &hosts,
    );

    let mut place = label("", "Hint");
    place.set_h_size_flags(SizeFlags::EXPAND_FILL);
    place.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let mut text = entry_field();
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
    let (desk, wanted) = (page.desk(), servers.clone());
    let mut enter = button("Enter it", move || {
        let mut desk = desk.borrow_mut();
        if let Some(agent) = desk.host().program() {
            for server in wanted(desk.settings()) {
                desk.ask(Request::Enter { agent, server });
            }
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
    let mut shown = Vec::new();
    page.keep_fresh(move |desk| {
        let (host, servers) = (desk.host(), servers(desk.settings()));
        let offered = Host::offered(desk.settings());
        if shown != offered {
            hosts.clear();
            for host in &offered {
                hosts.add_item(host.name());
            }
            shown = offered;
        }
        let chosen = shown.iter().position(|&other| other == host);
        hosts.select(chosen.map_or(-1, |number| number as i32));
        let Entry {
            place: where_to,
            text: written,
        } = entry(host, &servers, &desk.offer().servers);
        place.set_text(where_to);
        show_entry(&mut text, &written);
        let program = host.program();
        let can_enter = program.is_some_and(|agent| desk.offer().agents.contains(&agent));
        enter.set_visible(can_enter);
        let told = servers
            .iter()
            .filter_map(|&server| desk.entered(program?, server));
        let told: Vec<_> = told.collect();
        outcome.set_text(&told.join("\n"));
        outcome.set_visible(!told.is_empty());
    });
}
