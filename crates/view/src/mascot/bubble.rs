//! The text bubble at the mascot with what an agent has said, and the small label with what it works on for another agent, which waits until the bubble is gone. Both have a window of its own, since Riggy's is only a square around it.

use std::time::{Duration, Instant};

use godot::builtin::Side;
use godot::classes::display_server::HandleType;
use godot::classes::rendering_server::ViewportUpdateMode;
use godot::classes::window::Flags;
use godot::classes::{
    Button, CanvasItem, Control, DisplayServer, IWindow, Label, Node2D, Polygon2D, RenderingServer,
    Window,
};
use godot::global::HorizontalAlignment;
use godot::prelude::*;
use riggy_domain::agent::Note;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Area, Scheme, Screen};
use riggy_domain::speech::Spoken;

use super::moves::Moves;
use crate::motion::eased;
use crate::start;
use crate::themes::theme;

/// How long a text can be read. An agent's question stays on Riggy for the same time.
const READING: Duration = Duration::from_secs(30);
/// How long the bubble stays after the pointer has left it. It also bridges the moment in which nobody tells where the pointer is because another area is watched.
const RELEASING: Duration = Duration::from_millis(800);
/// How long the window manager gets to know the new window.
const OPENING: Duration = Duration::from_millis(700);
/// For how many seconds a note can be seen.
const NOTED: f32 = 8.0;
/// The size of its letters, in sizes of those in the bubble, and how far it stays away from Riggy.
const NOTE_LETTER: f32 = 0.8;
const NOTE_DISTANCE: f32 = 6.0;
/// What is said and what is only shown are told apart at a glance.
pub const SAID: &str = "🔊";
pub const GREETS: &str = "👋";
const AT_WORK: &str = "🛠️";
/// How fast the bubble appears and vanishes.
const FADING: f32 = 9.0;
/// How far the bubble is from Riggy's middle, in sizes of Riggy: it points between the antennae, or at the lower edge.
const ABOVE: f32 = 0.39;
const BELOW: f32 = 0.4;
/// Lets the user see the size of the letters before anybody has said anything.
const SAMPLE: &str = "This is how large my texts are.";
/// The side of the cross, how far it is from the corner and how large its sign is, in sizes of the letters.
const CROSS: f32 = 1.4;
const CORNER: f32 = 0.25;
const CROSS_LETTER: f32 = 1.3;

#[derive(GodotClass)]
#[class(base = Window, init)]
pub struct Bubble {
    base: Base<Window>,
    /// Everything there is to see.
    #[export]
    body: OnEditor<Gd<Control>>,
    /// As large as the text needs, with a margin all around.
    #[export]
    panel: OnEditor<Gd<Control>>,
    #[export]
    text: OnEditor<Gd<Label>>,
    /// Points to Riggy from its origin.
    #[export]
    tail: OnEditor<Gd<Node2D>>,
    #[export]
    tail_ground: OnEditor<Gd<Polygon2D>>,
    /// Closes the bubble. Only it takes clicks.
    #[export]
    cross: OnEditor<Gd<Button>>,
    /// What has the colour of the hologram.
    #[export]
    rims: Array<Gd<CanvasItem>>,
    /// The space between the edge and the text.
    #[export]
    margin: Vector2,
    /// What an agent works on. It has no tail, since nobody says it.
    #[export]
    note: OnEditor<Gd<Control>>,
    #[export]
    note_text: OnEditor<Gd<Label>>,
    #[export]
    note_margin: Vector2,
    /// How long the tail is.
    #[export]
    tail_length: f32,
    #[init(val = OnReady::manual())]
    manager: OnReady<Box<dyn WindowManager>>,
    /// The size of the letters and of the window in the scene.
    #[init(val = OnReady::manual())]
    designed: OnReady<(i32, Vector2i)>,
    /// The size the window has to have for its letters.
    space: Vector2i,
    /// The window while it is open.
    opened: Option<Opened>,
    /// The latest text, and when it came if it can still be read.
    text_shown: Option<Spoken>,
    speaker: Option<String>,
    said: Option<Instant>,
    /// The text is new, so its bubble has to come above the other Riggies.
    is_new: bool,
    /// When the pointer was last on the bubble, which stays for the user then.
    held: Option<Instant>,
    /// The user may close the bubble, and has just closed the one with this text.
    can_close: bool,
    closed: Option<Spoken>,
    /// Where the window takes clicks.
    clickable: Option<Rect2>,
    opacity: f32,
    /// The number of the latest note, and for how many seconds it still has to be seen.
    noted: Option<u64>,
    note_left: f32,
    note_opacity: f32,
    colour: Color,
    /// None while it has the colours of the scene.
    scheme: Option<Scheme>,
}

struct Opened {
    number: u32,
    since: Instant,
    moves: Option<Moves>,
    area: Option<Area>,
}

impl Opened {
    /// The window manager has had the time to get to know the window.
    fn is_known(&self) -> bool {
        self.since.elapsed() > OPENING
    }
}

#[godot_api]
impl IWindow for Bubble {
    fn ready(&mut self) {
        self.manager.init(start::window_manager());
        self.body.set_modulate(Color::TRANSPARENT_WHITE);
        self.note.set_modulate(Color::TRANSPARENT_WHITE);
        self.space = self.base().get_size();
        let letters = self.text.get_theme_font_size("font_size");
        self.designed.init((letters, self.space));
        let bubble = self.to_gd();
        let pressed = self.cross.signals().pressed();
        pressed.connect_other(&bubble, Self::close);
    }
}

impl Bubble {
    /// Opens or closes the window, in which nothing is seen as long as nobody says anything.
    pub fn switch(&mut self, on: bool) {
        if on == self.opened.is_some() {
            return;
        }
        self.opened = None;
        self.said = None;
        self.held = None;
        self.note_left = 0.0;
        if on {
            start::open_without_focus();
        }
        self.base_mut().set_visible(on);
        if !on {
            return;
        }
        let window = self.base().get_window_id();
        let number = DisplayServer::singleton()
            .window_get_native_handle_ex(HandleType::WINDOW_HANDLE)
            .window_id(window)
            .done();
        if let Some(number) = u32::try_from(number).ok().filter(|&number| number > 0) {
            self.manager.keep_as_bubble(number);
            self.opened = Some(Opened {
                number,
                since: Instant::now(),
                moves: Moves::of(number),
                area: None,
            });
        }
    }

    /// Writes in letters of this size. If that is a new one, the bubble shows it.
    pub fn write_in(&mut self, letters: i32) {
        if letters == self.text.get_theme_font_size("font_size") {
            return;
        }
        self.text.add_theme_font_size_override("font_size", letters);
        let note = (letters as f32 * NOTE_LETTER).round() as i32;
        self.note_text
            .add_theme_font_size_override("font_size", note);
        let cross = (letters as f32 * CROSS_LETTER) as i32;
        self.cross.add_theme_font_size_override("font_size", cross);
        let (usual, space) = *self.designed;
        self.space = space * letters / usual;
        // The first settings come before there is anybody to see.
        if self.opened.as_ref().is_some_and(Opened::is_known) {
            let last = self.text_shown.clone();
            let speaker = self.speaker.clone();
            self.say(
                last.unwrap_or_else(|| Spoken {
                    agent: None,
                    text: SAMPLE.into(),
                }),
                speaker.as_deref(),
                SAID,
            );
        }
    }

    pub fn say(&mut self, text: Spoken, speaker: Option<&str>, sign: &str) {
        if self.opened.is_none() || text.text.is_empty() {
            return;
        }
        match speaker {
            Some(name) => self.text.set_text(&format!("{sign} {name}\n{}", text.text)),
            None => self.text.set_text(&format!("{sign} {}", text.text)),
        }
        self.speaker = speaker.map(str::to_owned);
        self.text_shown = Some(text);
        self.said = Some(Instant::now());
        self.is_new = true;
    }

    /// Shows this note as soon as there is no bubble, if it is a new one. Without one, an older note is over.
    pub fn take_note(&mut self, note: Option<&Note>) {
        let number = note.map(|note| note.number);
        if std::mem::replace(&mut self.noted, number) == number {
            return;
        }
        self.note_left = 0.0;
        if let Some(note) = note.filter(|_| self.opened.is_some()) {
            self.note_text.set_text(&format!("{AT_WORK} {}", note.text));
            self.note_left = NOTED;
        }
    }

    /// The text does not count any more. It stays as long as the pointer is on it.
    pub fn fall_silent(&mut self) {
        self.said = None;
    }

    /// The text can still be read, because it is new or the user holds it with the pointer.
    fn is_read(&self) -> bool {
        let lasts = |since: Option<Instant>, time| since.is_some_and(|it| it.elapsed() < time);
        lasts(self.said, READING) || lasts(self.held, RELEASING)
    }

    /// Where the panel is on the screens while it can be read.
    pub fn area(&self) -> Option<Area> {
        let window = self.opened.as_ref()?.area?;
        if !self.is_read() || self.opacity == 0.0 {
            return None;
        }
        let (corner, size) = (self.panel.get_position(), self.panel.get_size());
        Some(Area {
            x: window.x + corner.x as i32,
            y: window.y + corner.y as i32,
            width: size.x as i32,
            height: size.y as i32,
        })
    }

    /// The pointer is on the bubble.
    pub fn hold(&mut self) {
        if self.is_read() {
            self.held = Some(Instant::now());
        }
    }

    /// Whether there is a cross with which the user can close the bubble.
    pub fn let_close(&mut self, can_close: bool) {
        self.can_close = can_close;
        self.cross.set_visible(can_close);
    }

    fn close(&mut self) {
        self.said = None;
        self.held = None;
        self.closed = self.text_shown.clone();
    }

    /// The text whose bubble the user has just closed.
    pub fn closed(&mut self) -> Option<Spoken> {
        self.closed.take()
    }

    /// Has light or dark colours from now on.
    pub fn wear(&mut self, scheme: Scheme) {
        if self.scheme.replace(scheme) == Some(scheme) {
            return;
        }
        let theme = theme(scheme);
        self.tail_ground
            .set_color(theme.get_color("ground", "BubbleGround"));
        // The nodes inside ask for their colours at once.
        self.base_mut().set_theme(&theme);
    }

    pub fn take_over(&mut self, colour: Color) {
        if colour != self.colour {
            self.colour = colour;
            for mut rim in self.rims.iter_shared() {
                rim.set_self_modulate(colour);
            }
        }
    }

    /// Goes on by one picture, at a Riggy of this size with its middle there. None while Riggy is not seen.
    pub fn go_on(&mut self, riggy: Option<(Vector2, f32)>, screens: &[Screen], delta: f32) {
        let is_sized = self.base().get_size() == self.space;
        let reads = self.is_read();
        let Some(opened) = &mut self.opened else {
            return;
        };
        let knows = opened.is_known();
        if let (true, Some(moves)) = (knows, &mut opened.moves) {
            moves.tell(!is_sized);
        }
        let shown = riggy.filter(|_| knows && reads);
        if shown.is_some() && self.is_new {
            self.is_new = false;
            self.manager.raise(opened.number);
        }
        let before = self.opacity;
        self.opacity = eased(before, f32::from(shown.is_some()), FADING, delta);
        if shown.is_none() && self.opacity < 0.01 {
            self.opacity = 0.0;
        }
        if self.opacity != before {
            let opacity = self.opacity;
            self.body
                .set_modulate(Color::from_rgba(1.0, 1.0, 1.0, opacity));
        }
        let note_before = self.note_opacity;
        // Never both at once.
        let notes = riggy.is_some() && knows && !reads && self.opacity == 0.0;
        self.fade_note(notes, delta);
        // An empty window needs no new pictures after the one that has emptied it.
        let is_seen = self.opacity > 0.0 || self.note_opacity > 0.0;
        if is_seen != (before > 0.0 || note_before > 0.0) {
            self.draw_always(is_seen);
        }
        if let Some((middle, size)) = riggy {
            if self.opacity > 0.0 {
                self.lean_on(middle, size, screens);
            } else if self.note_opacity > 0.0 {
                self.put_note(middle, size, screens);
            }
        }
        let cross = (shown.is_some() && self.can_close).then(|| {
            let corner = self.panel.get_position() + self.cross.get_position();
            Rect2::new(corner, self.cross.get_size())
        });
        self.take_clicks(cross);
    }

    /// A new bubble takes the place of a note at once.
    fn fade_note(&mut self, can_show: bool, delta: f32) {
        let before = self.note_opacity;
        let shows = can_show && self.note_left > 0.0;
        if shows {
            self.note_left -= delta;
        }
        self.note_opacity = eased(before, f32::from(shows), FADING, delta);
        if self.opacity > 0.0 || (!shows && self.note_opacity < 0.01) {
            self.note_opacity = 0.0;
        }
        if self.note_opacity != before {
            let opacity = self.note_opacity;
            self.note
                .set_modulate(Color::from_rgba(1.0, 1.0, 1.0, opacity));
        }
    }

    /// Lets every click through that is not in this part of the window.
    fn take_clicks(&mut self, part: Option<Rect2>) {
        if part == self.clickable {
            return;
        }
        self.clickable = part;
        let corners = part.map(|part| {
            let (start, end) = (part.position, part.end());
            let (right, left) = (Vector2::new(end.x, start.y), Vector2::new(start.x, end.y));
            PackedVector2Array::from([start, right, end, left])
        });
        let mut window = self.base_mut();
        if let Some(corners) = &corners {
            window.set_mouse_passthrough_polygon(corners);
        }
        window.set_flag(Flags::MOUSE_PASSTHROUGH, corners.is_none());
    }

    fn draw_always(&self, always: bool) {
        let mode = if always {
            ViewportUpdateMode::WHEN_VISIBLE
        } else {
            ViewportUpdateMode::ONCE
        };
        let picture = self.base().get_viewport_rid();
        RenderingServer::singleton().viewport_set_update_mode(picture, mode);
    }

    /// Puts the bubble to a Riggy of this size there.
    fn lean_on(&mut self, middle: Vector2, size: f32, screens: &[Screen]) {
        let window = self.space;
        let cross_space = self.cross_space();
        let panel = panel_size(&self.text, self.margin, cross_space, window.x as f32);
        let height = panel.y + self.tail_length;
        let space = (window.x, window.y);
        let Some(spot) = spot((middle.x, middle.y), size, space, height, screens) else {
            return;
        };
        let direction = if spot.is_above { 1.0 } else { -1.0 };
        let tip = if spot.is_above { window.y as f32 } else { 0.0 };
        self.tail.set_position(Vector2::new(spot.tip, tip));
        self.tail.set_scale(Vector2::new(1.0, direction));
        let left = (spot.tip - panel.x / 2.0).clamp(0.0, window.x as f32 - panel.x);
        let top = if spot.is_above {
            tip - height
        } else {
            self.tail_length
        };
        self.panel.set_position(Vector2::new(left.round(), top));
        self.panel.set_size(panel);
        let letters = self.letters();
        let (side, corner) = (CROSS * letters, CORNER * letters);
        self.cross
            .set_position(Vector2::new(panel.x - side - corner, corner));
        self.cross.set_size(Vector2::new(side, side));
        self.text
            .set_offset(Side::RIGHT, -(self.margin.x + cross_space));
        self.place(spot.window);
    }

    /// Puts the note to a Riggy of this size there.
    fn put_note(&mut self, middle: Vector2, size: f32, screens: &[Screen]) {
        let window = self.space;
        let panel = panel_size(&self.note_text, self.note_margin, 0.0, window.x as f32);
        let height = panel.y + NOTE_DISTANCE;
        let space = (window.x, window.y);
        let Some(spot) = spot((middle.x, middle.y), size, space, height, screens) else {
            return;
        };
        let left = (spot.tip - panel.x / 2.0).clamp(0.0, window.x as f32 - panel.x);
        let top = if spot.is_above {
            window.y as f32 - height
        } else {
            NOTE_DISTANCE
        };
        self.note.set_position(Vector2::new(left.round(), top));
        self.note.set_size(panel);
        self.place(spot.window);
    }

    /// Puts the window there.
    fn place(&mut self, area: Area) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        if opened.area != Some(area) {
            opened.area = Some(area);
            self.manager.place(opened.number, area);
        }
    }

    fn letters(&self) -> f32 {
        self.text.get_theme_font_size("font_size") as f32
    }

    /// What the cross needs beside the text, more than the margin there.
    fn cross_space(&self) -> f32 {
        if self.can_close {
            ((CROSS + CORNER) * self.letters() - self.margin.x / 2.0).max(0.0)
        } else {
            0.0
        }
    }
}

/// What the text of this label needs with this margin and with space for a cross, in a window of this width.
fn panel_size(label: &Gd<Label>, margin: Vector2, cross: f32, window: f32) -> Vector2 {
    // The label breaks a line that fills its width exactly, and rounding must not break one either.
    let spare = 2.0;
    let widest = window - 2.0 * margin.x - cross - spare;
    let Some(font) = label.get_theme_font("font") else {
        return Vector2::new(window, 0.0);
    };
    let size = label.get_theme_font_size("font_size");
    let line = font.get_height_ex().font_size(size).done();
    let between = label.get_theme_constant("line_spacing") as f32;
    let needed = font
        .get_multiline_string_size_ex(&label.get_text())
        .alignment(HorizontalAlignment::LEFT)
        .width(widest)
        .font_size(size)
        .done();
    let lines = (needed.y / line)
        .round()
        .clamp(1.0, label.get_max_lines_visible() as f32);
    let width = needed.x.ceil().min(widest) + spare;
    let height = (lines * (line + between)).ceil();
    Vector2::new(width + cross, height) + margin * 2.0
}

/// Where the window of a bubble goes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    window: Area,
    /// Where it points to Riggy, from the left side of the window.
    tip: f32,
    is_above: bool,
}

/// The place for a window of this size at a Riggy with its middle there, of which the bubble fills only `height`. It is above Riggy, or below if there is no space, and stays on the screen at the sides. None without a screen.
fn spot(
    middle: (f32, f32),
    riggy: f32,
    (width, height): (i32, i32),
    needed: f32,
    screens: &[Screen],
) -> Option<Spot> {
    let point = (middle.0.round() as i32, middle.1.round() as i32);
    let distance = |area: Area| {
        let (x, y) = area.closest(point);
        (x - point.0).pow(2) + (y - point.1).pow(2)
    };
    let screen = screens.iter().min_by_key(|screen| distance(screen.area))?;
    let free = screen.free;
    let above = (middle.1 - ABOVE * riggy).round() as i32;
    let below = (middle.1 + BELOW * riggy).round() as i32;
    let needed = needed.ceil() as i32;
    let is_above = above - needed >= free.y || below + needed > free.bottom();
    // Without space on either side it covers a part of Riggy.
    let y = if is_above {
        above.max(free.y + needed) - height
    } else {
        below
    };
    let x = (point.0 - width / 2).clamp(free.x, (free.right() - width).max(free.x));
    // The tail needs some of the edge.
    let edge = TAIL_SPACE.min(width as f32 / 2.0);
    Some(Spot {
        window: Area {
            x,
            y,
            width,
            height,
        },
        tip: (middle.0.round() - x as f32).clamp(edge, width as f32 - edge),
        is_above,
    })
}

/// How far the tail stays away from the round corners.
const TAIL_SPACE: f32 = 30.0;

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (i32, i32) = (400, 240);

    fn screens() -> Vec<Screen> {
        let area = Area {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let free = Area {
            height: 1040,
            ..area
        };
        vec![Screen {
            name: "eDP-1".into(),
            area,
            free,
        }]
    }

    #[test]
    fn the_bubble_is_above_riggy_and_points_at_it() {
        let spot = spot((1000.0, 800.0), 400.0, WINDOW, 100.0, &screens()).unwrap();
        assert!(spot.is_above);
        assert_eq!(spot.window.bottom(), 644);
        assert_eq!((spot.window.x, spot.tip), (800, 200.0));
    }

    #[test]
    fn a_small_riggy_in_the_corner_keeps_its_bubble_on_the_screen() {
        let spot = spot((1860.0, 980.0), 120.0, WINDOW, 100.0, &screens()).unwrap();
        assert_eq!(spot.window.right(), 1920);
        assert_eq!(spot.tip, 340.0);
        // Partly beyond the edge, the bubble still points from within its panel.
        let spot = self::spot((1915.0, 980.0), 120.0, WINDOW, 100.0, &screens()).unwrap();
        assert_eq!(spot.tip, 370.0);
    }

    #[test]
    fn without_space_above_the_bubble_is_below() {
        let below = spot((1000.0, 200.0), 400.0, WINDOW, 100.0, &screens()).unwrap();
        assert!(!below.is_above);
        assert_eq!(below.window.y, 360);
        // A Riggy as high as the screen leaves no space at all.
        let over = spot((1000.0, 540.0), 1080.0, WINDOW, 200.0, &screens()).unwrap();
        assert!(over.is_above);
        assert_eq!(over.window.bottom(), 200);
    }

    #[test]
    fn without_a_screen_there_is_no_place() {
        assert_eq!(spot((0.0, 0.0), 400.0, WINDOW, 100.0, &[]), None);
    }
}
