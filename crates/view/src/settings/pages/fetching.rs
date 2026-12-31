//! A line for something that Riggy downloads: how far it is, and the button that starts or stops it.

use godot::classes::control::SizeFlags;
use godot::classes::{HBoxContainer, ProgressBar, VBoxContainer};
use godot::obj::NewAlloc;
use riggy_domain::messages::Request;

use crate::settings::desk::Desk;
use crate::settings::rows::{Page, button, label};

/// How a download stands.
pub struct Stand {
    pub written: String,
    /// What the button says and asks for; there is none if there is nothing to do.
    pub act: Option<(&'static str, Request)>,
    /// The bytes that are here, and the whole.
    pub progress: Option<(u64, u64)>,
}

impl Stand {
    pub fn new(written: impl Into<String>, act: Option<(&'static str, Request)>) -> Self {
        Self {
            written: written.into(),
            act,
            progress: None,
        }
    }

    pub fn coming(here: u64, whole: u64, stop: Request) -> Self {
        Self {
            progress: Some((here, whole)),
            ..Self::new(
                format!("{} of {}", amount(here), amount(whole)),
                Some(("Stop", stop)),
            )
        }
    }
}

/// The line for the download that `stand` describes.
pub fn fetching(page: &mut Page, stand: fn(&Desk) -> Stand) {
    let mut state = label("", "Hint");
    state.set_h_size_flags(SizeFlags::EXPAND_FILL);
    state.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let desk = page.desk();
    let mut press = button("", move || {
        let mut desk = desk.borrow_mut();
        if let Some((_, request)) = stand(&desk).act {
            desk.ask(request);
        }
    });
    let mut bar = ProgressBar::new_alloc();
    bar.set_max(1.0);
    bar.set_step(0.0);
    bar.set_show_percentage(false);
    let mut line = HBoxContainer::new_alloc();
    line.add_child(&state);
    line.add_child(&press);
    let mut lines = VBoxContainer::new_alloc();
    lines.add_child(&line);
    lines.add_child(&bar);
    page.add(&lines);
    page.keep_fresh(move |desk| {
        let Stand {
            written,
            act,
            progress,
        } = stand(desk);
        state.set_text(&written);
        press.set_visible(act.is_some());
        press.set_text(act.map_or("", |(text, _)| text));
        bar.set_visible(progress.is_some());
        if let Some((here, whole)) = progress {
            bar.set_value(here as f64 / whole as f64);
        }
    });
}

/// A number of bytes for people.
pub fn amount(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        size if size < 1000.0 => format!("{size:.0} MB"),
        size => format!("{:.2} GB", size / 1e3),
    }
}
