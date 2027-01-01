//! A page as a list of what is on it: short enough for an agent to read before every step.

use std::collections::HashMap;

/// Something on a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// Its number, by which an agent can name it; none for what cannot be used.
    pub mark: Option<u32>,
    /// How many others it is in.
    pub depth: usize,
    /// As in HTML for assistive technology, such as `button`; `text` for plain text.
    pub role: String,
    pub name: String,
    /// What is entered or chosen.
    pub value: Option<String>,
    /// Such as `checked`.
    pub states: Vec<&'static str>,
    /// What can be chosen, as long as it is little.
    pub choices: Vec<String>,
    /// What the page calls it in its own code, if it has no name.
    pub hint: Option<String>,
    /// It holds others, and is only worth a line with something in it.
    pub holds: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    pub items: Vec<Item>,
}

/// What is different on a page after some steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changes {
    /// It is another page, with all that can be used on it.
    Page(Outline),
    Parts {
        new: Vec<String>,
        gone: Vec<String>,
    },
}

/// How many letters of a name or a text are shown.
const NAME: usize = 120;
/// How many lines of changes of one kind are told.
const TOLD: usize = 25;
/// Up to so many lines a new page is shown at once instead of only being counted.
const SMALL: usize = 40;

impl Item {
    /// As an agent reads it, such as `e5 textbox "Name" = "Ada"`.
    pub fn line(&self) -> String {
        let mut line = match self.mark {
            Some(mark) => format!("e{mark} {}", self.role),
            None => self.role.clone(),
        };
        if !self.name.is_empty() {
            line += &format!(" \"{}\"", shortened(&self.name));
        }
        if let Some(hint) = &self.hint {
            line += &format!(" ({})", shortened(hint));
        }
        if let Some(value) = &self.value {
            line += &format!(" = \"{}\"", shortened(value));
        }
        if !self.choices.is_empty() {
            let choices: Vec<_> = self.choices.iter().map(|one| shortened(one)).collect();
            line += &format!(" ({})", choices.join(" | "));
        }
        if !self.states.is_empty() {
            line += &format!(" [{}]", self.states.join(", "));
        }
        line
    }
}

impl Outline {
    /// Only what can be used, and the groups it stands in.
    pub fn usable(&self) -> Self {
        self.only(|item| item.mark.is_some())
    }

    /// The items that fit, and the groups they stand in.
    fn only(&self, fits: impl Fn(&Item) -> bool) -> Self {
        let mut items: Vec<Item> = Vec::new();
        // From the end, where it is known whether something in a group fits.
        let mut inner: Option<usize> = None;
        for item in self.items.iter().rev() {
            let holds_some = item.holds && inner.is_some_and(|depth| depth > item.depth);
            if fits(item) || holds_some {
                inner = Some(item.depth);
                items.push(item.clone());
            } else if inner.is_some_and(|depth| depth > item.depth) {
                inner = Some(item.depth);
            }
        }
        items.reverse();
        Self { items }
    }

    /// What has these words in its line.
    pub fn with(&self, words: &str) -> Self {
        let words = words.to_lowercase();
        self.only(|item| item.line().to_lowercase().contains(&words))
    }

    /// How many links can be used, and how many other things.
    fn counts(&self) -> (usize, usize) {
        let marked = self.items.iter().filter(|item| item.mark.is_some());
        let (links, others): (Vec<_>, Vec<_>) = marked.partition(|item| item.role == "link");
        (links.len(), others.len())
    }

    /// At most this many lines, and how many more there are.
    pub fn told(&self, most: usize) -> (String, usize) {
        // What stands in groups that are left out moves to the left.
        let mut around: Vec<usize> = Vec::new();
        let lines: Vec<_> = self
            .items
            .iter()
            .take(most)
            .map(|item| {
                while around.last().is_some_and(|&depth| depth >= item.depth) {
                    around.pop();
                }
                let line = format!("{}{}", "  ".repeat(around.len()), item.line());
                if item.holds {
                    around.push(item.depth);
                }
                line
            })
            .collect();
        (lines.join("\n"), self.items.len().saturating_sub(most))
    }

    /// What has changed since `before`, on the same page.
    pub fn changes(&self, before: &Self) -> Changes {
        let lines = |outline: &Self| -> Vec<String> {
            let items = outline
                .items
                .iter()
                .filter(|item| !item.holds || !item.name.is_empty());
            items.map(Item::line).collect()
        };
        let (old, new) = (lines(before), lines(self));
        // What is still there and only looks different is told once, as it is now.
        let stays = |line: &String| {
            let mark = line.split(' ').next().filter(|mark| is_mark(mark));
            mark.is_some_and(|mark| new.iter().any(|line| line.split(' ').next() == Some(mark)))
        };
        let mut gone = without(&old, &new);
        gone.retain(|line| !stays(line));
        Changes::Parts {
            new: without(&new, &old),
            gone,
        }
    }
}

impl Changes {
    /// As an agent reads it; none if nothing has changed.
    pub fn told(&self) -> Option<String> {
        match self {
            Self::Page(usable) => {
                let all = usable.items.len();
                Some(match all {
                    0 => "Nothing on it can be clicked or filled in.".into(),
                    1..=SMALL => usable.told(SMALL).0,
                    _ => {
                        let (links, others) = usable.counts();
                        format!(
                            "On it: links {links}, fields and buttons {others}. See them with `snapshot -i`, or look for one with `find \"words\"`."
                        )
                    }
                })
            }
            Self::Parts { new, gone } => {
                let part = |sign: &str, lines: &[String]| {
                    let mut told: Vec<_> = lines
                        .iter()
                        .take(TOLD)
                        .map(|line| format!("{sign} {line}"))
                        .collect();
                    if lines.len() > TOLD {
                        told.push(format!("{sign} … {} more", lines.len() - TOLD));
                    }
                    told
                };
                let told = [part("+", new), part("-", gone)].concat();
                (!told.is_empty()).then(|| told.join("\n"))
            }
        }
    }
}

/// The lines that are not in `others`, as often as they are missing there.
fn without(lines: &[String], others: &[String]) -> Vec<String> {
    let mut left: HashMap<&str, usize> = HashMap::new();
    for line in others {
        *left.entry(line.as_str()).or_default() += 1;
    }
    let is_new = |line: &&String| match left.get_mut(line.as_str()) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    };
    lines.iter().filter(is_new).cloned().collect()
}

/// Whether a word is the number of an item, such as `e5`.
fn is_mark(word: &str) -> bool {
    let number = word.strip_prefix('e').unwrap_or_default();
    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}

/// In one line, and cut if it is long.
fn shortened(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    let text = words.join(" ");
    match text.char_indices().nth(NAME) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(mark: u32, depth: usize, role: &str, name: &str) -> Item {
        Item {
            mark: (mark > 0).then_some(mark),
            depth,
            role: role.into(),
            name: name.into(),
            holds: role == "group",
            ..Item::default()
        }
    }

    fn form() -> Outline {
        Outline {
            items: vec![
                item(0, 0, "heading", "Order"),
                item(1, 0, "textbox", "Name"),
                item(0, 0, "group", "Size"),
                item(2, 1, "radio", "Small"),
                item(0, 1, "text", "For one"),
                item(0, 0, "group", "Notes"),
                item(0, 1, "text", "None"),
                item(3, 0, "button", "Send"),
            ],
        }
    }

    #[test]
    fn what_can_be_used_keeps_its_groups() {
        let (told, more) = form().usable().told(10);
        assert_eq!(
            told,
            "e1 textbox \"Name\"\ngroup \"Size\"\n  e2 radio \"Small\"\ne3 button \"Send\""
        );
        assert_eq!(more, 0);
        assert_eq!(form().told(2).1, 6);
        assert_eq!(form().usable().counts(), (0, 3));
    }

    #[test]
    fn words_are_found_with_the_group_around_them() {
        assert_eq!(
            form().with("SMALL").told(9).0,
            "group \"Size\"\n  e2 radio \"Small\""
        );
        assert!(form().with("large").items.is_empty());
    }

    #[test]
    fn only_what_is_different_is_told() {
        let mut after = form();
        after.items[1].value = Some("Ada".into());
        after.items[3].states = vec!["checked"];
        after.items.push(item(0, 0, "alert", "Thank you"));
        let told = after.changes(&form()).told().unwrap();
        assert_eq!(
            told,
            "+ e1 textbox \"Name\" = \"Ada\"\n+ e2 radio \"Small\" [checked]\n+ alert \"Thank you\""
        );
        assert_eq!(form().changes(&form()).told(), None);
    }

    #[test]
    fn a_large_page_is_only_counted() {
        let links = (1..50).map(|mark| item(mark, 0, "link", "More"));
        let mut large = Outline {
            items: links.collect(),
        };
        large.items.push(item(50, 0, "button", "Send"));
        let told = Changes::Page(large).told().unwrap();
        assert!(told.starts_with("On it: links 49, fields and buttons 1."));
    }
}
