//! The connected agents. Each program shows its latest session that does not rest.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use riggy_domain::agent::{
    AgentId, AgentSession, AgentState, Caller, Message, Note, Page, Present, Said,
};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::greeting::Greeting;
use riggy_domain::language::Language;
use riggy_domain::settings::AgentSettings;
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
    /// Riggies called while an unnamed trial still shows on that of the host.
    shown_during_trial: BTreeSet<AgentProgram>,
    named_trials: BTreeMap<AgentProgram, Trial>,
    /// Riggies called by name whose agents have not connected yet.
    called: BTreeSet<AgentProgram>,
    /// The one that came only so that somebody is there.
    stands_in: Option<AgentProgram>,
    /// Those that greet the user in the setup. Meanwhile nobody else is seen.
    greeting: BTreeMap<AgentProgram, Connected>,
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
        self.end_trial();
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
        self.end_trial();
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
        let mean = |last: &&Last| {
            program.is_none_or(|program| AgentProgram::for_name(&last.session.name) == program)
        };
        self.last.iter().rev().find(mean)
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

    /// When the view starts again, it skips the bubbles the user has already seen.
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
        let mut trials = std::mem::take(&mut self.named_trials);
        trials.retain(|program, _| self.called.contains(program) || self.has_session(*program));
        self.named_trials = trials;
    }

    /// Riggies that exist, even if they sleep or are hidden. None is there without an agent, a call or something the user tries out.
    pub fn existing(&self) -> Vec<AgentProgram> {
        AgentProgram::ALL
            .into_iter()
            .filter(|&program| {
                self.called.contains(&program)
                    || self.greeting.contains_key(&program)
                    || self.has_session(program)
                    || (program.is_host() && self.trial.is_some())
            })
            .collect()
    }

    fn has_session(&self, program: AgentProgram) -> bool {
        self.agents
            .iter()
            .any(|agent| AgentProgram::for_name(&agent.session.name) == program)
    }

    /// If no Riggy is there, one of those that the user works with comes without its agent, and stays until an agent speaks. Returns which one has come.
    pub fn stand_in(&mut self, agents: &AgentSettings) -> Option<AgentProgram> {
        if !self.existing().is_empty() {
            return None;
        }
        let first = agents.used.first().copied();
        let program = first.unwrap_or(AgentProgram::HOST);
        if program.is_host() {
            self.try_out(None);
        } else {
            self.call(program);
        }
        self.stands_in = Some(program);
        Some(program)
    }

    /// Lets another one stand in if the user does not work with the present one any more. Returns who has left and who has come.
    pub fn relieve(&mut self, agents: &AgentSettings) -> Option<(AgentProgram, AgentProgram)> {
        let before = self.stands_in?;
        if agents.used.is_empty() || agents.used.contains(&before) {
            return None;
        }
        self.end_trial();
        Some((before, self.stand_in(agents)?))
    }

    /// The user means just this one, so it is no mere stand-in any more.
    fn mean(&mut self, program: AgentProgram) {
        self.stands_in.take_if(|other| *other == program);
    }

    /// An agent is there now, so nobody has to stand in or show a trial.
    fn end_trial(&mut self) {
        self.trial = None;
        self.shown_during_trial.clear();
        if let Some(program) = self.stands_in.take() {
            self.called.remove(&program);
        }
    }

    pub fn call(&mut self, program: AgentProgram) {
        self.mean(program);
        if self.trial.is_some() && !program.is_host() {
            self.shown_during_trial.insert(program);
        }
        if !self.has_session(program) {
            self.called.insert(program);
        }
    }

    /// Lets these Riggies say this to the user; none to end it.
    pub fn greet(&mut self, programs: &[AgentProgram], greeting: Greeting) {
        self.greeting.clear();
        for &program in programs {
            self.messages += 1;
            let session = AgentSession {
                id: AgentId::NOBODY,
                name: program.name().into(),
                state: greeting.state(),
                text: greeting.text(program).into(),
            };
            let greets = Connected::new(session, Instant::now(), self.messages);
            self.greeting.insert(program, greets);
        }
    }

    /// Those that greet the user now.
    pub fn greeting(&self) -> Vec<AgentProgram> {
        self.greeting.keys().copied().collect()
    }

    /// An unnamed trial shows the Riggy of the host and those called since.
    pub fn displays(&self, program: AgentProgram) -> bool {
        program.is_host() || self.trial.is_none() || self.shown_during_trial.contains(&program)
    }

    pub fn put_away(&mut self, program: AgentProgram) {
        self.mean(program);
        if self.called.remove(&program) {
            self.named_trials.remove(&program);
        }
        if program.is_host() {
            self.trial = None;
        }
    }

    pub fn put_away_calls(&mut self) {
        self.trial = None;
        self.stands_in = None;
        for called in std::mem::take(&mut self.called) {
            self.named_trials.remove(&called);
        }
    }

    /// Shows a state, or idleness, that comes from no agent.
    pub fn try_out(&mut self, state: Option<AgentState>) {
        self.shown_during_trial.clear();
        self.stands_in = None;
        self.trial = Some(self.trial("riggy show", state));
    }

    pub fn try_as(&mut self, program: AgentProgram, state: Option<AgentState>) {
        self.mean(program);
        if program.is_host() {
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
        if !self.greeting.is_empty() {
            return self.greeting.values().map(Connected::present).collect();
        }
        let unnamed = self.trial.is_some();
        let wanted =
            |program: AgentProgram| self.displays(program) && !(unnamed && program.is_host());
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
mod tests;
