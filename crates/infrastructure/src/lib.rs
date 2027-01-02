//! The adapters behind the ports of `riggy-domain`: everything that touches files, sockets, sound and other programs.

pub mod agent_browser;
pub mod clock;
pub mod core_socket;
pub mod desktop;
mod download;
pub mod files;
pub mod packs;
pub mod processes;
pub mod search_engines;
pub mod sound;
pub mod speech_server;
pub mod vpn;
pub mod web_pages;
pub mod window_manager;
