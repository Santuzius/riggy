//! Where the view's process starts: the only place that chooses adapters.

use riggy_domain::messages::Client;
use riggy_domain::ports::{CoreLink, LinkClosed, WindowManager};
use riggy_infrastructure::core_socket::CoreSocket;
use riggy_infrastructure::folders;
use riggy_infrastructure::window_manager::{self, X11Desktop};

/// The options with which Godot opens no window or the editor.
const WITHOUT_MASCOT: [&str; 4] = ["--headless", "--import", "--editor", "-e"];

pub fn before_window() {
    if !std::env::args().any(|argument| WITHOUT_MASCOT.contains(&argument.as_str())) {
        window_manager::open_without_focus();
    }
}

pub fn core_link() -> Result<Box<dyn CoreLink>, LinkClosed> {
    CoreSocket::connected(&folders::socket(), Client::View)
        .map(|link| Box::new(link) as Box<dyn CoreLink>)
}

pub fn window_manager() -> Box<dyn WindowManager> {
    Box::new(X11Desktop::new(&folders::runtime()))
}
