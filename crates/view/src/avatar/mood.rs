//! What Riggy is at while its agent does something. An agent that waits lets Riggy wait too, until it gets bored.

use fastrand::Rng;
use riggy_domain::agent::{AgentState, Present};

/// How long Riggy shows the clock when its agent starts to wait, and how long it is idle after that, in seconds, at least and at most. Then it plays.
const WAITS: (f32, f32) = (20.0, 30.0);
const IDLES: (f32, f32) = (15.0, 30.0);

/// What the user sees Riggy do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Act {
    #[default]
    Idle,
    /// It does or shows the same as its agent.
    Shows(AgentState),
    /// It passes the time with games.
    Plays,
}

impl Act {
    /// Whether there is more to see than the usual floating.
    pub fn is_lively(self) -> bool {
        !matches!(self, Self::Idle | Self::Shows(AgentState::Done))
    }
}

#[derive(Default)]
pub struct Mood {
    present: Option<(AgentState, bool)>,
    /// Seconds for which Riggy still shows the clock, and for which it is idle after that.
    waits: f32,
    idles: f32,
}

impl Mood {
    pub fn of(present: Option<&Present>, rng: &mut Rng) -> Self {
        let mut between = |(least, most): (f32, f32)| least + (most - least) * rng.f32();
        Self {
            present: present.map(|present| (present.session.state, present.known)),
            waits: if present.is_some_and(|present| present.known) {
                0.0
            } else {
                between(WAITS)
            },
            idles: between(IDLES),
        }
    }

    /// Lets time pass in which Riggy does not speak.
    pub fn go_on(&mut self, delta: f32) {
        if self.waits > 0.0 {
            self.waits -= delta;
        } else if self.idles > 0.0 {
            self.idles -= delta;
        }
    }

    pub fn act(&self) -> Act {
        match self.present {
            None => Act::Idle,
            Some((AgentState::Question | AgentState::Plan | AgentState::Done, true)) => Act::Idle,
            Some((AgentState::Waiting, _)) if self.waits <= 0.0 => {
                if self.idles > 0.0 {
                    Act::Idle
                } else {
                    Act::Plays
                }
            }
            Some((state, _)) => Act::Shows(state),
        }
    }

    /// The state that a small sign in the corner still tells while Riggy does something else.
    pub fn hint(&self) -> Option<AgentState> {
        let (state, _) = self.present?;
        (self.act() != Act::Shows(state)).then_some(state)
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::{AgentId, AgentSession};

    use super::*;

    fn mood(state: AgentState, known: bool) -> Mood {
        let session = AgentSession {
            id: AgentId(1),
            name: "Codex".into(),
            state,
            text: String::new(),
        };
        Mood::of(
            Some(&Present {
                message: 1,
                session,
                preview: false,
                note: None,
                known,
            }),
            &mut Rng::with_seed(1),
        )
    }

    #[test]
    fn who_waits_gets_bored() {
        let mut mood = mood(AgentState::Waiting, false);
        let mut lasted = |act: Act, hint: Option<AgentState>| {
            let mut seconds = 0;
            while (mood.act(), mood.hint()) == (act, hint) && seconds < 100 {
                mood.go_on(1.0);
                seconds += 1;
            }
            seconds
        };
        let waiting = Some(AgentState::Waiting);
        let clock = lasted(Act::Shows(AgentState::Waiting), None);
        assert!((20..=31).contains(&clock), "{clock}");
        let idle = lasted(Act::Idle, waiting);
        assert!((15..=31).contains(&idle), "{idle}");
        assert_eq!(lasted(Act::Plays, waiting), 100);
    }

    #[test]
    fn a_known_message_does_not_end_what_goes_on() {
        let working = mood(AgentState::Working, true);
        assert_eq!(working.act(), Act::Shows(AgentState::Working));
        let mut waiting = mood(AgentState::Waiting, true);
        assert_eq!(waiting.act(), Act::Idle);
        waiting.go_on(31.0);
        assert_eq!(waiting.act(), Act::Plays);
    }

    #[test]
    fn a_known_question_is_only_hinted_at() {
        for state in [AgentState::Question, AgentState::Plan, AgentState::Done] {
            let new = mood(state, false);
            assert_eq!((new.act(), new.hint()), (Act::Shows(state), None));
            let old = mood(state, true);
            assert_eq!((old.act(), old.hint()), (Act::Idle, Some(state)));
        }
        assert_eq!(Mood::default().hint(), None);
    }
}
