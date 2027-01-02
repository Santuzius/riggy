//! What one agent has for itself: its Riggy, its voice, and the file with its rules.

use godot::builtin::Vector2;
use godot::classes::ColorPickerButton;
use godot::obj::Gd;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::Request;
use riggy_domain::settings::{MascotPlace, VoiceSettings};

use super::speech::{delivery, voice};
use crate::settings::desk::Desk;
use crate::settings::rows::{
    CONTROL_WIDTH, Page, Scale, SharedDesk, entry_field, field, label, show_entry, when_finished,
};

/// The largest mascot of the slider, so that it does not cover the settings; the wheel goes further.
const LARGEST: f32 = 800.0;
const SIZE: Scale = Scale {
    from: MascotPlace::SIZES.0 as f32,
    to: LARGEST,
    step: 10.0,
    written: |value| format!("{value:.0} px"),
};

pub fn page(desk: SharedDesk, agent: AgentProgram) -> Page {
    let mut page = Page::new(desk);
    page.group("Appearance");
    colours(&mut page, agent);
    place(&mut page, agent);

    page.group("Speech");
    voice(&mut page, Some(agent));
    delivery(&mut page, Some(agent));
    let desk = page.desk();
    let mut reset = page.button(
        "Usual voice",
        "Back to the one that Riggy comes with",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                let usual = VoiceSettings::usual(agent);
                settings.agent_voices.insert(agent, usual);
            });
        },
    );
    page.keep_fresh(move |desk| {
        let voice = desk.settings().voice(Some(agent));
        reset.set_disabled(*voice == VoiceSettings::usual(agent));
    });

    if let Some(usual) = agent.rules_file() {
        rules(&mut page, agent, usual);
    }
    if agent == AgentProgram::Codex {
        waiting_codex(&mut page);
    }
    page
}

/// The button for the colour by which the user knows this agent's Riggy, also by its tray icon alone.
pub fn main_colour(page: &mut Page, agent: AgentProgram) -> Gd<ColorPickerButton> {
    page.colour_button(
        move |settings| settings.view.look_of(agent).holo_color,
        move |settings, colour| {
            let colours = settings.view.agent_colors.entry(agent).or_default();
            colours.holo_color = Some(colour);
        },
    )
}

/// The colours that tell this agent's mascot from the others.
fn colours(page: &mut Page, agent: AgentProgram) {
    let main = main_colour(page, agent);
    page.row(
        "Main colour",
        "Of its hologram, body lights, text bubble and tray icon",
        &main,
    );
    page.colour_for(
        "Second colour of the body",
        "",
        move |settings| settings.view.look_of(agent).paint_secondary,
        move |settings, colour| {
            let colours = settings.view.agent_colors.entry(agent).or_default();
            colours.paint_secondary = Some(colour);
        },
    );
    let desk = page.desk();
    let mut reset = page.button(
        "Usual colours",
        "Back to those of its logo",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                settings.view.agent_colors.remove(&agent);
            });
        },
    );
    page.keep_fresh(move |desk| {
        reset.set_disabled(!desk.settings().view.agent_colors.contains_key(&agent));
    });
}

/// What the user can also change by hand on the mascot of this agent.
fn place(page: &mut Page, agent: AgentProgram) {
    page.slider_for(
        "Size",
        "",
        SIZE,
        move |settings| settings.view.place_of(agent).size as f32,
        move |settings, value| {
            let places = &mut settings.view.agent_places;
            places.entry(agent).or_default().size = value as u32;
        },
    );
    let desk = page.desk();
    let mut home = page.button(
        "Place and direction",
        "Back to where it stands at first, looking at you",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                if let Some(place) = settings.view.agent_places.get_mut(&agent) {
                    *place = place.sent_home();
                }
            });
        },
    );
    page.keep_fresh(move |desk| {
        let place = desk.settings().view.place_of(agent);
        home.set_disabled(place == place.sent_home());
    });
}

/// Whether Riggy keeps its section for this agent, and in which file instead of the usual one.
fn rules(page: &mut Page, agent: AgentProgram, usual: &str) {
    page.group("Rules");
    rules_switch(
        page,
        agent,
        "Riggy's section in its rules",
        "The agent reads a file with your rules when it starts. A section there tells it to use Riggy, and holds the skills that always apply. What you write around the section stays; changes inside it are lost, since Riggy writes it anew",
    );
    let mut file = field(usual);
    file.set_custom_minimum_size(Vector2::new(CONTROL_WIDTH, 0.0));
    let desk = page.desk();
    when_finished(&file, move |path| {
        desk.borrow_mut().change(|settings| {
            if let Some(rules) = settings.rules.of_mut(agent) {
                rules.path = path;
            }
        });
    });
    page.row("File", "Empty for the usual one", &file);
    page.keep_fresh(move |desk| {
        if let Some(rules) = desk.settings().rules.of(agent)
            && !file.has_focus()
        {
            file.set_text(&rules.path);
        }
    });
    page.only_while(move |desk| desk.settings().rules.file(agent).is_some());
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

pub fn rules_switch(page: &mut Page, agent: AgentProgram, name: &str, hint: &str) {
    page.switch_for(
        name,
        hint,
        move |settings| settings.rules.file(agent).is_some(),
        move |settings, on| {
            if let Some(rules) = settings.rules.of_mut(agent) {
                rules.on = on;
            }
        },
    );
}

/// Whether Codex waits for tasks in a command of Riggy, while it may get some.
pub fn waiting_codex(page: &mut Page) {
    let is_held = |desk: &Desk| desk.offer().wakes_codex == Some(true);
    page.group("Codex as an employee");
    page.group_while(|desk| {
        desk.offer().wakes_codex.is_some() && desk.settings().may_employ_codex()
    });
    let desk = page.desk();
    let mut press = page.button(
        "Wait without using tokens",
        "Codex stops after each task, and you write \"Work for the Riggy Collective\" to it again. With this command in its settings it waits for the next one by itself, for up to a day. Its thread looks busy meanwhile: press stop before you write to it",
        "Enter it",
        move || {
            let mut desk = desk.borrow_mut();
            let is_on = !is_held(&desk);
            desk.ask(Request::WakeCodex(is_on));
        },
    );
    let mut command = entry_field();
    page.add_below(&command);
    page.keep_fresh(move |desk| {
        press.set_text(if is_held(desk) {
            "Take it out"
        } else {
            "Enter it"
        });
        show_entry(&mut command, &desk.offer().servers.holding_codex());
    });
}
