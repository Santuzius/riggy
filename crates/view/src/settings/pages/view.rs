//! Where Riggy is seen.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::settings::{Bubbles, Colours, GraphicsCard, MascotPlace, MascotSettings, View};

use crate::settings::rows::{Page, Scale, SharedDesk};
use crate::start;

/// Builds for developers may have no room.
const VIEWS: [(&str, View); 3] = [
    ("Nowhere", View::Off),
    ("On the desktop", View::Mascot),
    ("In its room", View::Window),
];
const CARDS: [(&str, GraphicsCard); 2] = [
    ("The power-saving one", GraphicsCard::PowerSaving),
    ("The strongest one", GraphicsCard::Strongest),
];
const COLOURS: [(&str, Colours); 3] = [
    ("Like the system", Colours::System),
    ("Light", Colours::Light),
    ("Dark", Colours::Dark),
];
const BUBBLES: [(&str, Bubbles); 3] = [
    ("Always", Bubbles::Always),
    ("Only when speech is off", Bubbles::WithoutVoice),
    ("Never", Bubbles::Never),
];
/// The largest mascot of the slider, so that it does not cover the settings; the wheel goes further.
const LARGEST: f32 = 800.0;
const SIZE: Scale = Scale {
    from: MascotSettings::SIZES.0 as f32,
    to: LARGEST,
    step: 10.0,
    written: |value| format!("{value:.0} px"),
};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    place(&mut page);
    page.choice(
        "Colours",
        "Of the text bubbles, the settings and the monitors in the room",
        &COLOURS,
        |s| &mut s.view.colors,
    );
    page.group("On the desktop");
    page.switch(
        "Click-through",
        "Clicks on Riggy go to the window below. Switch it off to drag, turn and resize Riggy with the mouse",
        |s| &mut s.view.click_through,
    );
    page.slider_for(
        "Size",
        "For Claude Code and when Riggy is idle",
        SIZE,
        |settings| settings.view.mascot.size as f32,
        |settings, value| settings.view.mascot.size = value as u32,
    );
    let time = Scale {
        from: MascotSettings::FLIGHT_TIMES.0,
        to: 2.0,
        step: 0.1,
        written: |value| format!("{value:.1} s"),
    };
    page.slider(
        "Flight time",
        "How long Riggy needs to catch up with the mouse",
        time,
        |s| &mut s.view.mascot.flight_time,
    );
    page.choice("Graphics card", "On computers with two", &CARDS, |s| {
        &mut s.view.mascot.card
    });
    page.choice(
        "Text bubbles",
        "What an agent says can be read above Riggy, for half a minute",
        &BUBBLES,
        |s| &mut s.view.mascot.bubbles,
    );
    let text = Scale {
        from: MascotSettings::BUBBLE_TEXTS.0 as f32,
        to: MascotSettings::BUBBLE_TEXTS.1 as f32,
        step: 1.0,
        written: |value| format!("{value:.0} px"),
    };
    page.slider_for(
        "Text size",
        "In the bubbles; Riggy shows how it looks",
        text,
        |settings| settings.view.mascot.bubble_text as f32,
        |settings, value| settings.view.mascot.bubble_text = value as u32,
    );
    if start::desktop_light().is_offered() {
        page.switch(
            "Light from the desktop",
            "Soft light from the sides in the colours next to Riggy on the screen. Riggy keeps no picture of it",
            |s| &mut s.view.mascot.desktop_light,
        );
    }
    if start::pointer().is_offered() {
        page.switch(
            "Look at the mouse pointer",
            "While it is near and Riggy has nothing else to do",
            |s| &mut s.view.mascot.look_at_pointer,
        );
        let distance = Scale {
            from: MascotSettings::POINTER_DISTANCES.0,
            to: MascotSettings::POINTER_DISTANCES.1,
            step: 0.05,
            written: |value| format!("{value:.2} ×"),
        };
        page.slider(
            "Distance of the pointer",
            "How far from the middle of Riggy it is noticed, in widths of Riggy",
            distance,
            |s| &mut s.view.mascot.pointer_distance,
        );
        let speed = Scale {
            from: MascotSettings::POINTER_SPEEDS.0,
            to: MascotSettings::POINTER_SPEEDS.1,
            step: 0.05,
            written: |value| format!("{:.0} %", value * 100.0),
        };
        page.slider(
            "Following the pointer",
            "How fast Riggy turns to it",
            speed,
            |s| &mut s.view.mascot.pointer_speed,
        );
    }
    let desk = page.desk();
    let mut home = page.button(
        "Place and direction",
        "Back to the bottom right corner, looking at you",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                let usual = MascotSettings::default();
                let mascot = &mut settings.view.mascot;
                (mascot.places, mascot.turn, mascot.tilt) = (usual.places, usual.turn, usual.tilt);
            });
        },
    );
    page.keep_fresh(move |desk| {
        let (mascot, usual) = (&desk.settings().view.mascot, MascotSettings::default());
        let is_home =
            mascot.places.is_empty() && (mascot.turn, mascot.tilt) == (usual.turn, usual.tilt);
        home.set_disabled(is_home);
    });
    for agent in AgentProgram::ALL.into_iter().filter(|it| !it.is_first()) {
        further(&mut page, agent);
    }
    page
}

/// The mascot of an agent beside the first.
fn further(page: &mut Page, agent: AgentProgram) {
    page.group(&format!("{} on the desktop", agent.name()));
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
        "Back beside the first mascot, looking at you",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                if let Some(place) = settings.view.agent_places.get_mut(&agent) {
                    *place = MascotPlace {
                        size: place.size,
                        ..MascotPlace::default()
                    };
                }
            });
        },
    );
    page.keep_fresh(move |desk| {
        let (place, usual) = (desk.settings().view.place_of(agent), MascotPlace::default());
        home.set_disabled(
            place.places.is_empty() && (place.turn, place.tilt) == (usual.turn, usual.tilt),
        );
    });
}

pub(super) fn place(page: &mut Page) {
    page.group("Riggy is shown");
    let mut place = page.choice(
        "Place",
        "As a mascot on the desktop or in a window with its room. Nothing is downloaded for it",
        &VIEWS,
        |s| &mut s.view.shown,
    );
    page.keep_fresh(move |desk| {
        for (number, (_, view)) in VIEWS.iter().enumerate() {
            place.set_item_disabled(number as i32, view.is_room() && !desk.offer().has_room);
        }
    });
}
