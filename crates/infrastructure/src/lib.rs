//! The adapters behind the ports of `riggy-domain`: everything that touches files, sockets, sound and other programs.

pub mod autostart;
pub mod child;
pub mod core_socket;
pub mod desktop;
#[cfg(test)]
mod fake_server;
pub mod folders;
pub mod graphics;
pub mod old_kwin_script;
pub mod rooms;
pub mod settings_files;
pub mod sound;
pub mod speech_server;
pub mod view_program;
pub mod window_manager;
