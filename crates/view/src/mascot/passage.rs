//! How Riggy comes to the desktop and leaves it: through its closest side, left or right.

use riggy_domain::screens::Screen;

use super::placement;

/// For how many pictures Riggy waits outside for a window that does not go where it should.
const PATIENCE: u8 = 120;

/// Riggy waits outside of the desktop until its window is there and it looks to where it will fly.
#[derive(Clone, Copy)]
pub struct Entrance {
    pub outside: (i32, i32),
    pub to_the_right: bool,
    /// For how many pictures it has waited.
    pictures: u8,
}

impl Entrance {
    /// The way in to this place for a mascot of this size. None without a screen.
    pub fn to(middle: (i32, i32), size: i32, screens: &[Screen]) -> Option<Self> {
        let outside = placement::outside(middle, size, screens)?;
        Some(Self {
            outside,
            to_the_right: outside.0 < middle.0,
            pictures: 0,
        })
    }

    /// One more picture has passed.
    pub fn wait(&mut self) {
        self.pictures = self.pictures.saturating_add(1);
    }

    /// Whether the window, whose middle is there now, is where Riggy comes from, or will never be.
    pub fn is_reached(self, window: (i32, i32)) -> bool {
        window == self.outside || self.pictures > PATIENCE
    }
}

/// How Riggy leaves the desktop.
#[derive(Clone, Copy)]
pub enum Exit {
    /// Nothing is seen of it, or there is no way out.
    AtOnce,
    /// To the side, until its middle is there.
    Through { x: f32, to_the_right: bool },
}

impl Exit {
    /// The way out from this place for a mascot of this size.
    pub fn from(middle: (i32, i32), size: i32, screens: &[Screen]) -> Self {
        match placement::outside(middle, size, screens) {
            Some((x, _)) => Self::Through {
                x: x as f32,
                to_the_right: x > middle.0,
            },
            None => Self::AtOnce,
        }
    }

    /// Whether Riggy has left, with its middle there now.
    pub fn is_passed(self, middle: f32) -> bool {
        match self {
            Self::AtOnce => true,
            Self::Through {
                x,
                to_the_right: true,
            } => middle >= x,
            Self::Through { x, .. } => middle <= x,
        }
    }
}
