//! Where the mascots are seen, and how they behave there.

use riggy_domain::settings::{Bubbles, GraphicsCard, MascotSettings, View};

use crate::settings::rows::{Page, Scale, SharedDesk};
use crate::start;

const VIEWS: [(&str, View); 2] = [("Nowhere", View::Off), ("On the desktop", View::Mascot)];
const CARDS: [(&str, GraphicsCard); 2] = [
    ("The power-saving one", GraphicsCard::PowerSaving),
    ("The strongest one", GraphicsCard::Strongest),
];
const BUBBLES: [(&str, Bubbles); 3] = [
    ("Always", Bubbles::Always),
    ("Only when speech is off", Bubbles::WithoutVoice),
    ("Never", Bubbles::Never),
];
pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Riggy is shown");
    page.choice(
        "Place",
        "For all Riggies. To hide or show a single one, use \"View\" in the menu of its tray icon",
        &VIEWS,
        |s| &mut s.view.shown,
    );
    page.group("On the desktop");
    page.switch(
        "Click-through",
        "Clicks on Riggy go to the window below. Switch it off to drag, turn and resize each Riggy with the mouse",
        |s| &mut s.view.click_through,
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
    light(&mut page);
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
    page
}

/// Whether the desktop lights the mascots, where it can.
pub fn light(page: &mut Page) -> bool {
    let is_offered = start::desktop_light().is_offered();
    if is_offered {
        page.switch(
            "Light from the desktop",
            "Soft light from the sides in the colours next to Riggy on the screen. Riggy keeps no picture of it",
            |s| &mut s.view.mascot.desktop_light,
        );
    }
    is_offered
}
