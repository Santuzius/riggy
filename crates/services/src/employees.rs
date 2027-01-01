//! Agents that work for other agents. The user starts them, each in a conversation of its own; they register here, wait for tasks and report.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentId, Caller};

#[derive(Default)]
pub struct Employees {
    state: Mutex<State>,
    /// A task or a report has come, or somebody has left.
    changed: Condvar,
}

#[derive(Default)]
struct State {
    employees: Vec<Employee>,
    /// For the agents that have sent the tasks, the oldest first.
    reports: Vec<(Sender, Report)>,
    /// How many tasks there have been.
    tasks: u32,
}

/// The agent that has sent a task.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sender {
    id: AgentId,
    name: String,
}

struct Employee {
    id: AgentId,
    name: String,
    /// With the name of its program; `name` may have a number too.
    caller: Caller,
    about: About,
    tasks: VecDeque<Task>,
    /// What it works on.
    open: Option<Task>,
    /// Since when it has nothing to do; none once it has stopped waiting, until it asks again.
    idle: Option<Instant>,
    /// When it called last.
    heard: Instant,
    /// How many of its calls and commands wait for a task now.
    waiting: usize,
    /// It has said that it goes on only after the user has answered, and has not called since.
    waits_for_user: bool,
}

/// What an employee says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub model: String,
    /// Where it works.
    pub folder: String,
    /// The name its program gives to the conversation, if it tells this.
    pub thread: Option<String>,
}

/// How agents and the user tell tasks apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    pub number: u32,
    /// A few words of the agent that sends it, for the user.
    pub name: String,
}

impl fmt::Display for Title {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} \"{}\"", self.number, self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub title: Title,
    /// None once this agent is gone; nobody gets the reports then.
    from: Option<AgentId>,
    /// The name of the agent that sends it.
    pub sender: String,
    pub text: String,
}

/// What an employee gets when it asks for a task.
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

/// Why an employee need not be held any longer at the end of its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Released {
    /// This agent has a task for it.
    Task(String),
    /// The user has stopped it, so it waits no more.
    Stopped(Caller),
    /// It is no employee, has stopped waiting, or has ended its turn in the middle of a task.
    Free,
}

/// What an agent learns about a task it has sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub task: Title,
    pub employee: String,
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

/// Why an employer need not wait any longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// A task is done, or its employee has left. What the employees have told meanwhile is there too.
    Reports(Vec<Report>),
    /// This employee has a task and has not called for long.
    Silent(String),
    /// Nobody has a task from this employer, and there are no reports.
    Nothing,
}

/// An employee as other agents see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub name: String,
    pub about: About,
    /// Its present task.
    pub task: Option<Title>,
    /// How many tasks wait for it.
    pub queued: usize,
    /// Whether it asks for a task just now.
    pub waits: bool,
    /// Whether it has stopped waiting, until the user writes to it.
    pub rests: bool,
    /// Whether it goes on with its task only after the user has answered.
    pub waits_for_user: bool,
    /// How long ago it called last.
    pub silence: Duration,
}

impl Employee {
    fn idle_for(&self) -> Duration {
        self.idle.map(|since| since.elapsed()).unwrap_or_default()
    }
}

/// How often it is checked whether somebody still waits.
const CHECK: Duration = Duration::from_secs(5);

impl State {
    fn employee(&mut self, id: AgentId) -> Option<&mut Employee> {
        self.employees.iter_mut().find(|employee| employee.id == id)
    }

    /// Whether tasks of this agent are open or wait to be begun.
    fn work_for(&self, id: AgentId) -> bool {
        let mut employees = self.employees.iter();
        employees.any(|employee| {
            let mut tasks = employee.open.iter().chain(&employee.tasks);
            tasks.any(|task| task.from == Some(id))
        })
    }

    /// Whether a report for the employer with this name ends a task.
    fn has_ended(&self, employer: &str) -> bool {
        let mut reports = self.reports.iter();
        reports
            .any(|(sender, report)| sender.name == employer && report.kind != ReportKind::Progress)
    }

    /// The employees with tasks from the employer with this name.
    fn busy_for(&self, employer: &str) -> impl Iterator<Item = &Employee> {
        self.employees.iter().filter(move |employee| {
            let mut tasks = employee.open.iter().chain(&employee.tasks);
            tasks.any(|task| task.from.is_some() && task.sender == employer)
        })
    }

    /// The first free name for an employee of this program: "Codex", then "Codex 2".
    fn free_name(&self, program: &str) -> String {
        let is_free = |name: &String| self.employees.iter().all(|employee| employee.name != *name);
        let numbered = (2..).map(|number| format!("{program} {number}"));
        let mut names = std::iter::once(program.to_owned()).chain(numbered);
        names.find(is_free).unwrap_or_default()
    }

    fn register(&mut self, caller: &Caller, about: About) {
        let now = Instant::now();
        if let Some(employee) = self.employee(caller.id) {
            employee.about = about;
            employee.heard = now;
            employee.waits_for_user = false;
            employee.idle.get_or_insert(now);
            return;
        }
        let name = self.free_name(&caller.name);
        self.employees.push(Employee {
            id: caller.id,
            name,
            caller: caller.clone(),
            about,
            tasks: VecDeque::new(),
            open: None,
            idle: Some(now),
            heard: now,
            waiting: 0,
            waits_for_user: false,
        });
    }

    fn tell(&mut self, employee: String, task: &Task, kind: ReportKind, text: String) {
        let Some(id) = task.from else {
            return;
        };
        let sender = Sender {
            id,
            name: task.sender.clone(),
        };
        let report = Report {
            task: task.title.clone(),
            employee,
            kind,
            text,
        };
        self.reports.push((sender, report));
    }
}

impl Employees {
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
        let Some(employee) = state.employee(caller.id) else {
            return Next::Over;
        };
        if let Some(open) = &employee.open {
            return Next::Again(open.clone());
        }
        employee.waiting += 1;
        let has_news = |state: &mut State| {
            let employee = state.employee(caller.id);
            employee.is_none_or(|employee| employee.open.is_some() || !employee.tasks.is_empty())
        };
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, patience, |state| !has_news(state))
            .unwrap();
        let Some(employee) = state.employee(caller.id) else {
            return Next::Over;
        };
        employee.waiting -= 1;
        employee.heard = Instant::now();
        // Another call of the same agent may have got it.
        if let Some(open) = &employee.open {
            return Next::Again(open.clone());
        }
        match employee.tasks.pop_front() {
            Some(task) => {
                employee.open = Some(task.clone());
                Next::Task(task)
            }
            None => Next::Nothing(employee.idle_for()),
        }
    }

    /// Waits until the employee with this name has to call [`Self::next`]: a task is there, or it has had nothing to do for as long as `patience` returns for its program. Ends too as soon as nobody waits any more by `is_there`. Returns whether there is an employee with this name.
    pub fn wait_for_tasks(
        &self,
        name: &str,
        patience: impl Fn(&str) -> Duration,
        is_there: impl Fn() -> bool,
    ) -> bool {
        let mut state = self.state();
        let mut known = state.employees.iter();
        let Some(id) = known
            .find(|known| known.name.eq_ignore_ascii_case(name))
            .map(|known| known.id)
        else {
            return false;
        };
        loop {
            let Some(employee) = state.employee(id) else {
                return false;
            };
            let left = patience(&employee.caller.name).saturating_sub(employee.idle_for());
            let has_news = employee.open.is_some() || !employee.tasks.is_empty();
            if has_news || left.is_zero() || !is_there() {
                return true;
            }
            employee.waiting += 1;
            state = self.changed.wait_timeout(state, left.min(CHECK)).unwrap().0;
            if let Some(employee) = state.employee(id) {
                employee.waiting -= 1;
                employee.heard = Instant::now();
            }
        }
    }

    /// Holds the employee in this conversation at the end of its turn until a task comes. If nobody waits any more by `is_there`, the user has stopped it.
    pub fn hold(&self, thread: &str, is_there: impl Fn() -> bool) -> Released {
        let mut state = self.state();
        loop {
            let mut employees = state.employees.iter_mut();
            let Some(employee) =
                employees.find(|known| known.about.thread.as_deref() == Some(thread))
            else {
                return Released::Free;
            };
            if employee.open.is_some() || employee.idle.is_none() {
                return Released::Free;
            }
            if let Some(task) = employee.tasks.front() {
                return Released::Task(task.sender.clone());
            }
            if !is_there() {
                employee.idle = None;
                return Released::Stopped(employee.caller.clone());
            }
            let id = employee.id;
            employee.waiting += 1;
            state = self.changed.wait_timeout(state, CHECK).unwrap().0;
            if let Some(employee) = state.employee(id) {
                employee.waiting -= 1;
                employee.heard = Instant::now();
            }
        }
    }

    /// The employee stops waiting for tasks until it asks again.
    pub fn rest(&self, id: AgentId) {
        if let Some(employee) = self.state().employee(id) {
            employee.idle = None;
        }
    }

    /// The name of this employee.
    pub fn name(&self, id: AgentId) -> Option<String> {
        self.state()
            .employee(id)
            .map(|employee| employee.name.clone())
    }

    /// What the employee works on.
    pub fn task(&self, id: AgentId) -> Option<Task> {
        self.state().employee(id)?.open.clone()
    }

    fn finish(&self, state: &mut State, id: AgentId, text: String) {
        let Some(employee) = state.employee(id) else {
            return;
        };
        let name = employee.name.clone();
        if let Some(task) = employee.open.take() {
            employee.idle = Some(Instant::now());
            state.tell(name, &task, ReportKind::Done, text);
            self.changed.notify_all();
        }
    }

    /// The employee tells how its present task goes, and whether it goes on only after the user has answered. Returns how many more tasks wait for it; an error if it has no task.
    pub fn progress(
        &self,
        id: AgentId,
        text: String,
        waits_for_user: bool,
    ) -> Result<usize, String> {
        let mut state = self.state();
        let employee = state.employee(id);
        let employee = employee.ok_or("You do not work for another agent yet")?;
        employee.heard = Instant::now();
        let task = employee.open.clone().ok_or("You have no task")?;
        employee.waits_for_user = waits_for_user;
        let (name, queued) = (employee.name.clone(), employee.tasks.len());
        state.tell(name, &task, ReportKind::Progress, text);
        self.changed.notify_all();
        Ok(queued)
    }

    /// Hands a task to the employee with this name. Returns its number.
    pub fn send(
        &self,
        caller: &Caller,
        employee: &str,
        name: String,
        text: String,
    ) -> Result<u32, String> {
        let mut state = self.state();
        if state.employee(caller.id).is_some() {
            return Err("You work for another agent yourself, so you cannot send tasks".into());
        }
        let number = state.tasks + 1;
        let mut employees = state.employees.iter_mut();
        let Some(employee) = employees.find(|known| known.name.eq_ignore_ascii_case(employee))
        else {
            let names: Vec<_> = state.employees.iter().map(|h| h.name.as_str()).collect();
            return Err(if names.is_empty() {
                "No agent has registered as an employee".into()
            } else {
                format!("No employee has this name. There are: {}", names.join(", "))
            });
        };
        employee.tasks.push_back(Task {
            title: Title { number, name },
            from: Some(caller.id),
            sender: caller.name.clone(),
            text,
        });
        state.tasks = number;
        self.changed.notify_all();
        Ok(number)
    }

    /// The reports for this agent that it has not got yet. If there are none it waits for one, at most this long and only while an employee has a task of its own.
    pub fn reports(&self, id: AgentId, patience: Duration) -> Vec<Report> {
        let has_to_wait = |state: &mut State| {
            state.work_for(id) && state.reports.iter().all(|(sender, _)| sender.id != id)
        };
        let (mut state, _) = self
            .changed
            .wait_timeout_while(self.state(), patience, has_to_wait)
            .unwrap();
        let mine = state.reports.extract_if(.., |(sender, _)| sender.id == id);
        mine.map(|(_, report)| report).collect()
    }

    /// Waits until a task of the employer with this name has ended, or an employee that has one is silent for `patience` without waiting for the user. `hand_over` returns whether the employer has got the news; if not, its reports stay.
    pub fn wait_for(
        &self,
        employer: &str,
        patience: Duration,
        hand_over: impl FnOnce(&News) -> bool,
    ) {
        let start = Instant::now();
        let mut state = self.state();
        let silent = loop {
            if state.has_ended(employer) {
                break None;
            }
            let heard = |employee: &&Employee| employee.heard.max(start);
            if state.busy_for(employer).next().is_none() {
                break None;
            }
            let on_its_own = |employee: &&Employee| !employee.waits_for_user;
            let busy = state.busy_for(employer).filter(on_its_own);
            let Some(quietest) = busy.min_by_key(heard) else {
                state = self.changed.wait_timeout(state, patience).unwrap().0;
                continue;
            };
            let left = patience.saturating_sub(heard(&quietest).elapsed());
            if left.is_zero() {
                break Some(quietest.name.clone());
            }
            state = self.changed.wait_timeout(state, left).unwrap().0;
        };
        let is_mine = |(sender, _): &(Sender, Report)| sender.name == employer;
        let mine = state.reports.iter().filter(|report| is_mine(report));
        let reports: Vec<_> = mine.map(|(_, report)| report.clone()).collect();
        let news = match silent {
            Some(employee) => News::Silent(employee),
            None if reports.is_empty() => News::Nothing,
            None => News::Reports(reports),
        };
        if hand_over(&news) && matches!(news, News::Reports(_)) {
            state.reports.retain(|report| !is_mine(report));
        }
    }

    /// Whether tasks of this agent are open or wait to be begun.
    pub fn work_for(&self, id: AgentId) -> bool {
        self.state().work_for(id)
    }

    pub fn outlines(&self) -> Vec<Outline> {
        let state = self.state();
        let outline = |employee: &Employee| Outline {
            name: employee.name.clone(),
            about: employee.about.clone(),
            task: employee.open.as_ref().map(|task| task.title.clone()),
            queued: employee.tasks.len(),
            waits: employee.waiting > 0,
            rests: employee.open.is_none() && employee.idle.is_none(),
            waits_for_user: employee.waits_for_user,
            silence: employee.heard.elapsed(),
        };
        state.employees.iter().map(outline).collect()
    }

    /// The agent is gone. Those that have sent it tasks learn it, and tasks that it has sent itself and nobody has begun are dropped.
    pub fn left(&self, id: AgentId) {
        let mut state = self.state();
        if let Some(place) = state
            .employees
            .iter()
            .position(|employee| employee.id == id)
        {
            let employee = state.employees.remove(place);
            for task in employee.open.iter().chain(&employee.tasks) {
                state.tell(employee.name.clone(), task, ReportKind::Left, String::new());
            }
        }
        for employee in &mut state.employees {
            employee.tasks.retain(|task| task.from != Some(id));
            if let Some(open) = employee.open.as_mut().filter(|open| open.from == Some(id)) {
                open.from = None;
            }
        }
        state.reports.retain(|(sender, _)| sender.id != id);
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(number: u32) -> Title {
        Title {
            number,
            name: "Name".into(),
        }
    }

    const LONG: Duration = Duration::from_secs(10);
    const SHORT: Duration = Duration::from_millis(20);

    fn agent(id: u64, name: &str) -> Caller {
        Caller {
            id: AgentId(id),
            name: name.into(),
            ancestors: Vec::new(),
        }
    }

    fn asks(
        employees: &Employees,
        caller: &Caller,
        report: Option<&str>,
        patience: Duration,
    ) -> Next {
        employees.next(caller, About::default(), report.map(Into::into), patience)
    }

    #[test]
    fn an_employee_gets_a_task_and_reports() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Nothing(_)
        ));
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| asks(&employees, &codex, None, LONG));
            assert_eq!(
                employees.send(&main, "codex", "Name".into(), "Count".into()),
                Ok(1)
            );
            let Next::Task(task) = waiting.join().unwrap() else {
                panic!("no task");
            };
            assert_eq!(
                (task.text.as_str(), task.sender.as_str()),
                ("Count", "Claude Code")
            );
            // It may have missed it, as when the user interrupts it.
            assert_eq!(asks(&employees, &codex, None, LONG), Next::Again(task));
            assert_eq!(employees.progress(codex.id, "Half".into(), false), Ok(0));
            assert_eq!(
                employees.reports(main.id, LONG)[0].kind,
                ReportKind::Progress
            );
            let done = scope.spawn(|| employees.reports(main.id, LONG));
            asks(&employees, &codex, Some("Seven"), SHORT);
            let done = done.join().unwrap();
            assert_eq!(
                (done[0].kind, done[0].text.as_str()),
                (ReportKind::Done, "Seven")
            );
        });
        // Nothing is open any more, so nobody waits.
        assert!(employees.reports(main.id, LONG).is_empty());
        assert!(employees.progress(codex.id, "More".into(), false).is_err());
    }

    /// What the employer learns that waits this long, whether it takes it or not.
    fn news(employees: &Employees, employer: &str, patience: Duration, is_taken: bool) -> News {
        let mut news = None;
        employees.wait_for(employer, patience, |found| {
            news = Some(found.clone());
            is_taken
        });
        news.unwrap()
    }

    #[test]
    fn an_employer_waits_for_the_end_of_a_task_and_gets_everything_then() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let waits = |patience, is_taken| news(&employees, "Claude Code", patience, is_taken);
        assert_eq!(waits(LONG, true), News::Nothing);
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        // Nobody has begun it.
        assert_eq!(waits(SHORT, true), News::Silent("Codex".into()));
        asks(&employees, &codex, None, Duration::ZERO);
        assert_eq!(news(&employees, "OpenCode", LONG, true), News::Nothing);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| waits(LONG, false));
            employees.progress(codex.id, "Half".into(), false).unwrap();
            std::thread::sleep(SHORT);
            assert!(!waiting.is_finished());
            asks(&employees, &codex, Some("Seven"), Duration::ZERO);
            let News::Reports(reports) = waiting.join().unwrap() else {
                panic!("no reports");
            };
            let texts: Vec<_> = reports.iter().map(|report| report.text.as_str()).collect();
            assert_eq!(texts, ["Half", "Seven"]);
        });
        // The first one did not get it.
        assert!(matches!(waits(LONG, true), News::Reports(reports) if reports.len() == 2));
        assert_eq!(waits(LONG, true), News::Nothing);
    }

    #[test]
    fn an_employer_need_not_wait_for_who_has_left() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let begin = || {
            asks(&employees, &codex, None, Duration::ZERO);
            employees
                .send(&main, "Codex", "Name".into(), "Count".into())
                .unwrap();
        };
        for (who, is_told) in [(codex.id, true), (main.id, false)] {
            begin();
            std::thread::scope(|scope| {
                let waiting = scope.spawn(|| news(&employees, "Claude Code", LONG, true));
                std::thread::sleep(SHORT);
                assert!(!waiting.is_finished());
                employees.left(who);
                let news = waiting.join().unwrap();
                assert_eq!(matches!(news, News::Reports(_)), is_told, "{news:?}");
            });
        }
    }

    #[test]
    fn who_is_held_waits_for_a_task_until_the_user_stops_it() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let begin = |report: Option<&str>| {
            let about = About {
                thread: Some("a".into()),
                ..About::default()
            };
            employees.next(&codex, about, report.map(Into::into), Duration::ZERO)
        };
        assert_eq!(employees.hold("a", || true), Released::Free);
        begin(None);
        assert_eq!(employees.hold("b", || true), Released::Free);
        std::thread::scope(|scope| {
            let held = scope.spawn(|| employees.hold("a", || true));
            std::thread::sleep(SHORT);
            assert!(!held.is_finished() && employees.outlines()[0].waits);
            employees
                .send(&main, "Codex", "Name".into(), "Count".into())
                .unwrap();
            assert_eq!(held.join().unwrap(), Released::Task("Claude Code".into()));
        });
        assert!(matches!(begin(None), Next::Task(_)));
        // It asks the user something in the middle of the task.
        assert_eq!(employees.hold("a", || true), Released::Free);
        begin(Some("Seven"));
        let stopped = employees.hold("a", || false);
        assert_eq!(stopped, Released::Stopped(codex.clone()));
        assert!(employees.outlines()[0].rests);
        // The user talks with it about something else.
        assert_eq!(employees.hold("a", || true), Released::Free);
        begin(None);
        assert!(!employees.outlines()[0].rests);
    }

    #[test]
    fn who_waits_for_the_user_is_not_silent() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        asks(&employees, &codex, None, SHORT);
        let half = employees.progress(codex.id, "Half".into(), true);
        assert_eq!(half, Ok(0));
        assert!(employees.outlines()[0].waits_for_user);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| news(&employees, "Claude Code", SHORT, true));
            std::thread::sleep(5 * SHORT);
            assert!(!waiting.is_finished());
            // Its next call shows that the user has answered.
            assert!(matches!(
                asks(&employees, &codex, None, SHORT),
                Next::Again(_)
            ));
            assert_eq!(waiting.join().unwrap(), News::Silent("Codex".into()));
        });
        assert!(!employees.outlines()[0].waits_for_user);
    }

    #[test]
    fn names_are_unique_and_employees_send_nothing() {
        let employees = Employees::default();
        let main = agent(1, "Claude Code");
        assert!(
            employees
                .send(&main, "Codex", "Name".into(), String::new())
                .is_err()
        );
        for id in [2, 3] {
            asks(&employees, &agent(id, "Codex"), None, Duration::ZERO);
        }
        let names: Vec<_> = employees.outlines().into_iter().map(|h| h.name).collect();
        assert_eq!(names, ["Codex", "Codex 2"]);
        assert!(
            employees
                .send(&agent(2, "Codex"), "Codex 2", "Name".into(), String::new())
                .is_err()
        );
        let refused = employees
            .send(&main, "Pi", "Name".into(), String::new())
            .unwrap_err();
        assert!(refused.ends_with("Codex, Codex 2"));
    }

    #[test]
    fn who_leaves_keeps_nobody_waiting() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        employees.left(codex.id);
        assert_eq!(employees.reports(main.id, LONG)[0].kind, ReportKind::Left);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| asks(&employees, &codex, None, LONG));
            while !employees.outlines().iter().any(|employee| employee.waits) {
                std::thread::yield_now();
            }
            employees.left(codex.id);
            assert_eq!(waiting.join().unwrap(), Next::Over);
        });
        // A task of somebody who is gone is not begun.
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        employees.left(main.id);
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Nothing(_)
        ));
    }

    #[test]
    fn waiting_ends_when_the_patience_is_over() {
        let employees = Employees::default();
        let codex = agent(2, "Codex");
        let before = Instant::now();
        let Next::Nothing(idle) = asks(&employees, &codex, None, SHORT) else {
            panic!("got a task");
        };
        assert!(before.elapsed() >= SHORT);
        assert!(idle >= SHORT);
    }

    #[test]
    fn an_employee_can_wait_without_asking() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let waits = |patience, is_there: bool| {
            employees.wait_for_tasks("codex", |_| patience, move || is_there)
        };
        assert!(!waits(LONG, true));
        asks(&employees, &codex, None, Duration::ZERO);
        // Nobody listens any more, or it has waited long enough.
        assert!(waits(LONG, false) && waits(SHORT, true));
        std::thread::scope(|scope| {
            let begin = || {
                let waiting = scope.spawn(|| waits(LONG, true));
                while !employees.outlines()[0].waits {
                    std::thread::yield_now();
                }
                waiting
            };
            let waiting = begin();
            employees
                .send(&main, "Codex", "Name".into(), "Count".into())
                .unwrap();
            assert!(waiting.join().unwrap());
            assert!(!employees.outlines()[0].waits);
            // It only learns that there is a task, so none gets lost.
            assert!(waits(LONG, true));
            assert!(matches!(
                asks(&employees, &codex, None, SHORT),
                Next::Task(_)
            ));
            asks(&employees, &codex, Some("Seven"), Duration::ZERO);
            let waiting = begin();
            employees.left(codex.id);
            assert!(!waiting.join().unwrap());
        });
    }

    #[test]
    fn who_has_stopped_waiting_begins_anew() {
        let employees = Employees::default();
        let codex = agent(2, "Codex");
        asks(&employees, &codex, None, SHORT);
        employees.rest(codex.id);
        std::thread::sleep(SHORT);
        let Next::Nothing(idle) = asks(&employees, &codex, None, Duration::ZERO) else {
            panic!("got a task");
        };
        assert!(idle < SHORT);
    }

    #[test]
    fn a_second_task_waits_until_the_first_is_reported() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&employees, &codex, None, Duration::ZERO);
        assert_eq!(
            employees.send(&main, "Codex", "Name".into(), "Count".into()),
            Ok(1)
        );
        assert_eq!(
            employees.send(&main, "Codex", "Name".into(), "Sort".into()),
            Ok(2)
        );
        let Next::Task(first) = asks(&employees, &codex, None, SHORT) else {
            panic!("no first task");
        };
        assert_eq!(first.text, "Count");
        assert_eq!(asks(&employees, &codex, None, SHORT), Next::Again(first));
        let Next::Task(second) = asks(&employees, &codex, Some("Done"), SHORT) else {
            panic!("no second task");
        };
        assert_eq!((second.title.number, second.text.as_str()), (2, "Sort"));
    }

    #[test]
    fn progress_says_how_many_tasks_wait_behind_the_present_one() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&employees, &codex, None, Duration::ZERO);
        for text in ["Count", "Sort", "Check"] {
            employees
                .send(&main, "Codex", "Name".into(), text.into())
                .unwrap();
        }
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Task(_)
        ));
        assert_eq!(employees.progress(codex.id, "Half".into(), false), Ok(2));
        assert_eq!(
            employees.reports(main.id, Duration::ZERO),
            [Report {
                task: title(1),
                employee: "Codex".into(),
                kind: ReportKind::Progress,
                text: "Half".into(),
            }]
        );
    }

    #[test]
    fn tasks_open_or_waiting_come_back_as_left_when_an_employee_leaves() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        employees
            .send(&main, "Codex", "Name".into(), "Sort".into())
            .unwrap();
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Task(_)
        ));
        employees.left(codex.id);
        assert_eq!(
            employees.reports(main.id, Duration::ZERO),
            [
                Report {
                    task: title(1),
                    employee: "Codex".into(),
                    kind: ReportKind::Left,
                    text: String::new(),
                },
                Report {
                    task: title(2),
                    employee: "Codex".into(),
                    kind: ReportKind::Left,
                    text: String::new(),
                },
            ]
        );
    }

    #[test]
    fn an_employer_that_leaves_drops_its_reports_and_unbegun_tasks_but_keeps_open_ones() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Task(_)
        ));
        employees.progress(codex.id, "Half".into(), false).unwrap();
        employees
            .send(&main, "Codex", "Name".into(), "Sort".into())
            .unwrap();
        employees.left(main.id);
        assert!(employees.reports(main.id, Duration::ZERO).is_empty());
        let outline = employees.outlines().remove(0);
        assert_eq!((outline.task, outline.queued), (Some(title(1)), 0));
        assert_eq!(
            employees.task(codex.id).map(|task| task.text),
            Some("Count".into())
        );
        asks(&employees, &codex, Some("Seven"), Duration::ZERO);
        assert!(employees.reports(main.id, Duration::ZERO).is_empty());
    }

    #[test]
    fn outlines_show_an_employee_its_task_and_what_waits() {
        let employees = Employees::default();
        let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
        let about = About {
            model: "Flash".into(),
            folder: "/work".into(),
            ..About::default()
        };
        std::thread::scope(|scope| {
            let waiting_about = about.clone();
            let waiting = scope.spawn(|| employees.next(&codex, waiting_about, None, LONG));
            while !employees.outlines().iter().any(|outline| outline.waits) {
                std::thread::yield_now();
            }
            let outline = employees.outlines().remove(0);
            assert_eq!((outline.name.as_str(), outline.about), ("Codex", about));
            assert_eq!(
                (outline.task, outline.queued, outline.waits),
                (None, 0, true)
            );
            assert!(outline.silence < LONG);
            employees
                .send(&main, "Codex", "Name".into(), "Count".into())
                .unwrap();
            let Next::Task(task) = waiting.join().unwrap() else {
                panic!("no task");
            };
            assert_eq!(task.title.number, 1);
            let outline = employees.outlines().remove(0);
            assert_eq!(
                (outline.task, outline.queued, outline.waits),
                (Some(title(1)), 0, false)
            );
            employees
                .send(&main, "Codex", "Name".into(), "Sort".into())
                .unwrap();
            let outline = employees.outlines().remove(0);
            assert_eq!(
                (outline.task, outline.queued, outline.waits),
                (Some(title(1)), 1, false)
            );
        });
    }
}
