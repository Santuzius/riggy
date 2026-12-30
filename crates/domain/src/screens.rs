//! Screens and the places on them.

/// A rectangle on the desktop in pixels, counted from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    /// The square with this side around this point.
    pub fn around((x, y): (i32, i32), side: i32) -> Self {
        Self {
            x: x - side / 2,
            y: y - side / 2,
            width: side,
            height: side,
        }
    }

    pub fn middle(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    /// The smallest area that holds both.
    pub fn joined_with(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    /// What both have in common; without width or height if that is nothing.
    pub fn shared_with(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self {
            x,
            y,
            width: (self.right().min(other.right()) - x).max(0),
            height: (self.bottom().min(other.bottom()) - y).max(0),
        }
    }

    /// The point in the area that is closest to this one.
    pub fn closest(self, (x, y): (i32, i32)) -> (i32, i32) {
        (
            x.clamp(self.x, self.right()),
            y.clamp(self.y, self.bottom()),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    /// Such as "eDP-1".
    pub name: String,
    pub area: Area,
    /// What panels leave free of it.
    pub free: Area,
}

/// What the mascot has to know about the desktop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Surroundings {
    /// The main screen first; empty while they are not known.
    pub screens: Vec<Screen>,
    pub locked: bool,
    /// The colours the user has chosen for all programs; none if the desktop does not say.
    pub scheme: Option<Scheme>,
}

/// Whether light writing is on a dark ground or dark writing on a light one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}
