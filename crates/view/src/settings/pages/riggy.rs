//! Riggy's colours and lights, the same as in Blender.

use riggy_domain::look::Look;

use crate::settings::rows::{Page, Scale, SharedDesk};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Light");
    page.colour(
        "Hologram",
        "Also the lights on the body, the tray icon and the marks on the monitor",
        |s| &mut s.view.look.holo_color,
    );
    let strength = || Scale {
        from: 0.0,
        to: 3.0,
        step: 0.05,
        written: |value| format!("{:.0} %", value * 100.0),
    };
    page.slider("Brightness of the hologram", "", strength(), |s| {
        &mut s.view.look.holo_strength
    });
    page.slider(
        "Brightness of the lights on the body",
        "",
        strength(),
        |s| &mut s.view.look.body_light_strength,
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
        "Colours as designed",
        "Takes back everything on this page",
        "Reset",
        move || {
            desk.borrow_mut()
                .change(|settings| settings.view.look = Look::default());
        },
    );
    page.keep_fresh(move |desk| {
        reset.set_disabled(desk.settings().view.look == Look::default());
    });
    page
}
