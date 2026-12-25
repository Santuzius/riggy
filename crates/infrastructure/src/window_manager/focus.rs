//! Lets the first window of this process appear without taking the keyboard focus.

use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, PropMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{Outcome, atom};

/// Must run before the window is opened.
pub fn open_without_focus() {
    if let Err(err) = watch_for_window() {
        eprintln!("riggy-view: the window may take the focus: {err}");
    }
}

/// Marks this process's window as soon as it exists as one the user has not asked for just now ("user time 0").
fn watch_for_window() -> Outcome<()> {
    let (x11, screen) = x11rb::connect(None)?;
    let root = x11.setup().roots[screen].root;
    let user_time = atom(&x11, "_NET_WM_USER_TIME")?;
    let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY);
    x11.change_window_attributes(root, &watch)?.check()?;
    std::thread::spawn(move || -> Option<()> {
        let mut own = None;
        loop {
            match x11.wait_for_event().ok()? {
                Event::CreateNotify(event) if is_own(&x11, event.window) => {
                    x11.change_property32(
                        PropMode::REPLACE,
                        event.window,
                        user_time,
                        AtomEnum::CARDINAL,
                        &[0],
                    )
                    .ok()?;
                    x11.flush().ok()?;
                    own = Some(event.window);
                }
                Event::MapNotify(event) if own == Some(event.window) => return None,
                _ => {}
            }
        }
    });
    Ok(())
}

/// The window belongs to this process.
fn is_own(x11: &RustConnection, window: u32) -> bool {
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    let answer = x11.res_query_client_ids(&[spec]).ok();
    let ids = answer.and_then(|answer| answer.reply().ok());
    ids.is_some_and(|ids| {
        ids.ids
            .iter()
            .any(|id| id.value.first() == Some(&std::process::id()))
    })
}
