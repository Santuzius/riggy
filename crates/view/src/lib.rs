//! `riggy-view`: the Godot extension that shows Riggy. Its nodes hold no rules: they show what the core reports. How something looks and moves is in the Godot files.

mod avatar;
mod drone;
mod flight;
mod habitat;
mod hologram;
mod mascot;
mod monitors;
mod motion;
mod moves;
mod pictures;
mod placement;
mod projection;
mod ride;
mod room;
mod stage;
mod start;
mod zoom;

/// What Godot loads. The macro generates unsafe code, so only this module allows it.
#[allow(unsafe_code)]
mod entry {
    use godot::prelude::*;

    use crate::start;

    struct RiggyView;

    // SAFETY: the library has no other entry point, and `godot/riggy.gdextension` names the version of Godot it is built for.
    #[gdextension]
    unsafe impl ExtensionLibrary for RiggyView {
        /// Early enough to be there before Godot opens its window.
        fn min_level() -> InitLevel {
            InitLevel::Servers
        }

        fn on_stage_init(stage: InitStage) {
            if stage == InitStage::Servers {
                start::before_window();
            }
        }
    }
}
