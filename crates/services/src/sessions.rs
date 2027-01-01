//! The connected agents. Each program shows its latest session that does not rest.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use riggy_domain::agent::{
    AgentId, AgentSession, AgentState, Caller, Message, Note, Page, Present, Said,
};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::language::Language;
use riggy_domain::monitors::{Content, room_places};
use riggy_domain::speech::Spoken;

/// How long an agent may be silent and still count as working. One that the user has interrupted never says so.
const AT_WORK: Duration = Duration::from_secs(30 * 60);

/// How long Riggy itself shows that an agent has finished or waits for the user. Then it is idle.
const SHOWN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Sessions {
    /// Ordered by their latest message, the newest last.
    agents: Vec<Connected>,
    trial: Option<Trial>,
    /// Further Riggies called while an unnamed trial is still showing on the first.
    shown_during_trial: BTreeSet<AgentProgram>,
    named_trials: BTreeMap<AgentProgram, Trial>,
    /// Riggies called by name whose agents have not connected yet.
    called: BTreeSet<AgentProgram>,
    messages: u64,
    /// The latest message of each agent by name, the newest last, also if the agent has left.
    last: Vec<Last>,
}

/// What an agent has said last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Last {
    pub session: AgentSession,
    pub language: Language,
}

struct Connected {
    message: u64,
    session: AgentSession,
    ancestors: Vec<u32>,
    /// Another of its servers has started the session, since the agent has not spoken yet.
    only_browses: bool,
    /// When the agent told its state.
    said: Instant,
    /// Since when the user can see its latest message; none if no view was open since it came.
    seen: Option<Instant>,
    /// The user knows its latest message. The agent itself still works or waits, or has finished.
    known: bool,
    /// What it does for another agent, since its latest message.
    note: Option<Note>,
}

impl Connected {
    /// An agent whose latest message comes now.
    fn new(session: AgentSession, said: Instant, message: u64) -> Self {
        Self {
            message,
            session,
            ancestors: Vec::new(),
            only_browses: false,
            said,
            seen: None,
            known: false,
            note: None,
        }
    }

    fn present(&self) -> Present {
        Present {
            message: self.message,
            session: self.session.clone(),
            preview: false,
            note: self.note.clone(),
            known: self.known,
        }
    }

    /// Whether it has finished or waits for the user, so that there is nothing more to see once they know.
    fn has_stopped(&self) -> bool {
        match self.session.state {
            AgentState::Question | AgentState::Plan | AgentState::Done => true,
            AgentState::Working | AgentState::Waiting => false,
        }
    }

    fn is_at_work(&self) -> bool {
        !self.has_stopped() && self.said.elapsed() < AT_WORK
    }

    /// Whether Riggy shows others rather than this one.
    fn rests(&self) -> bool {
        self.known && self.has_stopped()
    }

    fn was_shown_long_enough(&self) -> bool {
        let shown = self.seen.map(|since| since.elapsed());
        self.has_stopped() && shown.is_some_and(|shown| shown >= SHOWN)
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
    /// As if an agent had said so.
    State(Connected),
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
        self.named_trials
            .remove(&AgentProgram::for_name(&agent.name));
        self.take_over(
            agent,
            message.state,
            Instant::now(),
            (&message.text, message.language),
            false,
        );
    }

    /// An agent shows the user a page, through a server of its own. Returns the agent it belongs to: the one that was started by the same program, or else a new one.
    pub fn showed(&mut self, browser: &Caller, page: &Page) -> AgentId {
        let agent = self.agent_of(browser);
        let agent = agent.map(|known| (known.session.state, known.said, known.only_browses));
        let now = Instant::now();
        let (state, said, only_browses) = agent.unwrap_or((AgentState::Working, now, true));
        let agent = self.owner(browser);
        let (state, said) = if page.reason.needs_user() {
            (AgentState::Question, now)
        } else {
            (state, said)
        };
        self.named_trials
            .remove(&AgentProgram::for_name(&agent.name));
        self.take_over(
            &agent,
            state,
            said,
            (&page.text, page.language),
            only_browses,
        );
        agent.id
    }

    /// An agent does something for another one, as a server of its own tells. It has not said this itself, so its latest message stays as it is.
    pub fn helped(&mut self, employee: &Caller, state: AgentState, text: &str) {
        let id = self.owner(employee).id;
        let mut agents = self.agents.iter();
        let mut agent = match agents.position(|known| known.session.id == id) {
            Some(place) => self.agents.remove(place),
            None => {
                let last = self.last.clone();
                let silent = ("", Language::English);
                self.take_over(employee, state, Instant::now(), silent, true);
                self.last = last;
                self.agents.pop().expect("it has just been taken over")
            }
        };
        self.messages += 1;
        agent.note = Some(Note {
            number: self.messages,
            text: text.into(),
        });
        agent.session.state = state;
        agent.said = Instant::now();
        self.trial = None;
        self.shown_during_trial.clear();
        self.agents.push(agent);
    }

    /// The agent that this server belongs to, or the server itself if the agent has no session yet.
    fn owner(&self, server: &Caller) -> Caller {
        self.agent_of(server).map_or_else(
            || server.clone(),
            |known| Caller {
                id: known.session.id,
                name: known.session.name.clone(),
                ancestors: known.ancestors.clone(),
            },
        )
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
        (text, language): (&str, Language),
        only_browses: bool,
    ) {
        self.agents.retain(|known| known.session.id != agent.id);
        self.trial = None;
        self.shown_during_trial.clear();
        let program = AgentProgram::for_name(&agent.name);
        self.called.remove(&program);
        let session = AgentSession {
            id: agent.id,
            name: agent.name.clone(),
            state,
            text: text.into(),
        };
        self.last.retain(|last| last.session.name != session.name);
        self.last.push(Last {
            session: session.clone(),
            language,
        });
        self.messages += 1;
        self.agents.push(Connected {
            ancestors: agent.ancestors.clone(),
            only_browses,
            ..Connected::new(session, said, self.messages)
        });
    }

    /// The latest message of the agents with this Riggy, or of all.
    pub fn last(&self, program: Option<AgentProgram>) -> Option<&Last> {
        let is_meant = |last: &&Last| {
            program.is_none_or(|program| AgentProgram::for_name(&last.session.name) == program)
        };
        self.last.iter().rev().find(is_meant)
    }

    /// Shows [`Sessions::last`] as if it were new, and returns it; none if no such agent has said anything yet. When the agent said it does not change.
    pub fn repeat(&mut self, program: Option<AgentProgram>) -> Option<Last> {
        let last = self.last(program)?.clone();
        self.messages += 1;
        let mut agents = self.agents.iter();
        let connected = agents.position(|known| known.session.id == last.session.id);
        self.shown_during_trial.clear();
        self.trial = match connected {
            Some(place) => {
                let agent = self.agents.remove(place);
                self.agents.push(Connected {
                    message: self.messages,
                    seen: None,
                    known: false,
                    ..agent
                });
                None
            }
            None => {
                let again = Connected::new(last.session.clone(), Instant::now(), self.messages);
                Some(Trial::State(again))
            }
        };
        Some(last)
    }

    /// Lets the agents rest whose latest message has been shown long enough.
    pub fn let_rest(&mut self) {
        for agent in self.all() {
            agent.known |= agent.was_shown_long_enough();
        }
    }

    /// From now on the user can see all messages that there are.
    pub fn see(&mut self, readable: impl Fn(&AgentSession) -> bool) {
        for agent in self.all().filter(|agent| readable(&agent.session)) {
            agent.seen.get_or_insert_with(Instant::now);
        }
    }

    /// The user has closed the bubble with this text.
    pub fn dismiss(&mut self, text: &Spoken) {
        for agent in self.all() {
            let session = &agent.session;
            agent.known |= Some(session.id) == text.agent && session.text == text.text;
        }
    }

    /// Riggy appears at another place, where it does not show again what the user has seen already.
    pub fn appear(&mut self, readable: impl Fn(&AgentSession) -> bool) {
        for agent in self.all().filter(|agent| readable(&agent.session)) {
            agent.known |= agent.seen.is_some();
        }
        self.see(readable);
    }

    pub fn is_at_work(&self, id: AgentId) -> bool {
        let mut agents = self.agents.iter();
        agents.any(|agent| agent.session.id == id && agent.is_at_work())
    }

    /// Whether no agent works any more, and none has said anything for this long.
    pub fn are_quiet(&self, silence: Duration) -> bool {
        let mut agents = self.agents.iter();
        agents.all(|agent| !agent.is_at_work() && agent.said.elapsed() >= silence)
    }

    /// The agents, and what the user tries out.
    fn all(&mut self) -> impl Iterator<Item = &mut Connected> {
        self.agents.iter_mut().chain(
            self.trial
                .iter_mut()
                .chain(self.named_trials.values_mut())
                .filter_map(|trial| match trial {
                    Trial::State(tried) => Some(tried),
                    Trial::Idle => None,
                }),
        )
    }

    pub fn left(&mut self, id: AgentId) {
        self.agents.retain(|known| known.session.id != id);
        let agents = &self.agents;
        self.named_trials.retain(|program, _| {
            self.called.contains(program)
                || program.is_first()
                || agents
                    .iter()
                    .any(|agent| AgentProgram::named(&agent.session.name) == Some(*program))
        });
    }

    /// Riggies that exist, even if they sleep or are hidden.
    pub fn existing(&self) -> Vec<AgentProgram> {
        AgentProgram::ALL
            .into_iter()
            .filter(|&program| {
                program.is_first() || self.called.contains(&program) || self.has_session(program)
            })
            .collect()
    }

    fn has_session(&self, program: AgentProgram) -> bool {
        self.agents
            .iter()
            .any(|agent| AgentProgram::named(&agent.session.name) == Some(program))
    }

    pub fn call(&mut self, program: AgentProgram) {
        if program.is_first() {
            return;
        }
        if self.trial.is_some() {
            self.shown_during_trial.insert(program);
        }
        if !self.has_session(program) {
            self.called.insert(program);
        }
    }

    /// An unnamed trial shows the first Riggy and any further ones explicitly called since.
    pub fn displays(&self, program: AgentProgram) -> bool {
        program.is_first() || self.trial.is_none() || self.shown_during_trial.contains(&program)
    }

    pub fn put_away(&mut self, program: AgentProgram) {
        if self.called.remove(&program) {
            self.named_trials.remove(&program);
        }
    }

    pub fn put_away_calls(&mut self) {
        for called in std::mem::take(&mut self.called) {
            self.named_trials.remove(&called);
        }
    }

    /// Shows a state, or idleness, that comes from no agent.
    pub fn try_out(&mut self, state: Option<AgentState>) {
        self.shown_during_trial.clear();
        self.trial = Some(self.trial("riggy show", state));
    }

    pub fn try_as(&mut self, program: AgentProgram, state: Option<AgentState>) {
        if program.is_first() {
            self.trial = None;
            self.shown_during_trial.clear();
        }
        let trial = self.trial(program.name(), state);
        self.named_trials.insert(program, trial);
    }

    fn trial(&mut self, name: &str, state: Option<AgentState>) -> Trial {
        self.messages += 1;
        state.map_or(Trial::Idle, |state| {
            let session = AgentSession {
                id: AgentId::NOBODY,
                name: name.into(),
                state,
                text: String::new(),
            };
            Trial::State(Connected::new(session, Instant::now(), self.messages))
        })
    }

    /// The connected sessions on their monitors, including their latest text while they rest.
    pub fn contents(&self) -> Vec<Content> {
        let connected: Vec<_> = self.connected_programs().map(Connected::present).collect();
        let [first, _, _] = room_places(&connected);
        let preview = match &self.trial {
            Some(Trial::State(tried)) if tried.session.id != AgentId::NOBODY => {
                Some(&tried.session)
            }
            _ => None,
        };
        let content = |present: &Present| {
            let mut session = present.session.clone();
            if let Some(note) = &present.note {
                session.text.clone_from(&note.text);
            }
            Content::Session(session)
        };
        let home = match preview {
            Some(session) => Some(Content::Session(session.clone())),
            None => first.map(content),
        };
        std::iter::once(home.unwrap_or(Content::Nobody))
            .chain(
                self.existing()
                    .into_iter()
                    .filter(|program| !program.is_first())
                    .map(|program| {
                        connected
                            .iter()
                            .find(|present| {
                                AgentProgram::named(&present.session.name) == Some(program)
                            })
                            .map_or(Content::Nobody, content)
                    }),
            )
            .collect()
    }

    /// Newest first, giving priority to sessions that have not come to rest.
    fn priority(&self) -> impl Iterator<Item = &Connected> {
        let newest = self.agents.iter().rev();
        newest
            .clone()
            .filter(|agent| !agent.rests())
            .chain(newest.filter(|agent| agent.rests()))
    }

    /// One state and bubble per program. An idle figure needs no entry.
    pub fn programs(&self) -> Vec<Present> {
        let unnamed = self.trial.is_some();
        let wanted =
            |program: AgentProgram| self.displays(program) && !(unnamed && program.is_first());
        let preview = unnamed.then(|| self.present()).flatten();
        let active = self
            .connected_programs()
            .filter(|agent| {
                let program = AgentProgram::for_name(&agent.session.name);
                wanted(program) && !self.named_trials.contains_key(&program)
            })
            .map(Connected::present);
        let tried = self.named_trials.iter().filter_map(|(&program, trial)| {
            if let Trial::State(tried) = trial
                && wanted(program)
            {
                return Some(tried.present());
            }
            None
        });
        preview.into_iter().chain(active).chain(tried).collect()
    }

    /// What each connected program is doing, even while the user is trying a state.
    pub fn connected_sessions(&self) -> impl Iterator<Item = &AgentSession> {
        self.connected_programs().map(|agent| &agent.session)
    }

    fn connected_programs(&self) -> impl Iterator<Item = &Connected> {
        let mut names = std::collections::HashSet::new();
        self.priority().filter(move |agent| {
            let name = &agent.session.name;
            let name = match AgentProgram::named(name) {
                Some(program) => program.name(),
                None => name.as_str(),
            };
            names.insert(name)
        })
    }

    /// The shared avatar during a preview, or the most relevant session overall.
    pub fn present(&self) -> Option<Present> {
        match &self.trial {
            Some(Trial::Idle) => None,
            Some(Trial::State(known)) => Some(Present {
                preview: true,
                ..known.present()
            }),
            None => self.priority().next().map(Connected::present),
        }
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::PageReason;

    use super::*;

    impl Sessions {
        /// The session Riggy itself shows; none while it is idle.
        fn shown(&self) -> Option<AgentSession> {
            let active = self.present().filter(|present| !present.known);
            active.map(|present| present.session)
        }
    }

    fn message(state: AgentState) -> Message {
        Message {
            text: format!("I am at {state}"),
            language: Language::English,
            state,
            user: None,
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
        assert_eq!(sessions.agents.len(), 2);
        // The agent stays when its server goes.
        sessions.left(browser.id);
        assert_eq!(sessions.agents.len(), 2);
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
        assert_eq!(sessions.agents.len(), 2);
        assert_eq!(sessions.last_said(&self::browser(4, "Zed", &[101])), None);
        sessions.spoke(&agent(3, "Claude Code"), &message(AgentState::Working));
        assert_eq!(sessions.shown().unwrap().id, AgentId(3));
        assert_eq!(sessions.agents.len(), 2);
    }

    #[test]
    fn an_employee_is_shown_at_its_task() {
        let mut sessions = Sessions::default();
        sessions.spoke(&agent(1, "Claude Code"), &message(AgentState::Working));
        // It has not spoken yet, and then it does through another server.
        let server = browser(2, "OpenCode", &[103]);
        sessions.helped(&server, AgentState::Working, "Task 1");
        let note = |sessions: &Sessions| sessions.present().unwrap().note.map(|note| note.text);
        assert_eq!(note(&sessions).unwrap(), "Task 1");
        assert_eq!(sessions.shown().unwrap().text, "");
        assert_eq!(sessions.programs().len(), 2);
        sessions.spoke(&agent(3, "OpenCode"), &message(AgentState::Waiting));
        assert_eq!(sessions.agents.len(), 2);
        assert_eq!(note(&sessions), None);
        let said = sessions.present().unwrap();
        let server = browser(2, "OpenCode", &[103]);
        sessions.helped(&server, AgentState::Working, "Task 2");
        // What it has said stays there.
        let shown = sessions.present().unwrap();
        assert_eq!(shown.message, said.message);
        assert_eq!(shown.session.text, said.session.text);
        assert_eq!(shown.session.state, AgentState::Working);
        assert_eq!(note(&sessions).unwrap(), "Task 2");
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
    fn programs_keep_their_own_state_and_bubble() {
        let mut sessions = Sessions::default();
        let claude = agent(1, "Claude Code");
        let codex = agent(2, "Codex");
        sessions.spoke(&claude, &message(AgentState::Working));
        let first = sessions.present().unwrap();
        sessions.spoke(&codex, &message(AgentState::Working));
        let second = sessions.present().unwrap();
        assert_eq!(sessions.programs(), [second.clone(), first.clone()]);
        sessions.dismiss(&Spoken {
            agent: Some(claude.id),
            text: first.session.text.clone(),
        });
        let known = Present {
            known: true,
            ..first
        };
        assert_eq!(sessions.programs(), [second.clone(), known.clone()]);
        // Repeating even identical words renews only that program's bubble.
        sessions.repeat(None).unwrap();
        let repeated = sessions.present().unwrap();
        assert_ne!(second.message, repeated.message);
        assert_eq!(sessions.programs(), [repeated.clone(), known.clone()]);
        sessions.spoke(&agent(3, "Codex"), &message(AgentState::Plan));
        assert_eq!(
            sessions.programs(),
            [sessions.present().unwrap(), known.clone()]
        );
        sessions.left(AgentId(3));
        assert_eq!(sessions.programs(), [repeated.clone(), known]);
        sessions.left(claude.id);
        assert_eq!(sessions.programs(), [repeated]);
        sessions.left(codex.id);
        assert!(sessions.programs().is_empty());
    }

    #[test]
    fn the_room_places_and_monitors_follow_program_order() {
        let mut sessions = Sessions::default();
        let names = |sessions: &Sessions| -> Vec<String> {
            let contents = sessions.contents().into_iter();
            contents
                .map(|content| match content {
                    Content::Nobody => "nobody".into(),
                    Content::Session(session) => session.name,
                })
                .collect()
        };
        assert_eq!(names(&sessions), ["nobody"]);
        let open_code = agent(1, "OpenCode");
        let claude = agent(2, "Claude Code");
        let codex = agent(3, "Codex");
        for agent in [&open_code, &claude, &codex, &open_code] {
            sessions.spoke(agent, &message(AgentState::Working));
        }
        assert_eq!(names(&sessions), ["Claude Code", "Codex", "OpenCode"]);
        let programs = sessions.programs();
        let [first, second, console] = room_places(&programs);
        assert_eq!(first.unwrap().session.id, claude.id);
        assert_eq!(second.unwrap().session.id, codex.id);
        assert_eq!(console.unwrap().session.id, open_code.id);
        sessions.left(claude.id);
        assert_eq!(names(&sessions), ["nobody", "Codex", "OpenCode"]);
        sessions.left(codex.id);
        assert_eq!(names(&sessions), ["nobody", "OpenCode"]);
        let programs = sessions.programs();
        let [first, second, console] = room_places(&programs);
        assert!(first.is_none() && console.is_none());
        assert_eq!(second.unwrap().session.id, open_code.id);
        sessions.left(open_code.id);
        assert_eq!(names(&sessions), ["nobody"]);
        sessions.spoke(&claude, &message(AgentState::Working));
        sessions.try_out(None);
        assert_eq!(names(&sessions), ["Claude Code"]);
    }

    #[test]
    fn what_needs_the_user_is_shown_for_a_while() {
        let (claude, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let mut sessions = Sessions::default();
        /// As if this time had passed since the last message.
        fn wait(sessions: &mut Sessions, time: Duration) {
            let known = sessions.agents.last_mut().unwrap();
            known.seen = Instant::now().checked_sub(time);
            sessions.let_rest();
        }
        for (state, passes) in [
            (AgentState::Working, false),
            (AgentState::Waiting, false),
            (AgentState::Plan, true),
            (AgentState::Question, true),
            (AgentState::Done, true),
        ] {
            sessions.spoke(&claude, &message(state));
            wait(&mut sessions, SHOWN / 2);
            assert_eq!(sessions.shown().unwrap().state, state);
            wait(&mut sessions, SHOWN);
            let present = sessions.present().unwrap();
            assert_eq!((present.session.state, present.known), (state, passes));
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
        assert_eq!(sessions.agents.len(), 2);
        sessions.spoke(&claude, &message(AgentState::Working));
        assert_eq!(sessions.shown().unwrap().name, "Claude Code");
    }

    #[test]
    fn what_was_seen_is_not_shown_again_at_another_place() {
        let mut sessions = Sessions::default();
        let known = |sessions: &Sessions| sessions.present().unwrap().known;
        for state in AgentState::ALL {
            // It came while Riggy was hidden, however long ago.
            sessions.spoke(&agent(1, "Codex"), &message(state));
            sessions.let_rest();
            assert!(!known(&sessions));
            sessions.appear(|_| true);
            assert!(!known(&sessions));
            sessions.appear(|_| true);
            assert!(known(&sessions));
        }
        // An agent that still works stays in view, also with a message that is known.
        sessions.spoke(&agent(2, "Zed"), &message(AgentState::Question));
        sessions.spoke(&agent(1, "Codex"), &message(AgentState::Waiting));
        sessions.see(|_| true);
        sessions.appear(|_| true);
        assert_eq!(sessions.present().unwrap().session.name, "Codex");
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

    #[test]
    fn the_last_message_can_be_repeated_even_if_its_agent_has_left() {
        let mut sessions = Sessions::default();
        assert_eq!(sessions.repeat(None), None);
        sessions.spoke(&agent(1, "Zed"), &message(AgentState::Working));
        sessions.spoke(&agent(2, "Codex"), &message(AgentState::Question));
        let said = sessions.agents[1].said;
        // The user has seen it, so Riggy shows the other agent, and then something they try out.
        for _ in 0..2 {
            sessions.see(|_| true);
            sessions.appear(|_| true);
        }
        assert_eq!(sessions.present().unwrap().session.name, "Zed");
        sessions.try_out(Some(AgentState::Plan));
        let last = sessions.repeat(None).unwrap();
        assert_eq!(last.session.text, "I am at question");
        assert_eq!(sessions.shown(), Some(last.session.clone()));
        assert_eq!(sessions.agents[1].said, said);
        sessions.left(AgentId(2));
        assert_eq!(sessions.present().unwrap().session.name, "Zed");
        assert_eq!(sessions.repeat(None), Some(last.clone()));
        assert_eq!(sessions.shown(), Some(last.session));
        assert!(sessions.programs()[0].preview);
        assert_eq!(sessions.agents.len(), 1);
    }

    #[test]
    fn each_riggy_can_repeat_its_own_agent() {
        let mut sessions = Sessions::default();
        sessions.spoke(&agent(1, "Zed"), &message(AgentState::Working));
        sessions.spoke(&agent(2, "Codex"), &message(AgentState::Question));
        sessions.spoke(&agent(2, "Codex"), &message(AgentState::Done));
        let mut text = |program| Some(sessions.repeat(program)?.session.text);
        assert_eq!(text(Some(AgentProgram::OpenCode)), None);
        // The first Riggy speaks for every agent without one of its own.
        let first = text(Some(AgentProgram::ClaudeCode));
        assert_eq!(first.as_deref(), Some("I am at working"));
        let codex = text(Some(AgentProgram::Codex));
        assert_eq!(codex.as_deref(), Some("I am at done"));
        assert_eq!(text(None), codex);
    }

    #[test]
    fn an_agent_that_falls_silent_does_not_work_for_ever() {
        let mut sessions = Sessions::default();
        assert!(sessions.are_quiet(SHOWN));
        sessions.spoke(&agent(1, "Codex"), &message(AgentState::Done));
        assert!(sessions.are_quiet(Duration::ZERO) && !sessions.are_quiet(SHOWN));
        sessions.spoke(&agent(2, "Zed"), &message(AgentState::Waiting));
        assert!(sessions.is_at_work(AgentId(2)) && !sessions.is_at_work(AgentId(1)));
        assert!(!sessions.are_quiet(Duration::ZERO));
        let Some(long_ago) = Instant::now().checked_sub(AT_WORK) else {
            return;
        };
        sessions.agents[1].said = long_ago;
        assert!(sessions.are_quiet(Duration::ZERO));
    }
}
