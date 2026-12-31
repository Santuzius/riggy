//! The two windows that show the mascot, and what they and the window manager are told. The usual one is always there; the large one takes over while Riggy changes its size, see [`super::zoom`].

use std::sync::Arc;

use godot::classes::window::Flags;
use godot::classes::{Camera3D, InputEventMouseButton, Window};
use godot::prelude::*;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Area, Surroundings};

use super::moves::Moves;
use super::placement;
use super::zoom::{Step, Zoom};
use crate::habitat::window_number_for;

/// The side of the large window while it is not needed. It lies in the middle of Riggy.
const PARKED: i32 = 8;

/// A window and the camera whose picture it shows.
pub struct Sight {
    pub window: Gd<Window>,
    pub camera: Gd<Camera3D>,
}

pub struct Windows {
    usual: Sight,
    /// Godot opens windows that cannot get the focus past the window manager, so it appears without an animation and in no list of windows.
    large: Sight,
    /// The opening angle of the camera in the scene.
    opening: f32,
    /// The X11 number of the usual window. None without a display server.
    number: Option<u32>,
    manager: Arc<dyn WindowManager>,
    /// None without an X server; then there are no places.
    moves: Option<Moves>,
    zoom: Zoom,
    /// The size a window has got last.
    size: i32,
    /// The middle of the usual window before its size began to change.
    anchor: (i32, i32),
}

impl Windows {
    /// The cameras look from the direction the usual one has in the scene, from as far as needed to see everything up to `reach` around `middle`.
    pub fn new(
        mut usual: Sight,
        mut large: Sight,
        manager: Arc<dyn WindowManager>,
        middle: Vector3,
        reach: f32,
    ) -> Self {
        let number = window_number_for(usual.window.get_window_id());
        if let Some(number) = number {
            manager.keep_as_mascot(number);
        }
        let opening = usual.camera.get_fov();
        let distance = placement::camera_distance(reach, opening);
        let backwards = usual.camera.get_basis().col_c();
        usual.camera.set_position(middle + backwards * distance);
        large.camera.set_transform(usual.camera.get_transform());
        Self {
            usual,
            large,
            opening,
            number,
            manager,
            moves: number.and_then(Moves::of),
            zoom: Zoom::default(),
            size: 0,
            anchor: (0, 0),
        }
    }

    pub fn surroundings(&self) -> Surroundings {
        self.manager.surroundings()
    }

    /// Whether there is a window at all.
    pub fn exist(&self) -> bool {
        self.number.is_some()
    }

    /// Whether they can be put somewhere.
    pub fn have_places(&self) -> bool {
        self.moves.is_some()
    }

    /// Whether only the usual window is used, so that Riggy keeps its size.
    pub fn rest(&self) -> bool {
        self.zoom.rests()
    }

    /// Whether Riggy may change its size now.
    pub fn are_free(&self) -> bool {
        self.zoom.is_free()
    }

    /// The middle of the usual window on the screens.
    pub fn middle(&self) -> (i32, i32) {
        let window = &self.usual.window;
        let half = window.get_size() / 2;
        let corner = self.moves.as_ref().map(Moves::corner);
        let (x, y) = corner.unwrap_or_else(|| {
            let corner = window.get_position();
            (corner.x, corner.y)
        });
        (x + half.x, y + half.y)
    }

    /// The middle of Riggy while its size changes.
    pub fn anchor(&self) -> (i32, i32) {
        self.anchor
    }

    /// Where the mouse was in an event, seen from the middle of the window. Both windows have Riggy there. Where the mouse is now does not help: it may have gone on since.
    pub fn point_from_middle(&self, event: &Gd<InputEventMouseButton>) -> Vector2 {
        let large = &self.large.window;
        let window = if event.get_window_id() == i64::from(large.get_window_id()) {
            large
        } else {
            &self.usual.window
        };
        let size = window.get_size();
        event.get_position() - Vector2::new(size.x as f32, size.y as f32) / 2.0
    }

    /// Gives the usual window its size and its place. `seen` tells whether it already shows Riggy.
    pub fn place(&mut self, size: i32, middle: (i32, i32), seen: bool) {
        let area = Area::around(middle, size);
        self.size = size;
        if let Some(moves) = &mut self.moves {
            moves.tell(true);
        }
        if let (true, Some(number)) = (seen, self.number) {
            self.manager.place(number, area);
        } else {
            // The window manager may not know the new window yet, and nothing is seen that could jump.
            let window = &mut self.usual.window;
            window.set_size(Vector2i::new(size, size));
            window.set_position(Vector2i::new(area.x, area.y));
        }
    }

    /// Moves the usual window without a change of its size.
    pub fn shift(&self, middle: (i32, i32)) {
        if let Some(number) = self.number {
            self.manager.place(number, Area::around(middle, self.size));
        }
    }

    /// The usual window and its size, for a flight.
    pub fn to_carry(&self) -> Option<(u32, i32)> {
        self.number.map(|number| (number, self.size))
    }

    /// Lets Godot hear about its window only until it has got its size.
    pub fn keep_moves_quiet(&mut self) {
        let sized = self.zoom.rests() && self.usual.window.get_size().x == self.size;
        if let (true, Some(moves)) = (sized, &mut self.moves) {
            moves.tell(false);
        }
    }

    fn place_large(&mut self, size: i32) {
        let area = Area::around(self.anchor, size);
        let window = &mut self.large.window;
        window.set_size(Vector2i::new(size, size));
        window.set_position(Vector2i::new(area.x, area.y));
    }

    /// Lets every click through to what is below, or takes them. Only a mascot that takes clicks can be resized with the mouse, so the large window, still without anything to see, is open only then.
    pub fn let_clicks_through(&mut self, through: bool) {
        let window = &mut self.usual.window;
        window.set_mouse_passthrough_polygon(&PackedVector2Array::new());
        window.set_flag(Flags::MOUSE_PASSTHROUGH, through);
        self.zoom = Zoom::default();
        self.show_riggy();
        if self.number.is_some() {
            self.large.window.set_visible(!through);
        }
    }

    /// Takes clicks only inside this outline, which is given around Riggy's middle for the size 1.
    pub fn take_clicks(&mut self, outline: &[Vector2], riggy: f32) {
        for sight in [&mut self.usual, &mut self.large] {
            if !sight.window.is_visible() {
                continue;
            }
            let size = sight.window.get_size();
            let middle = Vector2::new(size.x as f32, size.y as f32) / 2.0;
            let points = outline.iter().map(|&point| middle + point * riggy);
            sight
                .window
                .set_mouse_passthrough_polygon(&points.collect());
        }
    }

    /// Whether Riggy can change its size.
    pub fn can_resize(&self) -> bool {
        self.large.window.is_visible()
    }

    /// Prepares another size of Riggy, whose middle is there now, up to `largest`.
    pub fn begin_resizing(&mut self, middle: (i32, i32), largest: i32) {
        if self.zoom.rests() {
            self.anchor = middle;
        }
        if self.zoom.begin() == Some(Step::PlaceLarge) {
            self.size = largest;
            self.place_large(largest);
        }
        self.show_riggy();
    }

    /// Goes on with another size by one picture. `settled` tells whether Riggy has reached the size `goal`. Returns what has been done.
    pub fn go_on_resizing(&mut self, settled: bool, goal: i32, seen: bool) -> Option<Step> {
        let changing = if self.zoom.waits_for_large() {
            &self.large.window
        } else {
            &self.usual.window
        };
        let sized = changing.get_size().x == self.size;
        let before = self.zoom;
        let step = self.zoom.next(sized, settled);
        if before != self.zoom {
            self.show_riggy();
        }
        match step {
            Some(Step::PlaceUsual) => self.place(goal, self.anchor, seen),
            Some(Step::ParkLarge) => self.place_large(PARKED),
            Some(Step::PlaceLarge) | None => {}
        }
        step
    }

    /// Lets Riggy appear in those windows that show it now.
    fn show_riggy(&mut self) {
        const EVERYTHING: u32 = 0xF_FFFF;
        let layers = |shown: bool| if shown { EVERYTHING } else { 0 };
        let (usual, large) = (self.zoom.usual_shows(), self.zoom.large_shows());
        self.usual.camera.set_cull_mask(layers(usual));
        self.large.camera.set_cull_mask(layers(large));
    }

    /// Shows Riggy in its size, whatever size the windows have at this moment. Returns whether anything had to change for it.
    pub fn fit_cameras(&mut self, riggy: f32) -> bool {
        let mut changed = false;
        for Sight { window, camera } in [&mut self.usual, &mut self.large] {
            let opening = placement::widened(self.opening, window.get_size().x as f32, riggy);
            // The large window is tiny while it rests; then nobody sees it.
            if opening > 1.0 && (opening - camera.get_fov()).abs() > 1e-3 {
                camera.set_fov(opening);
                changed = true;
            }
        }
        changed
    }
}
