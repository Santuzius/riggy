//! The settings as a whole: kept in a file, taken from one, or begun anew.

use godot::classes::file_dialog::{Access, FileMode};
use godot::classes::os::SystemDir;
use godot::classes::{FileDialog, HBoxContainer, Os};
use godot::obj::{NewAlloc, Singleton};
use riggy_domain::messages::Request;

use crate::settings::desk::Desk;
use crate::settings::rows::{Page, button, label};

/// What an exported file is called at first.
const FILE: &str = "riggy-settings.toml";

pub fn set_up_again(page: &mut Page) {
    let desk = page.desk();
    page.button(
        "Guided setup",
        "Goes through the most important settings, beginning with those you have now",
        "Set up again",
        move || desk.borrow_mut().set_up_again(),
    );
}

pub fn export(page: &mut Page) {
    file(
        page,
        "Export",
        "Your settings and your word list, for a backup or another computer. VPN files are only named in it",
        FileMode::SAVE_FILE,
        Request::Export,
    );
    note(page, Desk::exported);
}

pub fn import(page: &mut Page) {
    file(
        page,
        "Import",
        "Replaces your settings with those of an exported file and adds its words to yours",
        FileMode::OPEN_FILE,
        Request::Import,
    );
    note(page, Desk::imported);
}

/// What became of it, below the row.
fn note(page: &mut Page, written: fn(&Desk) -> Option<String>) {
    let mut note = label("", "Hint");
    page.add_below(&note);
    page.keep_fresh(move |desk| {
        let written = written(desk);
        note.set_visible(written.is_some());
        note.set_text(&written.unwrap_or_default());
    });
}

/// A button with which the user chooses a file for this request.
fn file(page: &mut Page, name: &str, hint: &str, mode: FileMode, request: fn(String) -> Request) {
    let mut dialog = FileDialog::new_alloc();
    dialog.set_title(&format!("{name} Riggy's settings"));
    dialog.set_access(Access::FILESYSTEM);
    dialog.set_file_mode(mode);
    dialog.set_use_native_dialog(true);
    dialog
        .add_filter_ex("*.toml")
        .description("Settings")
        .done();
    let desk = page.desk();
    dialog.signals().file_selected().connect(move |file| {
        desk.borrow_mut().ask(request(file.to_string()));
    });
    let mut opened = dialog.clone();
    let mut press = page.button(name, hint, &format!("{name}…"), move || {
        let documents = Os::singleton().get_system_dir(SystemDir::DOCUMENTS);
        opened.set_current_dir(&documents);
        if mode == FileMode::SAVE_FILE {
            opened.set_current_file(FILE);
        }
        opened.popup_file_dialog();
    });
    press.add_child(&dialog);
}

/// Asks before it does anything.
pub fn reset(page: &mut Page) {
    let question = label("Are you sure?", "Value");
    let first = button("Reset…", || {});
    let desk = page.desk();
    let sure = button("Yes, reset", move || desk.borrow_mut().ask(Request::Reset));
    let no = button("No", || {});
    let mut answers = HBoxContainer::new_alloc();
    answers.add_child(&question);
    answers.add_child(&sure);
    answers.add_child(&no);
    answers.hide();
    let mut control = HBoxContainer::new_alloc();
    control.add_child(&first);
    control.add_child(&answers);
    page.row(
        "Reset to defaults",
        "Puts all settings back and opens the setup. Your word list, VPN files and downloads stay",
        &control,
    );
    let (shown, hidden) = (answers.clone(), first.clone());
    first.signals().pressed().connect(move || {
        shown.clone().show();
        hidden.clone().hide();
    });
    for answer in [sure, no] {
        let (shown, hidden) = (first.clone(), answers.clone());
        answer.signals().pressed().connect(move || {
            shown.clone().show();
            hidden.clone().hide();
        });
    }
}
