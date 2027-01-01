//! Using a web page: what an agent does on it, and what it learns from that.

use crate::outline::{Changes, Outline};

/// Which of several that fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// There has to be one that fits best.
    Only,
    /// Counted from 0.
    Number(usize),
    Last,
}

/// How something on a page is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    /// By its number in the list, as in `e5`.
    Mark(u32),
    /// A point in the last picture, in its pixels.
    Spot(u32, u32),
    /// By its role, such as `button`, and maybe its name.
    Role { role: String, name: Option<Name> },
    /// A field by its name.
    Label(Name),
    /// Whatever shows this text.
    Text(Name),
    /// By an attribute of its HTML, such as `placeholder`.
    Attribute {
        attribute: &'static str,
        value: Name,
    },
    /// A CSS selector.
    Css(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    /// A part of the name is not enough.
    pub is_exact: bool,
}

impl Name {
    /// How well a name on the page fits: 2 if it is the same, 1 if it contains this one, without regard to case and spaces.
    pub fn fit(&self, name: &str) -> u8 {
        let even = |text: &str| {
            let words: Vec<_> = text.split_whitespace().collect();
            words.join(" ").to_lowercase()
        };
        // A label often ends with a colon or a star, which nobody mentions.
        let bare = |text: &str| {
            text.trim_end_matches([':', '*', ' ', '\u{a0}'])
                .trim()
                .to_owned()
        };
        let (wanted, name) = (even(&self.text), even(name));
        if wanted == name || bare(&wanted) == bare(&name) {
            2
        } else {
            u8::from(!self.is_exact && !wanted.is_empty() && name.contains(&wanted))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub by: By,
    pub which: Which,
}

impl Target {
    pub fn only(by: By) -> Self {
        Self {
            by,
            which: Which::Only,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Press {
    #[default]
    Once,
    Twice,
    /// With the right button, for a menu.
    Right,
}

/// What can be read from a page or a part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// All of it, if the flag is set.
    Text(bool),
    Value,
    Count,
    Address,
    Title,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaited {
    /// This many milliseconds.
    Time(u32),
    Text(String),
    Element(Target),
}

/// One thing an agent does in its tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Go(String),
    Back,
    Forward,
    Reload,
    Click(Target, Press),
    Fill {
        target: Target,
        text: String,
        /// Presses Enter afterwards.
        submit: bool,
    },
    /// Key by key, where the cursor is.
    Type(String),
    /// Keys such as `Enter` or `Control+a`.
    Press(String),
    Select(Target, String),
    Check(Target, bool),
    Hover(Target),
    Drag(Target, Target),
    /// To an element, or else a window further down, or up if it is false.
    Scroll(Result<Target, bool>),
    /// Hands files of this computer to a field for files.
    Upload(Target, Vec<String>),
    /// How to answer the next question in a window of its own, and what to enter there.
    Dialog(bool, Option<String>),
    Wait(Awaited),
    Tabs,
    OpenTab(Option<String>),
    UseTab(u32),
    /// The one in use without a number.
    CloseTab(Option<u32>),
    Look {
        target: Option<Target>,
        /// Only what can be used.
        usable: bool,
        /// Without an end after many lines.
        whole: bool,
    },
    Find(String),
    Get(Detail, Option<Target>),
    Picture(Option<Target>),
    /// What this JavaScript function returns in the page.
    Run(String),
}

impl Step {
    /// Whether the page may be another one afterwards.
    pub fn acts(&self) -> bool {
        !matches!(
            self,
            Self::Dialog(..)
                | Self::Tabs
                | Self::UseTab(_)
                | Self::CloseTab(_)
                | Self::Look { .. }
                | Self::Find(_)
                | Self::Get(..)
                | Self::Picture(_)
                | Self::Wait(Awaited::Time(_))
        )
    }
}

/// What a step has brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gain {
    Nothing,
    Text(String),
    Outline(Outline),
    /// A JPEG file.
    Picture(Vec<u8>),
}

/// What has become of the steps.
#[derive(Debug, Default)]
pub struct Course {
    /// One for each step that was tried. Only the last one can be a failure.
    pub gains: Vec<Result<Gain, String>>,
    /// What else has happened, such as a new tab.
    pub notes: Vec<String>,
    /// Where the agent is now.
    pub place: Option<Place>,
}

#[derive(Debug)]
pub struct Place {
    pub address: String,
    pub title: String,
    /// None if no step has acted.
    pub changes: Option<Changes>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_fits_without_its_colon_and_in_parts() {
        let name = |text: &str, is_exact| Name {
            text: text.into(),
            is_exact,
        };
        assert_eq!(name("e-mail  address", true).fit("E-mail address:"), 2);
        assert_eq!(name("mail", false).fit("E-mail address:"), 1);
        assert_eq!(name("mail", true).fit("E-mail address:"), 0);
        assert_eq!(name("", false).fit("E-mail"), 0);
    }
}
