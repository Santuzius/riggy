//! The user's VPNs, and what Riggy uses them for.

use godot::builtin::Vector2;
use godot::classes::{HBoxContainer, VBoxContainer};
use godot::prelude::*;
use riggy_domain::vpn::{VpnUse, signed_in_host, vpn_name};

use crate::settings::desk::Desk;
use crate::settings::rows::{
    CONTROL_WIDTH, Page, SharedDesk, button, field, label, option_button, row, when_finished,
};

const USES: [(&str, VpnUse); 3] = [
    ("Ask me", VpnUse::Ask),
    ("When blocked", VpnUse::WhenBlocked),
    ("Always", VpnUse::Always),
];
/// As many files as the page has fields for. The settings file may name more.
const MOST: usize = 8;

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Your VPN");
    page.add(&label(
        "Search engines and websites sometimes block your computer. Your agents can then search and read through a VPN. These settings apply only to Riggy's tools.",
        "Hint",
    ));
    page.choice(
        "Use it",
        "\"Ask me\": your agents ask you first. \"When blocked\": by itself. \"Always\": only through a VPN, even if none of them works. Many websites block VPNs, so your agents find and read less than with \"When blocked\"",
        &USES,
        |s| &mut s.vpn.usage,
    );
    page.only_while(|desk| {
        let vpn = &desk.settings().vpn;
        vpn.usage == VpnUse::Always || !vpn.files().is_empty()
    });

    page.group("WireGuard files");
    page.add(&label(
        "You get them from your VPN provider, one for each of its servers. At Proton VPN: Downloads, then WireGuard configuration. If one is blocked or does not work, Riggy tries the next. Empty a field to take its file out.",
        "Hint",
    ));
    for number in 0..MOST {
        file(&mut page, number);
    }
    signed_in(&mut page);
    page
}

fn signed_in(page: &mut Page) {
    page.group("Websites with sign-ins");
    page.group_while(|desk| {
        let vpn = &desk.settings().vpn;
        !vpn.files().is_empty() || !vpn.signed_in.is_empty()
    });
    page.add(&label(
        "The agent browser with your sign-ins uses a VPN only for these websites, each through the one you choose. Some may ask you to confirm a sign-in from another country. After adding or removing a website, close the agent browser once.",
        "Hint",
    ));
    let mut list = VBoxContainer::new_alloc();
    page.add(&list);
    let shared = page.desk();
    let mut before = None;
    page.keep_fresh(move |desk| {
        let vpn = &desk.settings().vpn;
        let faults = &desk.offer().vpn_faults;
        let now = (&vpn.files, &vpn.signed_in, faults);
        if before
            .as_ref()
            .is_some_and(|(files, sites, faults)| (files, sites, faults) == now)
        {
            return;
        }
        before = Some((vpn.files.clone(), vpn.signed_in.clone(), faults.clone()));
        for mut child in list.get_children().iter_shared() {
            list.remove_child(&child);
            child.queue_free();
        }
        let files = vpn.files();
        for (site, file) in &vpn.signed_in {
            let mut controls = HBoxContainer::new_alloc();
            let mut vpn_choice = option_button();
            let selected = files.iter().position(|&known| known == file.trim());
            if selected.is_none() {
                vpn_choice.add_item("No VPN");
                vpn_choice.set_item_disabled(0, true);
            }
            for file in &files {
                vpn_choice.add_item(vpn_name(file));
            }
            vpn_choice.select(selected.unwrap_or_default() as i32);
            vpn_choice.set_disabled(files.is_empty());
            let files: Vec<_> = files.iter().map(|file| (*file).to_owned()).collect();
            let chosen = shared.clone();
            let name = site.clone();
            vpn_choice.signals().item_selected().connect(move |index| {
                let index = index as usize;
                let chosen_index = index.checked_sub(usize::from(selected.is_none()));
                if let Some(file) = chosen_index.and_then(|number| files.get(number)) {
                    chosen.borrow_mut().change(|settings| {
                        if let Some(value) = settings.vpn.signed_in.get_mut(&name) {
                            value.clone_from(file);
                        }
                    });
                }
            });
            let removing = shared.clone();
            let name = site.clone();
            let remove = button("Remove", move || {
                removing.borrow_mut().change(|settings| {
                    settings.vpn.signed_in.remove(&name);
                });
            });
            controls.add_child(&vpn_choice);
            controls.add_child(&remove);
            let fault = faults.iter().find(|(known, _)| known == file.trim());
            let hint = if selected.is_none() {
                "Choose a VPN to open this website.".into()
            } else {
                fault.map_or(String::new(), |(_, fault)| {
                    format!("No VPN available: {fault}.")
                })
            };
            list.add_child(&row(site, &hint, &controls));
        }
    });

    let mut field = field("example.org");
    field.set_custom_minimum_size(Vector2::new(CONTROL_WIDTH, 0.0));
    let desk = page.desk();
    let mut written = field.clone();
    when_finished(&field, move |address| {
        let Some(host) = signed_in_host(&address) else {
            return;
        };
        desk.borrow_mut().change(|settings| {
            let vpn = &mut settings.vpn;
            if !vpn.signed_in_sites().contains_key(&host)
                && let Some(file) = vpn.files().first()
            {
                vpn.signed_in.insert(host, (*file).to_owned());
            }
        });
        written.set_text("");
    });
    page.row("Add website", "", &field);
    page.only_while(|desk| !desk.settings().vpn.files().is_empty());
}

/// The field for the file with this number. There is always an empty one below the last.
fn file(page: &mut Page, number: usize) {
    let is_there = move |desk: &Desk| number <= desk.settings().vpn.files.len();
    let mut control = field("~/Downloads/vpn.conf");
    control.set_custom_minimum_size(Vector2::new(CONTROL_WIDTH, 0.0));
    let desk = page.desk();
    when_finished(&control, move |text| {
        desk.borrow_mut().change(|settings| {
            let files = &mut settings.vpn.files;
            match files.get_mut(number) {
                Some(_) if text.is_empty() => drop(files.remove(number)),
                Some(file) => *file = text,
                None if text.is_empty() => {}
                None => files.push(text),
            }
        });
    });
    page.row(&format!("File {}", number + 1), "", &control);
    page.only_while(is_there);
    page.keep_fresh(move |desk| {
        if !control.has_focus() {
            let files = &desk.settings().vpn.files;
            control.set_text(files.get(number).map_or("", String::as_str));
        }
    });
    let mut state = label("", "Hint");
    page.add_below(&state);
    page.keep_fresh(move |desk| {
        let file = desk.settings().vpn.files.get(number);
        let mut faults = desk.offer().vpn_faults.iter();
        let fault = file.and_then(|file| faults.find(|(known, _)| known == file.trim()));
        state.set_visible(fault.is_some());
        let told = fault.map(|(_, fault)| format!("It cannot be used: {fault}."));
        state.set_text(&told.unwrap_or_default());
    });
}
