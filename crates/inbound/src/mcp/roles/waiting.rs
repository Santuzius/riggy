//! How agents wait for each other without using up tokens, as far as their programs allow it.

use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::agent_programs::{AgentProgram, Waits};
use riggy_domain::messages::quoted;
use riggy_domain::ports::AgentEvents;
use riggy_domain::roles::Role;
use riggy_services::employees::{Employees, Released};

use super::Delegating;
use super::employee::STOPS;
use super::employer::told;

const CALLING: &str = include_str!("waiting_with_calls.md");
const IN_BACKGROUND: &str = include_str!("waiting_in_background.md");
const ON_THE_LINE: &str = include_str!("waiting_in_turn.md");
/// How long a call waits. Shorter than agents wait for a call, and than [`crate::mcp::calls`] does.
pub(super) const PATIENCE: Duration = Duration::from_secs(45);

/// How an agent waits for others. Its model should not have to ask again and again, since it reads the whole conversation anew each time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Waiting {
    /// `riggy wait` runs in the background and the agent ends its turn: the end of the command wakes it. The text says how the command may run for as long as possible.
    InBackground(&'static str),
    /// The agent stays in its turn until `riggy wait` has ended, since nothing would wake it.
    OnTheLine,
    /// The agent ends its turn, and a command of Riggy holds the end until there is something. Costs nothing.
    AtTheEnd,
    /// Only with calls, which have to be short.
    WithCalls,
}

impl Waiting {
    /// The best way for the agent with this name.
    fn of(agent: &str) -> Self {
        match AgentProgram::named(agent).map(AgentProgram::waits) {
            Some(Waits::InBackground(how)) => Self::InBackground(how),
            Some(Waits::InTurn) => Self::OnTheLine,
            None => Self::WithCalls,
        }
    }

    /// How long an employee may be without a task before it is told to stop, by what waiting costs.
    pub(super) fn idle(self) -> Duration {
        match self {
            Self::InBackground(_) | Self::AtTheEnd => Duration::MAX,
            Self::OnTheLine => Duration::from_secs(60 * 60),
            Self::WithCalls => Duration::from_secs(10 * 60),
        }
    }

    /// What an employer is told about it at first.
    pub(super) fn explained(self) -> &'static str {
        match self {
            Self::InBackground(_) => IN_BACKGROUND,
            Self::OnTheLine => ON_THE_LINE,
            Self::AtTheEnd | Self::WithCalls => CALLING,
        }
    }
}

/// How long an employee with a task may be silent before `riggy wait` tells its employer.
pub(super) const SILENT: Duration = Duration::from_secs(20 * 60);

impl<'a> Delegating<'a> {
    pub(super) fn waiting(&self) -> Waiting {
        if self.servers.delegating.is_empty() {
            return Waiting::WithCalls;
        }
        let way = Waiting::of(&self.agent.caller().name);
        let is_employee = self.role() == Some(Role::Employee);
        match way {
            // Its model would be asked every minute, though it is told to wait longer, and read everything each time.
            Waiting::OnTheLine if is_employee => {
                let is_known = self.thread.lock().unwrap().is_some();
                if is_known && (self.wakes_codex)() {
                    Waiting::AtTheEnd
                } else {
                    Waiting::WithCalls
                }
            }
            way => way,
        }
    }

    /// What the agent has to do so that it learns when `riggy wait for` with these words ends; none if it waits with calls.
    pub(super) fn way_to_wait(&self, words: &str) -> Option<String> {
        let program = quoted(self.servers.delegating.first()?);
        let command = format!("`{program} wait for {words}`");
        match self.waiting() {
            Waiting::InBackground(how) => Some(format!(
                "run {command} in the background now, {how}; one at a time is enough. You go on by yourself when it ends"
            )),
            Waiting::OnTheLine => Some(format!(
                "run {command} now and stay in this turn until it ends, with as few calls as possible: let each look at it wait as long as it can (`yield_time_ms` 300000)"
            )),
            Waiting::AtTheEnd | Waiting::WithCalls => None,
        }
    }

    /// How long a call of this agent waits. Who goes on in the background only looks.
    pub(super) fn patience(&self) -> Duration {
        match self.waiting() {
            Waiting::InBackground(_) | Waiting::AtTheEnd => Duration::ZERO,
            Waiting::OnTheLine | Waiting::WithCalls => self.patience,
        }
    }
}

/// Waits until the employer with this name has to know something, and hands it over as a text. `hand_over` returns whether that has worked.
pub fn wait_for(employees: &Employees, employer: &str, hand_over: impl FnOnce(String) -> bool) {
    employees.wait_for(employer, SILENT, |news| hand_over(told(news)));
}

/// Waits until the employee with this name has to ask for its next task, and returns a text for it. Ends too as soon as nobody waits any more by `is_there`.
pub fn wait_for_tasks(
    employees: &Employees,
    employee: &str,
    is_there: impl Fn() -> bool,
) -> String {
    let patience = |program: &str| Waiting::of(program).idle();
    if employees.wait_for_tasks(employee, patience, is_there) {
        "Call `wait_for_task` now, without `report`: it has a task for you or says what to do."
            .into()
    } else {
        format!(
            "No employee called {employee} is registered. Call `wait_for_task` to register again."
        )
    }
}

/// Holds Codex at the end of a turn in this conversation, if it waits for tasks there. Returns why it has to go on; nothing if the turn may end.
pub fn hold(
    employees: &Employees,
    events: &dyn AgentEvents,
    thread: &str,
    is_there: impl Fn() -> bool,
) -> String {
    match employees.hold(thread, is_there) {
        Released::Task(sender) => format!(
            "{sender} has a task for you. Call `wait_for_task` now, without `report`, to get it, and do not call `speak` for that."
        ),
        Released::Stopped(caller) => {
            events.helps(&caller, AgentState::Done, STOPS.into());
            String::new()
        }
        Released::Free => String::new(),
    }
}
