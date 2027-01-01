//! What the window manager is told about the view's windows.

use std::path::Path;
use std::time::Duration;

use riggy_domain::screens::Area;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, EventMask,
    Gravity, PropMode, StackMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use zbus::blocking::Connection as Bus;

use super::scripts::KWinScript;
use super::{Outcome, atom};

/// How long a window manager may take to show a new window.
const WINDOW_START: Duration = Duration::from_secs(20);

/// The mask of messages to the window manager.
fn to_manager() -> EventMask {
    EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY
}

/// The message with which [`place`] moves a window.
pub(super) const PLACING: &str = "_NET_MOVERESIZE_WINDOW";

/// `kind` is the number of the message [`PLACING`]: a flight sends many of them, and asking for it each time takes a while.
pub(super) fn place(
    x11: &RustConnection,
    screen: usize,
    kind: u32,
    window: u32,
    area: Area,
) -> Outcome<()> {
    const STATIC_GRAVITY: u32 = 10;
    const ALL_VALUES: u32 = 0b1111 << 8;
    /// Window managers correct what programs ask for, such as places beyond the edge, but not what the user wants.
    const USER: u32 = 2 << 12;
    let numbers = [area.x, area.y, area.width, area.height].map(i32::cast_unsigned);
    let [x, y, width, height] = numbers;
    let data = [STATIC_GRAVITY | ALL_VALUES | USER, x, y, width, height];
    let message = ClientMessageEvent::new(32, window, kind, data);
    let root = x11.setup().roots[screen].root;
    x11.send_event(false, root, to_manager(), message)?;
    x11.flush()?;
    Ok(())
}

pub(super) fn raise(x11: &RustConnection, screen: usize, window: u32) -> Outcome<()> {
    /// As in [`bring_forward`].
    const USER: u32 = 2;
    let kind = atom(x11, "_NET_RESTACK_WINDOW")?;
    let above = u32::from(StackMode::ABOVE);
    let message = ClientMessageEvent::new(32, window, kind, [USER, 0, above, 0, 0]);
    let root = x11.setup().roots[screen].root;
    x11.send_event(false, root, to_manager(), message)?;
    x11.flush()?;
    Ok(())
}

pub(super) fn bring_forward(x11: &RustConnection, screen: usize, window: u32) -> Outcome<()> {
    /// Window managers keep a program from pushing itself in front of others, but not the user.
    const USER: u32 = 2;
    let kind = atom(x11, "_NET_ACTIVE_WINDOW")?;
    let message = ClientMessageEvent::new(32, window, kind, [USER, 0, 0, 0, 0]);
    let root = x11.setup().roots[screen].root;
    x11.send_event(false, root, to_manager(), message)?;
    // The connection may end right after this.
    x11.get_input_focus()?.reply()?;
    Ok(())
}

pub(super) fn set_hints(window: u32, is_bubble: bool) -> Outcome<()> {
    const ADD: u32 = 1;
    const PROGRAM: u32 = 1;
    const ALL_DESKTOPS: u32 = 0xFFFF_FFFF;
    let (x11, screen) = x11rb::connect(None)?;
    let root = x11.setup().roots[screen].root;
    // The window manager listens to these messages only once the window has appeared.
    let started = std::time::Instant::now();
    while x11.get_window_attributes(window)?.reply()?.map_state
        != x11rb::protocol::xproto::MapState::VIEWABLE
    {
        if started.elapsed() > WINDOW_START {
            return Err("the window does not appear".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // Without it the server empties the window with every new size, and it stays empty until Godot has renewed its swapchain.
    let keep = ChangeWindowAttributesAux::new().bit_gravity(Gravity::CENTER);
    x11.change_window_attributes(window, &keep)?.check()?;
    let send = |kind: u32, data: [u32; 5]| {
        let message = ClientMessageEvent::new(32, window, kind, data);
        x11.send_event(false, root, to_manager(), message).map(drop)
    };
    if is_bubble {
        // Window managers keep notifications above windows that only stay in front, whichever of those was raised last.
        let kind = atom(&x11, "_NET_WM_WINDOW_TYPE")?;
        let notification = atom(&x11, "_NET_WM_WINDOW_TYPE_NOTIFICATION")?;
        x11.change_property32(
            PropMode::REPLACE,
            window,
            kind,
            AtomEnum::ATOM,
            &[notification],
        )?;
    }
    let state = atom(&x11, "_NET_WM_STATE")?;
    if is_bubble {
        // KWin looks at the new kind only when this changes, and Godot may have set it already.
        const REMOVE: u32 = 0;
        let above = atom(&x11, "_NET_WM_STATE_ABOVE")?;
        send(state, [REMOVE, above, 0, PROGRAM, 0])?;
    }
    for name in [
        "_NET_WM_STATE_ABOVE",
        "_NET_WM_STATE_SKIP_TASKBAR",
        "_NET_WM_STATE_SKIP_PAGER",
        "_KDE_NET_WM_STATE_SKIP_SWITCHER",
        "_NET_WM_STATE_STICKY",
    ] {
        send(state, [ADD, atom(&x11, name)?, 0, PROGRAM, 0])?;
    }
    let desktop = atom(&x11, "_NET_WM_DESKTOP")?;
    send(desktop, [ALL_DESKTOPS, PROGRAM, 0, 0, 0])?;
    x11.flush()?;
    // The connection ends with this function, so the server must have read everything.
    x11.get_input_focus()?.reply()?;
    Ok(())
}

/// KWin ignores the desktop a window asks for, so it gets a script that sets it and runs once.
pub(super) fn show_on_all_desktops(file: &Path) -> Outcome<()> {
    let bus = Bus::session()?;
    let script = format!(
        "for (const window of workspace.windowList()) if (window.pid === {}) window.onAllDesktops = true;",
        std::process::id()
    );
    // Two windows may ask at the same time, each with a file of its own.
    KWinScript::run(&bus, file, &script).map(drop)
}
