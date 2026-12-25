//! Who made what Riggy consists of.

use godot::classes::{Os, RichTextLabel};
use godot::obj::Singleton;
use godot::prelude::*;

use crate::settings::rows::{Page, SharedDesk};

const ABOUT: &str = include_str!("about.bbcode");

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    let mut text = RichTextLabel::new_alloc();
    text.set_use_bbcode(true);
    text.set_fit_content(true);
    text.set_text(&ABOUT.replace("VERSION", env!("CARGO_PKG_VERSION")));
    text.signals().meta_clicked().connect(|address| {
        Os::singleton().shell_open(&address.to_string());
    });
    page.add(&text);
    page
}
