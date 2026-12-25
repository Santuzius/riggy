//! The connected agents. Riggy shows the one that spoke last.

use riggy_domain::agent::{AgentId, AgentSession, AgentState, Caller, Message, Page};
use riggy_domain::monitors::Content;

#[derive(Default)]
pub struct Sessions {
    /// Ordered by their latest message, the newest last.
    agents: Vec<Connected>,
    trial: Option<Trial>,
}

struct Connected {
    session: AgentSession,
    ancestors: Vec<u32>,
    /// Its server with the browser tools has started the session, since the agent has not spoken yet.
    only_browses: bool,
}

impl Connected {
    /// How many programs lie between the server with the browser tools and the program that started both servers; none if that is not the same agent. With several agents in one program the closest is meant.
    fn distance(&self, browser: &Caller) -> Option<usize> {
        let agent = self.ancestors.first()?;
        let is_namesake = self.session.name == browser.name;
        browser
            .ancestors
            .iter()
            .position(|program| is_namesake && program == agent)
    }
}

/// What the user tries out. It hides the agents until one of them speaks.
enum Trial {
    Idle,
    State(AgentSession),
}

impl Sessions {
    /// Takes over an agent's message; its first one starts the session.
    pub fn spoke(&mut self, agent: &Caller, message: &Message) {
        // Now the agent has a session of its own.
        self.agents.retain(|known| {
            !(known.only_browses
                && known.session.name == agent.name
                && agent
                    .ancestors
                    .first()
                    .is_some_and(|program| known.ancestors.contains(program)))
        });
        self.take_over(agent, message.state, &message.text, false);
    }

    /// An agent shows the user a page, through a server of its own. Returns the agent it belongs to: the one that was started by the same program, or else a new one.
    pub fn showed(&mut self, browser: &Caller, page: &Page) -> AgentId {
        // The newest wins if several are equally close.
        let agent = self
            .agents
            .iter()
            .rev()
            .filter_map(|known| Some((known.distance(browser)?, known)))
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, known)| {
                let caller = Caller {
                    id: known.session.id,
                    name: known.session.name.clone(),
                    ancestors: known.ancestors.clone(),
                };
                (caller, known.session.state, known.only_browses)
            });
        let (agent, state, only_browses) =
            agent.unwrap_or_else(|| (browser.clone(), AgentState::Working, true));
        let state = if page.reason.needs_user() {
            AgentState::Question
        } else {
            state
        };
        self.take_over(&agent, state, &page.text, only_browses);
        agent.id
    }

    fn take_over(&mut self, agent: &Caller, state: AgentState, text: &str, only_browses: bool) {
        self.left(agent.id);
        self.trial = None;
        self.agents.push(Connected {
            session: AgentSession {
                id: agent.id,
                name: agent.name.clone(),
                state,
                text: text.into(),
            },
            ancestors: agent.ancestors.clone(),
            only_browses,
        });
    }

    pub fn left(&mut self, id: AgentId) {
        self.agents.retain(|known| known.session.id != id);
    }

    /// Shows a state, or idleness, that comes from no agent.
    pub fn try_out(&mut self, state: Option<AgentState>) {
        self.trial = Some(state.map_or(Trial::Idle, |state| {
            Trial::State(AgentSession {
                id: AgentId::NOBODY,
                name: "riggy show".into(),
                state,
                text: String::new(),
            })
        }));
    }

    /// What the monitors show: the session of the large one is the one Riggy shows, the others follow, the newest first.
    pub fn contents(&self) -> Vec<Content> {
        let shown = self.shown();
        let large = shown.map_or(Content::Waiting, |session| {
            Content::Session(session.clone())
        });
        let others = self.agents.iter().rev().map(|known| &known.session);
        let others = others.filter(|session| shown.is_none_or(|shown| shown.id != session.id));
        std::iter::once(large)
            .chain(others.map(|session| Content::Session(session.clone())))
            .collect()
    }

    /// The session Riggy shows.
    pub fn shown(&self) -> Option<&AgentSession> {
        match &self.trial {
            Some(Trial::Idle) => None,
            Some(Trial::State(session)) => Some(session),
            None => self.agents.last().map(|known| &known.session),
        }
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::PageReason;
    use riggy_domain::language::Language;

    use super::*;

    fn message(state: AgentState) -> Message {
        Message {
            text: format!("I am at {state}"),
            language: Language::English,
            state,
        }
    }

    /// An agent whose program has a number of its own.
    fn agent(id: u64, name: &str) -> Caller {
        Caller {
            id: AgentId(id),
            name: name.into(),
            ancestors: vec![100 + id as u32, 7],
        }
    }

    /// A server with the browser tools, started by these programs.
    fn browser(id: u64, name: &str, ancestors: &[u32]) -> Caller {
        Caller {
            ancestors: ancestors.into(),
            ..agent(id, name)
        }
    }

    fn page(reason: PageReason) -> Page {
        Page {
            url: "https://example.org".into(),
            reason,
            text: "Look at this".into(),
            language: Language::English,
        }
    }

    #[test]
    fn a_page_belongs_to_the_agent_started_by_the_same_program() {
        let mut sessions = Sessions::default();
        let name = "Claude Code";
        sessions.spoke(&agent(1, name), &message(AgentState::Working));
        sessions.spoke(&agent(2, name), &message(AgentState::Working));
        // A shell lies between the agent and its server.
        let browser = browser(3, name, &[50, 101, 7]);
        assert_eq!(
            sessions.showed(&browser, &page(PageReason::SignIn)),
            AgentId(1)
        );
        let shown = sessions.shown().unwrap();
        assert_eq!((shown.id, shown.state), (AgentId(1), AgentState::Question));
        assert_eq!(shown.text, "Look at this");
        assert_eq!(sessions.contents().len(), 2);
        // The agent stays when its server goes.
        sessions.left(browser.id);
        assert_eq!(sessions.contents().len(), 2);
    }

    #[test]
    fn a_result_leaves_the_state_as_it_is() {
        let mut sessions = Sessions::default();
        sessions.spoke(&agent(1, "Codex"), &message(AgentState::Done));
        sessions.showed(&browser(2, "Codex", &[101]), &page(PageReason::Result));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Done);
    }

    #[test]
    fn an_agent_that_only_browses_gets_a_session_until_it_speaks() {
        let mut sessions = Sessions::default();
        sessions.spoke(&agent(1, "Codex"), &message(AgentState::Working));
        let browser = browser(2, "Claude Code", &[103, 7]);
        for _ in 0..2 {
            let shown = sessions.showed(&browser, &page(PageReason::Check));
            assert_eq!(shown, AgentId(2));
        }
        assert_eq!(sessions.contents().len(), 2);
        sessions.spoke(&agent(3, "Claude Code"), &message(AgentState::Working));
        assert_eq!(sessions.shown().unwrap().id, AgentId(3));
        assert_eq!(sessions.contents().len(), 2);
    }

    #[test]
    fn the_agent_that_spoke_last_is_shown() {
        let (claude, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let mut sessions = Sessions::default();
        assert_eq!(sessions.shown(), None);
        sessions.spoke(&claude, &message(AgentState::Working));
        sessions.spoke(&codex, &message(AgentState::Plan));
        assert_eq!(sessions.shown().unwrap().name, "Codex");
        sessions.spoke(&claude, &message(AgentState::Question));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Question);
        sessions.left(AgentId(1));
        assert_eq!(sessions.shown().unwrap().name, "Codex");
    }

    #[test]
    fn the_large_monitor_shows_the_agent_that_spoke_last() {
        let mut sessions = Sessions::default();
        let names = |sessions: &Sessions| -> Vec<String> {
            let contents = sessions.contents().into_iter();
            contents
                .map(|content| match content {
                    Content::Waiting => "nobody".into(),
                    Content::Session(session) => session.name,
                })
                .collect()
        };
        assert_eq!(names(&sessions), ["nobody"]);
        for (id, name) in [(1, "Claude Code"), (2, "Codex"), (3, "OpenCode")] {
            sessions.spoke(&agent(id, name), &message(AgentState::Working));
        }
        assert_eq!(names(&sessions), ["OpenCode", "Codex", "Claude Code"]);
        sessions.try_out(None);
        assert_eq!(names(&sessions)[..2], ["nobody", "OpenCode"]);
    }

    #[test]
    fn a_trial_lasts_until_an_agent_speaks() {
        let mut sessions = Sessions::default();
        sessions.spoke(&agent(1, "Codex"), &message(AgentState::Working));
        sessions.try_out(Some(AgentState::Plan));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Plan);
        sessions.try_out(None);
        assert_eq!(sessions.shown(), None);
        sessions.spoke(&agent(1, "Codex"), &message(AgentState::Done));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Done);
    }
}
