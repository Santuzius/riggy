//! The adapters behind the ports of `riggy-domain`: everything that touches files, sockets, sound and other programs.

mod child;
pub mod core_socket;
#[cfg(test)]
mod fake_server;
pub mod folders;
pub mod settings_files;
pub mod sound;
pub mod speech_server;
