//! The settings on their monitor: a picture that the user can click and type into.

use godot::classes::node::ProcessMode;
use godot::classes::notify::NodeNotification;
use godot::classes::sub_viewport::UpdateMode;
use godot::classes::{InputEvent, InputEventMouse, InputEventMouseButton, SubViewport, Texture2D};
use godot::prelude::*;

use crate::settings::SettingsPanel;

/// The panel is laid out for this height, however many pixels it gets.
const LINES: f32 = 700.0;
/// The most pixels from top to bottom.
const FINEST: f32 = 2160.0;

pub struct SettingsPicture {
    canvas: Gd<SubViewport>,
    panel: Gd<SettingsPanel>,
    /// Width divided by height.
    format: f32,
    open: bool,
}

impl SettingsPicture {
    /// It is closed at first and needs no time.
    pub fn new(panel: &Gd<PackedScene>, format: f32, parent: &mut Gd<Node>) -> Self {
        let mut canvas = SubViewport::new_alloc();
        canvas.set_disable_3d(true);
        // As in a window; otherwise the picture of Riggy in it would be too dark.
        canvas.set_use_hdr_2d(true);
        canvas.set_embedding_subwindows(true);
        canvas.set_size_2d_override(Vector2i::new((LINES * format) as i32, LINES as i32));
        canvas.set_size_2d_override_stretch(true);
        canvas.set_update_mode(UpdateMode::DISABLED);
        canvas.set_process_mode(ProcessMode::DISABLED);
        let panel = panel.instantiate_as::<SettingsPanel>();
        canvas.add_child(&panel);
        parent.add_child(&canvas);
        Self {
            canvas,
            panel,
            format,
            open: false,
        }
    }

    pub fn panel(&mut self) -> &mut Gd<SettingsPanel> {
        &mut self.panel
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// What is on the monitor while it is open.
    pub fn picture(&self) -> Gd<Texture2D> {
        let picture = self.canvas.get_texture();
        picture.expect("a viewport has a picture").upcast()
    }

    /// Opens for a window of this height.
    pub fn open(&mut self, height: i32) -> Gd<Texture2D> {
        self.open = true;
        self.fit(height);
        self.canvas.set_update_mode(UpdateMode::ALWAYS);
        self.canvas.set_process_mode(ProcessMode::INHERIT);
        // Otherwise Godot believes that the mouse is elsewhere.
        self.canvas.notify(NodeNotification::VP_MOUSE_ENTER);
        self.picture()
    }

    pub fn close(&mut self) {
        self.open = false;
        self.canvas.gui_release_focus();
        self.canvas.notify(NodeNotification::VP_MOUSE_EXIT);
        self.canvas.set_update_mode(UpdateMode::DISABLED);
        self.canvas.set_process_mode(ProcessMode::DISABLED);
    }

    /// Gets as many pixels as the window shows of it.
    pub fn fit(&mut self, height: i32) {
        let height = (height as f32).clamp(LINES / 2.0, FINEST);
        let size = Vector2i::new((height * self.format) as i32, height as i32);
        if self.canvas.get_size() != size {
            self.canvas.set_size(size);
        }
    }

    /// Closes open lists and palettes. Returns whether there were any. In an ordinary window Godot does this when the window itself gets the focus back, which a picture never has.
    pub fn close_popups(&mut self) -> bool {
        let popups = self.canvas.get_embedded_subwindows();
        for mut popup in popups.iter_shared() {
            popup.hide();
        }
        !popups.is_empty()
    }

    /// The user clicks beside an open list or palette.
    fn is_beside_popups(&self, at: Vector2) -> bool {
        let at = at * Vector2::new(LINES * self.format, LINES);
        let at = Vector2i::new(at.x as i32, at.y as i32);
        let popups = self.canvas.get_embedded_subwindows();
        let mut areas = popups
            .iter_shared()
            .map(|popup| Rect2i::new(popup.get_position(), popup.get_size()));
        !popups.is_empty() && !areas.any(|area| area.contains_point(at))
    }

    pub fn type_in(&mut self, event: &Gd<InputEvent>) {
        self.canvas.push_input(event);
    }

    /// Hands on what the mouse does. `at` is its place on the monitor, from 0 to 1 to the right and down.
    pub fn point(&mut self, event: &Gd<InputEventMouse>, at: Vector2) {
        let button = event.clone().try_cast::<InputEventMouseButton>();
        if button.is_ok_and(|button| button.is_pressed()) && self.is_beside_popups(at) {
            self.close_popups();
            return;
        }
        let size = self.canvas.get_size();
        let at = at * Vector2::new(size.x as f32, size.y as f32);
        let mut event = event.duplicate_resource().cast::<InputEventMouse>();
        event.set_position(at);
        event.set_global_position(at);
        self.canvas.push_input(&event);
    }
}
