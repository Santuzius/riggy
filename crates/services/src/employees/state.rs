//! Who is registered, and what each one works on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentId, Caller};

use super::tasks::{About, Report, ReportKind, Task};

#[derive(Default)]
pub(super) struct State {
    pub(super) employees: Vec<Employee>,
    /// For the agents that have sent the tasks, the oldest first.
    pub(super) reports: Vec<(Sender, Report)>,
    /// How many tasks there have been.
    pub(super) tasks: u32,
}

/// The agent that has sent a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sender {
    pub(super) id: AgentId,
    pub(super) name: String,
}

pub(super) struct Employee {
    pub(super) id: AgentId,
    pub(super) name: String,
    /// With the name of its program; `name` may have a number too.
    pub(super) caller: Caller,
    pub(super) about: About,
    pub(super) tasks: VecDeque<Task>,
    /// What it works on.
    pub(super) open: Option<Task>,
    /// Since when it has nothing to do; none once it has stopped waiting, until it asks again.
    pub(super) idle: Option<Instant>,
    /// When it called last.
    pub(super) heard: Instant,
    /// How many of its calls and commands wait for a task now.
    pub(super) waiting: usize,
    /// It has said that it goes on only after the user has answered, and has not called since.
    pub(super) waits_for_user: bool,
}

impl Employee {
    pub(super) fn idle_for(&self) -> Duration {
        self.idle.map(|since| since.elapsed()).unwrap_or_default()
    }
}

impl State {
    pub(super) fn employee(&mut self, id: AgentId) -> Option<&mut Employee> {
        self.employees.iter_mut().find(|employee| employee.id == id)
    }

    /// Whether tasks of this agent are open or wait to be begun.
    pub(super) fn work_for(&self, id: AgentId) -> bool {
        let mut employees = self.employees.iter();
        employees.any(|employee| {
            let mut tasks = employee.open.iter().chain(&employee.tasks);
            tasks.any(|task| task.from == Some(id))
        })
    }

    /// Whether a report for the employer with this name ends a task.
    pub(super) fn has_ended(&self, employer: &str) -> bool {
        let mut reports = self.reports.iter();
        reports
            .any(|(sender, report)| sender.name == employer && report.kind != ReportKind::Progress)
    }

    /// The employees with tasks from the employer with this name.
    pub(super) fn busy_for(&self, employer: &str) -> impl Iterator<Item = &Employee> {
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

    pub(super) fn register(&mut self, caller: &Caller, about: About) {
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

    pub(super) fn tell(&mut self, employee: String, task: &Task, kind: ReportKind, text: String) {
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
