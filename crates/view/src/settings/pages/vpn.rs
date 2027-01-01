//! The user's VPNs, and what Riggy uses them for.

use godot::builtin::Vector2;
use riggy_domain::vpn::VpnUse;

use crate::settings::desk::Desk;
use crate::settings::rows::{CONTROL_WIDTH, Page, SharedDesk, field, label, when_finished};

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
        "Search engines and websites sometimes block your computer. Your agents can then search and read through a VPN. Nothing else on your computer goes through it, and the agent browser with your sign-ins does not either.",
        "Hint",
    ));
    page.choice(
        "Use it",
        "\"Ask me\": your agents ask you first. \"When blocked\": by itself. \"Always\": Riggy never searches or reads pages without a VPN, even if none of them works",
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
    page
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
