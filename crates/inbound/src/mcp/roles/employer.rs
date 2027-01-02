//! The employer: hands out tasks and gets the reports.

use std::time::Duration;

use riggy_domain::messages::quoted;
use riggy_services::employees::{About, News, Outline, Report, ReportKind};
use serde_json::{Value, json};

use super::waiting::{SILENT, Waiting};
use super::{Delegating, string, tool, written};
use crate::mcp::{Effect, failed, text};

const EMPLOYER: &str = include_str!("employer.md");
const LINEAR: &str = include_str!("linear.md");
const SIDE_BY_SIDE: &str = include_str!("side_by_side.md");

impl<'a> Delegating<'a> {
    fn way_to_reports(&self) -> Option<String> {
        self.way_to_wait(&format!("reports as {}", quoted(&self.agent.caller().name)))
    }

    pub(super) fn send_task(&self, arguments: &Value) -> Value {
        let (Some(employee), Some(name), Some(task)) = (
            written(arguments, "employee"),
            written(arguments, "name"),
            written(arguments, "task"),
        ) else {
            return failed("`employee`, `name` and `task` are needed.");
        };
        // On one line, as the user sees it.
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let caller = self.agent.caller();
        match self.employees.send(&caller, &employee, name.clone(), task) {
            Ok(number) => {
                let known = self.known(&employee).map(|known| known.name);
                let known = known.unwrap_or_else(|| employee.clone());
                self.agent.events.gave(&caller, &known, &name);
                let next = match (self.way_to_reports(), self.is_linear()) {
                    (Some(way), true) => format!(
                        "The user has chosen the linear workflow, so do nothing else meanwhile. To get the report, {way}."
                    ),
                    (Some(way), false) => format!("To get the report, {way}."),
                    (None, true) => "The user has chosen the linear workflow: do nothing else now and call `wait_for_reports` until the task is done.".into(),
                    (None, false) => "Get the result with `wait_for_reports`.".into(),
                };
                let warning = self.warning(&employee);
                text(format!("Sent as task {number}. {next}{warning}"))
            }
            Err(reason) => failed(format!("{reason}.")),
        }
    }

    /// The employee with this name, however it is written.
    fn known(&self, employee: &str) -> Option<Outline> {
        let mut employees = self.employees.outlines().into_iter();
        employees.find(|known| known.name.eq_ignore_ascii_case(employee))
    }

    /// What the sender should know if the employee will not get the task by itself.
    pub(super) fn warning(&self, employee: &str) -> &'static str {
        let is_asleep = self.known(employee).is_some_and(|employee| {
            !employee.waits
                && employee.task.is_none()
                && (employee.rests || employee.silence > ASLEEP)
        });
        if is_asleep {
            " This employee does not wait for tasks at the moment: ask the user to write \"Work for the Riggy Collective\" to it."
        } else {
            ""
        }
    }

    pub(super) fn wait_for_reports(&self) -> Value {
        let id = self.agent.caller().id;
        let reports = self.employees.reports(id, self.patience());
        if !reports.is_empty() {
            return text(all_reported(&reports));
        }
        let next = match self.way_to_reports() {
            _ if !self.employees.work_for(id) => String::new(),
            Some(way) => format!(" Do not ask again: {way}."),
            None if self.is_linear() => " Call `wait_for_reports` again now, without other work and without writing anything, unless the employee is silent for long.".into(),
            None => String::new(),
        };
        let present = self.list();
        text(format!("No report yet.{next}\n\n{present}"))
    }

    pub(super) fn list(&self) -> String {
        let employees = self.employees.outlines();
        if employees.is_empty() {
            return "No agent has registered as an employee. The user can start one, for example OpenCode, Codex or Antigravity, and write \"Work for the Riggy Collective\" to it.".into();
        }
        let lines: Vec<_> = employees.iter().map(outlined).collect();
        lines.join("\n")
    }
}

/// An employee that has not called for this long has ended its turn. Between two calls its model needs some seconds.
const ASLEEP: Duration = Duration::from_secs(30);

pub(super) fn instructions(is_linear: bool, waiting: Waiting) -> String {
    let way = if is_linear { LINEAR } else { SIDE_BY_SIDE };
    format!("{EMPLOYER}\n{way}\n{}", waiting.explained())
}

pub(super) fn told(news: &News) -> String {
    match news {
        News::Reports(reports) => all_reported(reports),
        News::Silent(employee) => format!(
            "{employee} has a task from you and has not been heard of for {} minutes. It may still work on it: look at what it has changed so far and tell the user. To go on waiting, run this command again.",
            SILENT.as_secs() / 60
        ),
        News::Nothing => "No task of yours is open, and there are no reports.".into(),
    }
}

fn all_reported(reports: &[Report]) -> String {
    let reports: Vec<_> = reports.iter().map(reported).collect();
    reports.join("\n\n---\n\n")
}

fn reported(report: &Report) -> String {
    let Report {
        task,
        employee,
        kind,
        text,
    } = report;
    match kind {
        ReportKind::Done => format!("Task {task}, {employee} is done:\n\n{text}"),
        ReportKind::Progress => format!("Task {task}, {employee} still works on it:\n\n{text}"),
        ReportKind::Left => format!(
            "Task {task}: {employee} has left before it was done. Look at what it has changed already."
        ),
    }
}

fn outlined(employee: &Outline) -> String {
    let Outline {
        name,
        about: About { model, folder, .. },
        task,
        queued,
        waits,
        rests,
        waits_for_user,
        silence,
    } = employee;
    let model = if model.is_empty() {
        "model unknown"
    } else {
        model
    };
    let does = match task {
        Some(title) if *waits_for_user => {
            format!("has stopped in task {title} until the user has answered it")
        }
        Some(title) => format!(
            "works on task {title}, last heard of {} min ago",
            silence.as_secs() / 60
        ),
        None if *waits || (!*rests && *silence <= ASLEEP) => "waits for a task".into(),
        None => {
            "does not wait for tasks at the moment; the user has to write \"Work for the Riggy Collective\" to it"
                .into()
        }
    };
    let queued = match queued {
        0 => String::new(),
        number => format!(", {number} more waiting"),
    };
    format!("- {name} ({model}, in {folder}): {does}{queued}")
}

pub(super) fn tools() -> Vec<Value> {
    vec![
        tool(
            "list_employees",
            "The agents that wait for tasks or work on one, with their models and folders.",
            json!({}),
            &[],
            Effect::None,
        ),
        tool(
            "send_task",
            "Hand a task to an employee. Returns at once and says how to wait for the report.",
            json!({
                "employee": string("Its name from `list_employees`."),
                "name": string("What the user sees of the task, in two to five words, such as \"VPN for each website\"."),
                "task": string("Everything it has to know, since it does not know your conversation."),
            }),
            &["employee", "name", "task"],
            Effect::Riggy,
        ),
        tool(
            "wait_for_reports",
            "The new reports of your employees, for a look in between. May wait up to a minute for one while tasks are open.",
            json!({}),
            &[],
            Effect::Riggy,
        ),
    ]
}
