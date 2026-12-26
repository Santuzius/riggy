//! Keeps the library in memory until the process ends.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // Godot unloads extensions shortly before it ends. The threads that watch the desktop still run then and would crash without their code.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo::rustc-cdylib-link-arg=-Wl,-z,nodelete");
    }
}
