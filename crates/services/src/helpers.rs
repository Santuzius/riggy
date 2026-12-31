//! Agents that work for other agents. The user starts them, each in a conversation of its own; they register here, wait for tasks and report.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentId, Caller};

#[derive(Default)]
pub struct Helpers {
    state: Mutex<State>,
    /// A task or a report has come, or somebody has left.
    changed: Condvar,
}

#[derive(Default)]
struct State {
    helpers: Vec<Helper>,
    /// For the agents that have sent the tasks, the oldest first.
    reports: Vec<(AgentId, Report)>,
    /// How many tasks there have been.
    tasks: u32,
}

struct Helper {
    id: AgentId,
    name: String,
    about: About,
    tasks: VecDeque<Task>,
    /// What it works on.
    open: Option<Task>,
    /// Since when it has nothing to do.
    idle: Instant,
    /// When it called last.
    heard: Instant,
    /// How many of its calls wait for a task now.
    waiting: usize,
}

/// What a helper says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub model: String,
    /// Where it works.
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub number: u32,
    from: AgentId,
    /// The name of the agent that sends it.
    pub sender: String,
    pub text: String,
}

/// What a helper gets when it asks for a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Task(Task),
    /// It has got this one already and not reported on it.
    Again(Task),
    /// None has come while it waited; for this long it has had nothing to do.
    Nothing(Duration),
    /// It is gone.
    Over,
}

/// What an agent learns about a task it has sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub task: u32,
    pub helper: String,
    pub kind: ReportKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    Done,
    /// It goes on with the task.
    Progress,
    /// It has left before it was done.
    Left,
}

/// A helper as other agents see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub name: String,
    pub about: About,
    /// The number of its present task.
    pub task: Option<u32>,
    /// How many tasks wait for it.
    pub queued: usize,
    /// Whether it asks for a task just now.
    pub waits: bool,
    /// How long ago it called last.
    pub silence: Duration,
}

impl State {
    fn helper(&mut self, id: AgentId) -> Option<&mut Helper> {
        self.helpers.iter_mut().find(|helper| helper.id == id)
    }

    /// The first free name for a helper of this program: "Codex", then "Codex 2".
    fn free_name(&self, program: &str) -> String {
        let is_free = |name: &String| self.helpers.iter().all(|helper| helper.name != *name);
        let numbered = (2..).map(|number| format!("{program} {number}"));
        let mut names = std::iter::once(program.to_owned()).chain(numbered);
        names.find(is_free).unwrap_or_default()
    }

    fn register(&mut self, caller: &Caller, about: About) {
        let now = Instant::now();
        if let Some(helper) = self.helper(caller.id) {
            helper.about = about;
            helper.heard = now;
            return;
        }
        let name = self.free_name(&caller.name);
        self.helpers.push(Helper {
            id: caller.id,
            name,
            about,
            tasks: VecDeque::new(),
            open: None,
            idle: now,
            heard: now,
            waiting: 0,
        });
    }

    fn tell(&mut self, helper: String, task: &Task, kind: ReportKind, text: String) {
        let report = Report {
            task: task.number,
            helper,
            kind,
            text,
        };
        self.reports.push((task.from, report));
    }
}

impl Helpers {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The agent works for others from now on. It reports on its present task, if there is a `report`, and waits at most this long for the next one.
    pub fn next(
        &self,
        caller: &Caller,
        about: About,
        report: Option<String>,
        patience: Duration,
    ) -> Next {
        let mut state = self.state();
        state.register(caller, about);
        if let Some(text) = report {
            self.finish(&mut state, caller.id, text);
        }
        let Some(helper) = state.helper(caller.id) else {
            return Next::Over;
        };
        if let Some(open) = &helper.open {
            return Next::Again(open.clone());
        }
        helper.waiting += 1;
        let has_news = |state: &mut State| {
            let helper = state.helper(caller.id);
            helper.is_none_or(|helper| helper.open.is_some() || !helper.tasks.is_empty())
        };
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, patience, |state| !has_news(state))
            .unwrap();
        let Some(helper) = state.helper(caller.id) else {
            return Next::Over;
        };
        helper.waiting -= 1;
        helper.heard = Instant::now();
        // Another call of the same agent may have got it.
        if let Some(open) = &helper.open {
            return Next::Again(open.clone());
        }
        match helper.tasks.pop_front() {
            Some(task) => {
                helper.open = Some(task.clone());
                Next::Task(task)
            }
            None => Next::Nothing(helper.idle.elapsed()),
        }
    }

    /// What the helper works on.
    pub fn task(&self, id: AgentId) -> Option<Task> {
        self.state().helper(id)?.open.clone()
    }

    fn finish(&self, state: &mut State, id: AgentId, text: String) {
        let Some(helper) = state.helper(id) else {
            return;
        };
        let name = helper.name.clone();
        if let Some(task) = helper.open.take() {
            helper.idle = Instant::now();
            state.tell(name, &task, ReportKind::Done, text);
            self.changed.notify_all();
        }
    }

    /// The helper tells how its present task goes. Returns the texts that have been sent to it since; an error if it has no task.
    pub fn progress(&self, id: AgentId, text: String) -> Result<usize, String> {
        let mut state = self.state();
        let helper = state.helper(id);
        let helper = helper.ok_or("You do not work for another agent yet")?;
        helper.heard = Instant::now();
        let task = helper.open.clone().ok_or("You have no task")?;
        let (name, queued) = (helper.name.clone(), helper.tasks.len());
        state.tell(name, &task, ReportKind::Progress, text);
        self.changed.notify_all();
        Ok(queued)
    }

    /// Hands a task to the helper with this name. Returns its number.
    pub fn send(&self, caller: &Caller, helper: &str, text: String) -> Result<u32, String> {
        let mut state = self.state();
        if state.helper(caller.id).is_some() {
            return Err("You work for another agent yourself, so you cannot send tasks".into());
        }
        let number = state.tasks + 1;
        let mut helpers = state.helpers.iter_mut();
        let Some(helper) = helpers.find(|known| known.name.eq_ignore_ascii_case(helper)) else {
            let names: Vec<_> = state.helpers.iter().map(|h| h.name.as_str()).collect();
            return Err(if names.is_empty() {
                "No agent has registered as a helper".into()
            } else {
                format!("No helper has this name. There are: {}", names.join(", "))
            });
        };
        helper.tasks.push_back(Task {
            number,
            from: caller.id,
            sender: caller.name.clone(),
            text,
        });
        state.tasks = number;
        self.changed.notify_all();
        Ok(number)
    }

    /// The reports for this agent that it has not got yet. If there are none it waits for one, at most this long and only while a helper has a task of its own.
    pub fn reports(&self, id: AgentId, patience: Duration) -> Vec<Report> {
        let has_to_wait = |state: &mut State| {
            let is_mine = |task: &Task| task.from == id;
            let mut helpers = state.helpers.iter();
            let at_work =
                helpers.any(|helper| helper.open.iter().chain(&helper.tasks).any(is_mine));
            at_work && state.reports.iter().all(|(whose, _)| *whose != id)
        };
        let (mut state, _) = self
            .changed
            .wait_timeout_while(self.state(), patience, has_to_wait)
            .unwrap();
        let mine = state.reports.extract_if(.., |(whose, _)| *whose == id);
        mine.map(|(_, report)| report).collect()
    }

    pub fn outlines(&self) -> Vec<Outline> {
        let state = self.state();
        let outline = |helper: &Helper| Outline {
            name: helper.name.clone(),
            about: helper.about.clone(),
            task: helper.open.as_ref().map(|task| task.number),
            queued: helper.tasks.len(),
            waits: helper.waiting > 0,
            silence: helper.heard.elapsed(),
        };
        state.helpers.iter().map(outline).collect()
    }

    /// The agent is gone. Those that have sent it tasks learn it, and tasks that it has sent itself and nobody has begun are dropped.
    pub fn left(&self, id: AgentId) {
        let mut state = self.state();
        if let Some(place) = state.helpers.iter().position(|helper| helper.id == id) {
            let helper = state.helpers.remove(place);
            for task in helper.open.iter().chain(&helper.tasks) {
                state.tell(helper.name.clone(), task, ReportKind::Left, String::new());
            }
        }
        for helper in &mut state.helpers {
            helper.tasks.retain(|task| task.from != id);
        }
        state.reports.retain(|(whose, _)| *whose != id);
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(10);
    const SHORT: Duration = Duration::from_millis(20);

    fn agent(id: u64, name: &str) -> Caller {
        Caller {
            id: AgentId(id),
            name: name.into(),
            ancestors: Vec::new(),
        }
    }

    fn asks(helpers: &Helpers, caller: &Caller, report: Option<&str>, patience: Duration) -> Next {
        helpers.next(caller, About::default(), report.map(Into::into), patience)
    }

    #[test]
    fn a_helper_gets_a_task_and_reports() {
        let helpers = Helpers::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        assert!(matches!(
            asks(&helpers, &codex, None, SHORT),
            Next::Nothing(_)
        ));
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| asks(&helpers, &codex, None, LONG));
            assert_eq!(helpers.send(&main, "codex", "Count".into()), Ok(1));
            let Next::Task(task) = waiting.join().unwrap() else {
                panic!("no task");
            };
            assert_eq!(
                (task.text.as_str(), task.sender.as_str()),
                ("Count", "Claude Code")
            );
            // It may have missed it, as when the user interrupts it.
            assert_eq!(asks(&helpers, &codex, None, LONG), Next::Again(task));
            assert_eq!(helpers.progress(codex.id, "Half".into()), Ok(0));
            assert_eq!(helpers.reports(main.id, LONG)[0].kind, ReportKind::Progress);
            let done = scope.spawn(|| helpers.reports(main.id, LONG));
            asks(&helpers, &codex, Some("Seven"), SHORT);
            let done = done.join().unwrap();
            assert_eq!(
                (done[0].kind, done[0].text.as_str()),
                (ReportKind::Done, "Seven")
            );
        });
        // Nothing is open any more, so nobody waits.
        assert!(helpers.reports(main.id, LONG).is_empty());
        assert!(helpers.progress(codex.id, "More".into()).is_err());
    }

    #[test]
    fn names_are_unique_and_helpers_send_nothing() {
        let helpers = Helpers::default();
        let main = agent(1, "Claude Code");
        assert!(helpers.send(&main, "Codex", String::new()).is_err());
        for id in [2, 3] {
            asks(&helpers, &agent(id, "Codex"), None, Duration::ZERO);
        }
        let names: Vec<_> = helpers.outlines().into_iter().map(|h| h.name).collect();
        assert_eq!(names, ["Codex", "Codex 2"]);
        assert!(
            helpers
                .send(&agent(2, "Codex"), "Codex 2", String::new())
                .is_err()
        );
        let refused = helpers.send(&main, "Pi", String::new()).unwrap_err();
        assert!(refused.ends_with("Codex, Codex 2"));
    }

    #[test]
    fn who_leaves_keeps_nobody_waiting() {
        let helpers = Helpers::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&helpers, &codex, None, Duration::ZERO);
        helpers.send(&main, "Codex", "Count".into()).unwrap();
        helpers.left(codex.id);
        assert_eq!(helpers.reports(main.id, LONG)[0].kind, ReportKind::Left);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| asks(&helpers, &codex, None, LONG));
            while !helpers.outlines().iter().any(|helper| helper.waits) {
                std::thread::yield_now();
            }
            helpers.left(codex.id);
            assert_eq!(waiting.join().unwrap(), Next::Over);
        });
        // A task of somebody who is gone is not begun.
        asks(&helpers, &codex, None, Duration::ZERO);
        helpers.send(&main, "Codex", "Count".into()).unwrap();
        helpers.left(main.id);
        assert!(matches!(
            asks(&helpers, &codex, None, SHORT),
            Next::Nothing(_)
        ));
    }
}
