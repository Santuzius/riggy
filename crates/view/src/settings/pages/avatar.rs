//! Riggy's colours and lights, the same as in Blender, and its movements.

use riggy_domain::{look::Look, settings::ViewSettings};

use crate::settings::rows::{Page, Scale, SharedDesk};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Light");
    page.colour(
        "Hologram",
        "The colour of Claude Code’s mascot, including its body lights and bubble. Also used in the room and tray",
        |s| &mut s.view.look.holo_color,
    );
    page.colour(
        "Codex hologram",
        "The hologram, body lights and text bubble of Codex’s desktop mascot",
        |s| &mut s.view.codex_color,
    );
    let up_to = |to| Scale {
        from: 0.0,
        to,
        step: 0.05,
        written: |value| format!("{:.0} %", value * 100.0),
    };
    page.slider("Brightness of the hologram", "", up_to(3.0), |s| {
        &mut s.view.look.holo_strength
    });
    page.slider(
        "Brightness of the lights on the body",
        "",
        up_to(3.0),
        |s| &mut s.view.look.body_light_strength,
    );

    page.group("Movement");
    page.slider(
        "Movement in place",
        "How strongly Riggy floats, sways and looks around",
        up_to(Look::MOST_MOVEMENT),
        |s| &mut s.view.look.movement,
    );

    page.group("Paint");
    page.colour("Body", "", |s| &mut s.view.look.paint_primary);
    page.colour("Second colour of the body", "", |s| {
        &mut s.view.look.paint_secondary
    });
    page.colour("Eyelids", "", |s| &mut s.view.look.lid_color);
    page.colour("Nozzles", "", |s| &mut s.view.look.nozzle_color);
    page.colour("Markings", "Arrows, stickers and the valve", |s| {
        &mut s.view.look.marking_color
    });
    page.colour("Light stripes", "", |s| &mut s.view.look.stripe_color);
    page.colour("Dark stripes", "", |s| &mut s.view.look.stripe_dark_color);

    page.group("Without markings");
    page.switch("Plain eyelids", "", |s| &mut s.view.look.arrows_plain);
    page.switch("Plain stripes", "", |s| &mut s.view.look.stripes_plain);
    page.switch("Plain nozzles", "", |s| &mut s.view.look.nozzles_plain);

    page.group("Start again");
    let desk = page.desk();
    let mut reset = page.button(
        "Back to the default",
        "Takes back everything on this page",
        "Reset",
        move || {
            desk.borrow_mut().change(|settings| {
                settings.view.look = Look::default();
                settings.view.codex_color = ViewSettings::CODEX_COLOUR;
            });
        },
    );
    page.keep_fresh(move |desk| {
        let view = &desk.settings().view;
        reset.set_disabled(
            view.look == Look::default() && view.codex_color == ViewSettings::CODEX_COLOUR,
        );
    });
    page
}
