//! Keeps the window's movements from Godot.
//!
//! Each time Godot hears that its window has got another place, it makes the pictures of the window anew ([source](https://github.com/godotengine/godot/blob/4.7-stable/platform/linuxbsd/x11/display_server_x11.cpp), `_window_changed`), and for some of them the window is empty. Only a new size needs that. So the X server tells Godot about its window only while a new size is on its way.

use godot::classes::DisplayServer;
use godot::classes::display_server::HandleType;
use godot::obj::Singleton;
use x11_dl::xlib::{Display, StructureNotifyMask, Xlib};

pub struct Moves {
    x11: Xlib,
    /// Godot's own connection: only the program that listens can stop to do so.
    display: *mut Display,
    window: u64,
    told: bool,
}

impl Moves {
    /// None without an X server.
    pub fn of(window: u32) -> Option<Self> {
        let server = DisplayServer::singleton();
        let display = server.window_get_native_handle(HandleType::DISPLAY_HANDLE);
        if display == 0 || server.get_name() != "X11" {
            return None;
        }
        Some(Self {
            x11: Xlib::open().ok()?,
            display: display as *mut Display,
            window: window.into(),
            told: true,
        })
    }

    /// Whether Godot gets to know where its window is and how large.
    #[allow(unsafe_code)]
    pub fn tell(&mut self, told: bool) {
        if told == self.told {
            return;
        }
        self.told = told;
        // SAFETY: Godot keeps the connection and the window open as long as its nodes live, and nodes run in the thread that uses the connection.
        unsafe {
            let mut window = std::mem::zeroed();
            if (self.x11.XGetWindowAttributes)(self.display, self.window, &raw mut window) == 0 {
                return;
            }
            let others = window.your_event_mask & !StructureNotifyMask;
            let events = if told {
                others | StructureNotifyMask
            } else {
                others
            };
            (self.x11.XSelectInput)(self.display, self.window, events);
            (self.x11.XFlush)(self.display);
        }
    }

    /// Where the upper left corner of the window is on the screens. Godot may not know it.
    #[allow(unsafe_code)]
    pub fn corner(&self) -> (i32, i32) {
        let (mut x, mut y, mut child) = (0, 0, 0);
        // SAFETY: as above.
        unsafe {
            let root = (self.x11.XDefaultRootWindow)(self.display);
            (self.x11.XTranslateCoordinates)(
                self.display,
                self.window,
                root,
                0,
                0,
                &raw mut x,
                &raw mut y,
                &raw mut child,
            );
        }
        (x, y)
    }
}
