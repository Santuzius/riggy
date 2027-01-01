//! The employee: waits for tasks, does them and reports.

use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::messages::quoted;
use riggy_domain::settings::Suggestions;
use riggy_services::employees::{About, Next, Task};
use serde_json::{Value, json};

use super::waiting::Waiting;
use super::{Delegating, string, tool, written};
use crate::mcp::{Effect, failed, text};

pub(super) const EMPLOYEE: &str = include_str!("employee.md");
pub(super) const COMPACTING: &str = include_str!("employee_compacting.md");
/// What the user sees of an employee that waits no more.
pub(super) const STOPS: &str = "Stops waiting for tasks";
/// Agents are told to speak with every final message, and would say a second time that they wait.
const HEARD: &str = "Do not call `speak` for this: the user knows already that you wait.";

impl<'a> Delegating<'a> {
    pub(super) fn wait_for_task(&self, arguments: &Value) -> Value {
        let about = About {
            model: written(arguments, "model").unwrap_or_default(),
            folder: written(arguments, "folder").unwrap_or_default(),
            thread: self.thread.lock().unwrap().clone(),
        };
        let report = written(arguments, "report");
        let caller = self.agent.caller();
        let shows = |state, text| self.agent.events.helps(&caller, state, text);
        let said = self.agent.events.last_said(&caller).map(|said| said.state);
        match self.employees.task(caller.id) {
            Some(Task { title, .. }) if report.is_some() => {
                shows(AgentState::Waiting, format!("{} ✓", title.name));
            }
            Some(_) => {}
            // Agents like to tell the user that they are working, and then wait.
            None if said != Some(AgentState::Waiting) => {
                shows(AgentState::Waiting, "Ready for tasks".into());
            }
            None => {}
        }
        let way = self.waiting();
        // After a task, waiting with calls would cost the most, since the conversation has become long.
        let longest = match way {
            Waiting::WithCalls if report.is_some() => Duration::ZERO,
            way => way.idle(),
        };
        let patience = self.patience();
        let next = self.employees.next(&caller, about, report, patience);
        match &next {
            Next::Task(Task { title, .. }) => shows(AgentState::Working, title.name.clone()),
            Next::Nothing(idle) if *idle >= longest => {
                self.employees.rest(caller.id);
                shows(AgentState::Done, STOPS.into());
            }
            Next::Again(_) | Next::Nothing(_) | Next::Over => {}
        }
        text(match next {
            Next::Task(task) => self.handed(&task),
            Next::Again(task) => format!(
                "You have not reported on this task yet. If it is done, call `wait_for_task` again with your `report`.\n\n{}",
                self.handed(&task)
            ),
            Next::Nothing(idle) if idle >= longest => "There is no task for you now. Stop waiting and end your turn, since waiting would use up tokens. Tell the user to write \"Work for the Riggy Collective\" to you when you should do another one.".into(),
            Next::Nothing(_) if way == Waiting::AtTheEnd => format!("No task yet. End your turn now: when a task comes, you go on by yourself, and until then nothing is used up. {HEARD} Write only this to the user, in their language: \"I'm waiting for tasks. Press stop before you write to me or compact my context. If I should wait again after that, write: Work for the Riggy Collective\""),
            Next::Nothing(_) => {
                let name = self.employees.name(caller.id).unwrap_or(caller.name);
                match self.way_to_wait(&format!("tasks as {}", quoted(&name))) {
                    Some(way) => format!("No task yet. To wait for one, {way}; then call `wait_for_task` again, without `report`. {HEARD}"),
                    None => "No task yet. Call `wait_for_task` again now, without `report` and without writing anything.".into(),
                }
            }
            Next::Over => "You are no longer registered. Stop waiting.".into(),
        })
    }

    /// The task with what counts for every one. Not all agents have read their instructions to the end.
    fn handed(&self, task: &Task) -> String {
        let task = handed(task);
        if (self.settings)().agents.compacting == Suggestions::Off {
            task
        } else {
            format!("{task}\n\n---\n\n{COMPACTING}")
        }
    }

    pub(super) fn report_progress(&self, arguments: &Value) -> Value {
        let Some(said) = written(arguments, "text") else {
            return failed("`text` is missing.");
        };
        let waits_for_user = arguments["waits_for_user"].as_bool().unwrap_or_default();
        let id = self.agent.caller().id;
        match self.employees.progress(id, said, waits_for_user) {
            Ok(_) if waits_for_user => text(
                "Delivered. Now ask the user in your message and end your turn. Go on with the task when they have answered.",
            ),
            Ok(0) => text("Delivered. Go on."),
            Ok(_) => text("Delivered. Go on; more tasks wait for you after this one."),
            Err(reason) => failed(format!("{reason}.")),
        }
    }
}

fn handed(task: &Task) -> String {
    let Task {
        title,
        sender,
        text,
        ..
    } = task;
    format!(
        "Task {title} from the agent {sender}, not from the user:\n\n{text}\n\nWhen it is done, call `wait_for_task` with your `report`."
    )
}

pub(super) fn tools() -> Vec<Value> {
    vec![
        tool(
            "wait_for_task",
            "Work for another agent: registers you as its employee, delivers the report on the task you have done, and gives you the next task or says how to wait for it.",
            json!({
                "model": string("The model you are, as exactly as you know it."),
                "folder": string("The folder you work in, as a full path."),
                "report": string("Only when a task is done: the result, the changed files, how you checked it, what is open."),
            }),
            &["model", "folder"],
            Effect::Riggy,
        ),
        tool(
            "report_progress",
            "As an employee: tell the agent you work for how the present task goes, or what blocks you. You go on with it.",
            json!({
                "text": string("What it should know."),
                "waits_for_user": {
                    "type": "boolean",
                    "description": "True if you go on only after the user has answered you in your own conversation.",
                },
            }),
            &["text"],
            Effect::Riggy,
        ),
    ]
}
