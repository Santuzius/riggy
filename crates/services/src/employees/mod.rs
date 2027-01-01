//! Agents that work for other agents. The user starts them, each in a conversation of its own; they register here, wait for tasks and report.

mod state;
mod tasks;
#[cfg(test)]
mod tests;

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentId, Caller};

use state::{Employee, Sender, State};

pub use tasks::{About, News, Next, Outline, Released, Report, ReportKind, Task, Title};

#[derive(Default)]
pub struct Employees {
    state: Mutex<State>,
    /// A task or a report has come, or somebody has left.
    changed: Condvar,
}

/// How often it is checked whether somebody still waits.
const CHECK: Duration = Duration::from_secs(5);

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
