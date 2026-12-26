//! The connected agents. Riggy shows the one that spoke last and does not rest.

use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentId, AgentSession, AgentState, Caller, Message, Page, Said};
use riggy_domain::monitors::Content;

/// How long Riggy itself shows that an agent has finished or asks something. Then it is idle.
const SHOWN: Duration = Duration::from_secs(30);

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
    /// When the agent told its state.
    said: Instant,
    /// When its latest message came.
    heard: Instant,
    /// Its latest message has been shown long enough. The agent itself still waits, or has finished.
    rests: bool,
}

impl Connected {
    /// Whether there is nothing new to see from it: the user knows by now that it has finished or asks something.
    fn is_old(&self) -> bool {
        let passes = matches!(self.session.state, AgentState::Done | AgentState::Question);
        passes && self.heard.elapsed() >= SHOWN
    }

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
        self.take_over(agent, message.state, Instant::now(), &message.text, false);
    }

    /// An agent shows the user a page, through a server of its own. Returns the agent it belongs to: the one that was started by the same program, or else a new one.
    pub fn showed(&mut self, browser: &Caller, page: &Page) -> AgentId {
        let agent = self.agent_of(browser).map(|known| {
            let caller = Caller {
                id: known.session.id,
                name: known.session.name.clone(),
                ancestors: known.ancestors.clone(),
            };
            (caller, known.session.state, known.said, known.only_browses)
        });
        let now = Instant::now();
        let (agent, state, said, only_browses) =
            agent.unwrap_or_else(|| (browser.clone(), AgentState::Working, now, true));
        let (state, said) = if page.reason.needs_user() {
            (AgentState::Question, now)
        } else {
            (state, said)
        };
        self.take_over(&agent, state, said, &page.text, only_browses);
        agent.id
    }

    /// What the agent has said last that it is doing, asked by its server with the browser tools.
    pub fn last_said(&self, browser: &Caller) -> Option<Said> {
        self.agent_of(browser).map(|known| Said {
            state: known.session.state,
            ago: known.said.elapsed(),
        })
    }

    /// The agent that a server with the browser tools belongs to.
    fn agent_of(&self, browser: &Caller) -> Option<&Connected> {
        // The newest wins if several are equally close.
        self.agents
            .iter()
            .rev()
            .filter_map(|known| Some((known.distance(browser)?, known)))
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, known)| known)
    }

    fn take_over(
        &mut self,
        agent: &Caller,
        state: AgentState,
        said: Instant,
        text: &str,
        only_browses: bool,
    ) {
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
            said,
            heard: Instant::now(),
            rests: false,
        });
    }

    /// Lets the agents rest whose latest message has been shown long enough.
    pub fn let_rest(&mut self) {
        for known in &mut self.agents {
            known.rests = known.is_old();
        }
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

    /// What the monitors show: the present session on the large one, then the others, the newest first. They keep what a resting agent has said.
    pub fn contents(&self) -> Vec<Content> {
        let present = self.present();
        let large = present.map_or(Content::Waiting, |session| {
            Content::Session(session.clone())
        });
        let others = self.agents.iter().rev().map(|known| &known.session);
        let others =
            others.filter(|session| present.is_none_or(|present| present.id != session.id));
        std::iter::once(large)
            .chain(others.map(|session| Content::Session(session.clone())))
            .collect()
    }

    /// The session Riggy shows, or else the newest of the agents that rest.
    pub fn present(&self) -> Option<&AgentSession> {
        let newest = self.agents.last().filter(|_| self.trial.is_none());
        self.shown().or(newest.map(|known| &known.session))
    }

    /// The session Riggy itself shows; none while it is idle.
    pub fn shown(&self) -> Option<&AgentSession> {
        match &self.trial {
            Some(Trial::Idle) => None,
            Some(Trial::State(session)) => Some(session),
            None => {
                let active = self.agents.iter().rev().find(|known| !known.rests);
                active.map(|known| &known.session)
            }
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
        let browser = browser(2, "Codex", &[101]);
        std::thread::sleep(Duration::from_millis(2));
        let before = Instant::now();
        sessions.showed(&browser, &page(PageReason::Result));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Done);
        let said = sessions.last_said(&browser).unwrap();
        assert_eq!(said.state, AgentState::Done);
        assert!(said.ago > before.elapsed());
        sessions.showed(&browser, &page(PageReason::SignIn));
        let said = sessions.last_said(&browser).unwrap();
        assert_eq!(said.state, AgentState::Question);
        assert!(said.ago <= before.elapsed());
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
        assert_eq!(sessions.last_said(&self::browser(4, "Zed", &[101])), None);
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
    fn a_question_and_an_end_are_shown_for_a_while() {
        let (claude, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let mut sessions = Sessions::default();
        /// As if this time had passed since the last message.
        fn wait(sessions: &mut Sessions, time: Duration) {
            let known = sessions.agents.last_mut().unwrap();
            known.heard = Instant::now().checked_sub(time).unwrap();
            sessions.let_rest();
        }
        for (state, passes) in [
            (AgentState::Working, false),
            (AgentState::Plan, false),
            (AgentState::Question, true),
            (AgentState::Done, true),
        ] {
            sessions.spoke(&claude, &message(state));
            wait(&mut sessions, SHOWN / 2);
            assert_eq!(sessions.shown().unwrap().state, state);
            wait(&mut sessions, SHOWN);
            assert_eq!(sessions.shown().is_none(), passes, "{state}");
        }
        // The monitor goes on showing how far it is.
        let on_monitor = Content::Session(sessions.agents[0].session.clone());
        assert_eq!(sessions.contents(), [on_monitor]);
        // Its tabs still depend on what it has said.
        let said = sessions.last_said(&browser(3, "Claude Code", &[101]));
        assert_eq!(said.unwrap().state, AgentState::Done);
        // Another agent that still works comes back into view.
        sessions.spoke(&codex, &message(AgentState::Working));
        sessions.spoke(&claude, &message(AgentState::Question));
        assert_eq!(sessions.shown().unwrap().name, "Claude Code");
        wait(&mut sessions, SHOWN);
        assert_eq!(sessions.shown().unwrap().name, "Codex");
        assert_eq!(sessions.present(), sessions.shown());
        assert_eq!(sessions.contents().len(), 2);
        sessions.spoke(&claude, &message(AgentState::Working));
        assert_eq!(sessions.shown().unwrap().name, "Claude Code");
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
