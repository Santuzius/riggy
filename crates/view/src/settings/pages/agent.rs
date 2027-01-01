//! What one agent has for itself: its Riggy, its voice, and the file with its rules.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::Request;
use riggy_domain::settings::MascotPlace;

use super::speech::{delivery, voice};
use crate::settings::desk::Desk;
use crate::settings::rows::{Page, Part, Scale, SharedDesk, label};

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
        "Use the default voice",
        "Follow the default voice, tempo and effects",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                settings.agent_voices.remove(&agent);
            });
        },
    );
    page.keep_fresh(move |desk| {
        reset.set_disabled(!desk.settings().agent_voices.contains_key(&agent));
    });

    match agent {
        AgentProgram::ClaudeCode => rules(
            &mut page,
            agent,
            |s| &mut s.rules.claude_code.on,
            |s| &mut s.rules.claude_code.path,
        ),
        AgentProgram::Codex => {
            rules(
                &mut page,
                agent,
                |s| &mut s.rules.codex.on,
                |s| &mut s.rules.codex.path,
            );
            waiting_codex(&mut page);
        }
        AgentProgram::OpenCode => {}
        AgentProgram::Antigravity => rules(
            &mut page,
            agent,
            |s| &mut s.rules.antigravity.on,
            |s| &mut s.rules.antigravity.path,
        ),
    }
    page
}

/// The colours that tell this agent's mascot from the others.
fn colours(page: &mut Page, agent: AgentProgram) {
    page.colour_for(
        "Hologram",
        "Also for its body lights, text bubble and tray icon",
        move |settings| settings.view.look_of(agent).holo_color,
        move |settings, colour| {
            let colours = settings.view.agent_colors.entry(agent).or_default();
            colours.holo_color = Some(colour);
        },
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

/// Whether Riggy keeps its section for this agent, and in which file.
fn rules(page: &mut Page, agent: AgentProgram, on: Part<bool>, path: Part<String>) {
    page.group("Rules");
    let usual = agent.rules_file().unwrap_or_default();
    page.switch(
        "Riggy's section in its rules",
        "The agent reads a file with your rules when it starts. A section there tells it to use Riggy, and holds the skills that always apply. What you write around the section stays; changes inside it are lost, since Riggy writes it anew",
        on,
    );
    page.text("File", "Empty for the usual one", usual, path);
    page.only_while(move |desk| *on(&mut desk.settings().clone()));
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

/// Whether Codex waits for tasks in a command of Riggy.
fn waiting_codex(page: &mut Page) {
    let is_held = |desk: &Desk| desk.offer().wakes_codex == Some(true);
    page.group("Teamwork");
    // A command that is there can always be taken out.
    page.group_while(move |desk| {
        let can_be_held = desk.offer().wakes_codex.is_some();
        is_held(desk) || can_be_held && desk.settings().servers.delegating
    });
    let desk = page.desk();
    let mut press = page.button(
        "Wait without using tokens",
        "As an employee, Codex stops after each task, and you write \"Work for the Riggy Collective\" to it again. With this command in its settings it waits for the next one by itself, for up to a day. Its thread looks busy meanwhile: press stop before you write to it",
        "Enter it",
        move || {
            let mut desk = desk.borrow_mut();
            let is_on = !is_held(&desk);
            desk.ask(Request::WakeCodex(is_on));
        },
    );
    let mut command = label("", "Entry");
    page.add_below(&command);
    page.keep_fresh(move |desk| {
        press.set_text(if is_held(desk) {
            "Take it out"
        } else {
            "Enter it"
        });
        command.set_text(&desk.offer().servers.holding_codex());
    });
}
