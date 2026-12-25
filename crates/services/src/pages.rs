//! The web pages agents have read last, so that the user can check them. They are forgotten when Riggy ends.

use riggy_domain::agent::{ReadPage, ReadingPlace};

/// How many pages of each place are remembered.
const REMEMBERED: usize = 10;

/// A page and who has read it last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub page: ReadPage,
    /// The name of the agent's program.
    pub agent: String,
}

/// Each place has a list of its own: agents read many pages in private sessions, which must not push out the few with the user's sign-ins.
#[derive(Default)]
pub struct PagesRead {
    agent_browser: Vec<Entry>,
    private_session: Vec<Entry>,
}

impl PagesRead {
    /// The newest page is the last one.
    pub fn add(&mut self, agent: &str, pages: Vec<ReadPage>) {
        for page in pages {
            let entries = match page.place {
                ReadingPlace::AgentBrowser => &mut self.agent_browser,
                ReadingPlace::PrivateSession => &mut self.private_session,
            };
            entries.retain(|known| known.page.url != page.url);
            entries.insert(
                0,
                Entry {
                    page,
                    agent: agent.into(),
                },
            );
            entries.truncate(REMEMBERED);
        }
    }

    /// The newest first.
    pub fn last(&self, place: ReadingPlace) -> &[Entry] {
        match place {
            ReadingPlace::AgentBrowser => &self.agent_browser,
            ReadingPlace::PrivateSession => &self.private_session,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(number: usize, place: ReadingPlace) -> ReadPage {
        ReadPage {
            url: format!("https://example.org/{number}"),
            title: format!("Page {number}"),
            place,
        }
    }

    #[test]
    fn the_newest_pages_of_each_place_are_remembered_once() {
        use ReadingPlace::{AgentBrowser, PrivateSession};
        let mut read = PagesRead::default();
        read.add("Codex", vec![page(1, AgentBrowser), page(2, AgentBrowser)]);
        read.add(
            "Zed",
            (0..50).map(|number| page(number, PrivateSession)).collect(),
        );
        read.add("Zed", vec![page(1, AgentBrowser)]);
        let last = |place| -> Vec<(&str, &str)> {
            let entries = read.last(place).iter();
            entries
                .map(|entry| (entry.page.title.as_str(), entry.agent.as_str()))
                .collect()
        };
        assert_eq!(last(AgentBrowser), [("Page 1", "Zed"), ("Page 2", "Codex")]);
        assert_eq!(last(PrivateSession).len(), REMEMBERED);
        assert_eq!(last(PrivateSession)[0], ("Page 49", "Zed"));
    }
}
