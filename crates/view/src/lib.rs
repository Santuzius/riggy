//! `riggy-view`: the Godot extension that shows Riggy. Its nodes hold no rules: they show what the core reports. How something looks and moves is in the Godot files.

mod stage;
mod start;

/// What Godot loads. The macro generates unsafe code, so only this module allows it.
#[allow(unsafe_code)]
mod entry {
    use godot::prelude::*;

    struct RiggyView;

    // SAFETY: the library has no other entry point, and `godot/riggy.gdextension` names the version of Godot it is built for.
    #[gdextension]
    unsafe impl ExtensionLibrary for RiggyView {}
}
