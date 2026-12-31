//! The tools with which agents hand work to each other: `wait_for_task` and `report_progress` for the helpers, `list_helpers`, `send_task` and `wait_for_reports` for those they work for.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::messages::McpServer;
use riggy_services::helpers::{About, Helpers, Next, Outline, Report, ReportKind, Task};
use serde_json::{Value, json};

use super::{Agent, Effect, Present, Tools, annotations, failed, text};

const INSTRUCTIONS: &str = include_str!("delegating.md");

/// How long a call waits. Shorter than agents wait for a call, and than [`super::calls`] does.
const PATIENCE: Duration = Duration::from_secs(45);
/// How long a helper may ask for tasks in vain before it is told to stop, since its model reads the whole conversation again each time.
const IDLE: Duration = Duration::from_secs(10 * 60);

pub struct Delegating<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    helpers: &'a Helpers,
    /// Whether the user has switched it on, as the agent knows it.
    is_on: AtomicBool,
    patience: Duration,
}

impl<'a> Delegating<'a> {
    pub fn new(agent: Agent<'a>, settings: &'a Present<'a>, helpers: &'a Helpers) -> Self {
        Self {
            agent,
            settings,
            helpers,
            is_on: AtomicBool::new(settings().servers.delegating),
            patience: PATIENCE,
        }
    }

    fn is_on(&self) -> bool {
        (self.settings)().servers.delegating
    }

    fn wait_for_task(&self, arguments: &Value) -> Value {
        let about = About {
            model: written(arguments, "model").unwrap_or_default(),
            folder: written(arguments, "folder").unwrap_or_default(),
        };
        let report = written(arguments, "report");
        let caller = self.agent.caller();
        let shows = |state, text| self.agent.events.helps(&caller, state, text);
        if let Some(task) = self.helpers.task(caller.id).filter(|_| report.is_some()) {
            let Task { number, sender, .. } = task;
            let done = format!("Task {number} for {sender} is done.");
            shows(AgentState::Waiting, done);
        } else if self.agent.events.last_said(&caller).is_none() {
            shows(AgentState::Waiting, "Ready for tasks.".into());
        }
        let next = self.helpers.next(&caller, about, report, self.patience);
        match &next {
            Next::Task(Task { number, sender, .. }) => {
                shows(
                    AgentState::Working,
                    format!("Works on task {number} for {sender}."),
                );
            }
            Next::Nothing(idle) if *idle >= IDLE => {
                shows(AgentState::Done, "Stops waiting for tasks.".into());
            }
            Next::Again(_) | Next::Nothing(_) | Next::Over => {}
        }
        text(match next {
            Next::Task(task) => handed(&task),
            Next::Again(task) => format!(
                "You have not reported on this task yet. If it is done, call `wait_for_task` again with your `report`.\n\n{}",
                handed(&task)
            ),
            Next::Nothing(idle) if idle >= IDLE => "No task has come for a long time. Stop waiting and end your turn. Tell the user to write to you when you should wait for tasks again.".into(),
            Next::Nothing(_) => "No task yet. Call `wait_for_task` again now, without `report` and without writing anything.".into(),
            Next::Over => "You are no longer registered. Stop waiting.".into(),
        })
    }

    fn report_progress(&self, arguments: &Value) -> Value {
        let Some(said) = written(arguments, "text") else {
            return failed("`text` is missing.");
        };
        match self.helpers.progress(self.agent.caller().id, said) {
            Ok(0) => text("Delivered. Go on."),
            Ok(_) => text("Delivered. Go on; more tasks wait for you after this one."),
            Err(reason) => failed(format!("{reason}.")),
        }
    }

    fn send_task(&self, arguments: &Value) -> Value {
        let (Some(helper), Some(task)) = (written(arguments, "helper"), written(arguments, "task"))
        else {
            return failed("`helper` and `task` are needed.");
        };
        match self.helpers.send(&self.agent.caller(), &helper, task) {
            Ok(number) => text(format!(
                "Sent as task {number}. Get the result with `wait_for_reports`.{}",
                self.warning(&helper)
            )),
            Err(reason) => failed(format!("{reason}.")),
        }
    }

    /// What the sender should know if the helper will not get the task by itself.
    fn warning(&self, helper: &str) -> &'static str {
        let mut helpers = self.helpers.outlines().into_iter();
        let helper = helpers.find(|known| known.name.eq_ignore_ascii_case(helper));
        let is_asleep = helper.is_some_and(|helper| {
            !helper.waits && helper.task.is_none() && helper.silence > ASLEEP
        });
        if is_asleep {
            " This helper does not wait for tasks at the moment: ask the user to write \"Go on working for Riggy\" to it."
        } else {
            ""
        }
    }

    fn wait_for_reports(&self) -> Value {
        let reports = self.helpers.reports(self.agent.caller().id, self.patience);
        if !reports.is_empty() {
            let reports: Vec<_> = reports.iter().map(reported).collect();
            return text(reports.join("\n\n---\n\n"));
        }
        let present = self.list();
        text(format!("No report yet.\n\n{present}"))
    }

    fn list(&self) -> String {
        let helpers = self.helpers.outlines();
        if helpers.is_empty() {
            return "No agent has registered as a helper. The user can start one, for example OpenCode or Codex, and write \"Work for Riggy\" to it.".into();
        }
        let lines: Vec<_> = helpers.iter().map(outlined).collect();
        lines.join("\n")
    }
}

/// A helper that has not called for this long has ended its turn. Between two calls its model needs some seconds.
const ASLEEP: Duration = Duration::from_secs(30);

impl Tools for Delegating<'_> {
    const NAME: &'static str = McpServer::Delegating.name();
    const TITLE: &'static str = "Riggy's agents";
    const SIDE_BY_SIDE: bool = true;

    fn meet(&self, agent: &str) {
        self.agent.meet(agent);
    }

    fn instructions(&self) -> Option<String> {
        self.is_on().then(|| INSTRUCTIONS.into())
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        let tools = if self.is_on() { tools() } else { Vec::new() };
        (tools, false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        let call = match tool {
            "wait_for_task" => Self::wait_for_task,
            "report_progress" => Self::report_progress,
            "list_helpers" => |this: &Self, _: &Value| text(this.list()),
            "send_task" => Self::send_task,
            "wait_for_reports" => |this: &Self, _: &Value| this.wait_for_reports(),
            _ => return None,
        };
        Some(if self.is_on() {
            call(self, arguments)
        } else {
            failed("The user has switched this off in Riggy's settings.")
        })
    }

    fn adapt(&self) -> bool {
        let is_on = self.is_on();
        let was_on = self.is_on.swap(is_on, Ordering::Relaxed);
        if was_on && !is_on {
            self.helpers.left(self.agent.caller().id);
        }
        was_on != is_on
    }

    fn leave(&self) {
        self.helpers.left(self.agent.caller().id);
        self.agent.leave();
    }
}

/// The argument with this name, if there is something in it.
fn written(arguments: &Value, name: &str) -> Option<String> {
    let text = arguments[name].as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

fn handed(task: &Task) -> String {
    let Task {
        number,
        sender,
        text,
        ..
    } = task;
    format!(
        "Task {number} from the agent {sender}, not from the user:\n\n{text}\n\nWhen it is done, call `wait_for_task` with your `report`."
    )
}

fn reported(report: &Report) -> String {
    let Report {
        task,
        helper,
        kind,
        text,
    } = report;
    match kind {
        ReportKind::Done => format!("Task {task}, {helper} is done:\n\n{text}"),
        ReportKind::Progress => format!("Task {task}, {helper} still works on it:\n\n{text}"),
        ReportKind::Left => format!(
            "Task {task}: {helper} has left before it was done. Look at what it has changed already."
        ),
    }
}

fn outlined(helper: &Outline) -> String {
    let Outline {
        name,
        about: About { model, folder },
        task,
        queued,
        waits,
        silence,
    } = helper;
    let model = if model.is_empty() {
        "model unknown"
    } else {
        model
    };
    let does = match task {
        Some(number) => format!(
            "works on task {number}, last heard of {} min ago",
            silence.as_secs() / 60
        ),
        None if *waits || *silence <= ASLEEP => "waits for a task".into(),
        None => "does not wait for tasks at the moment; the user has to write to it".into(),
    };
    let queued = match queued {
        0 => String::new(),
        number => format!(", {number} more waiting"),
    };
    format!("- {name} ({model}, in {folder}): {does}{queued}")
}

fn tools() -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str], effect| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": { "type": "object", "properties": properties, "required": required },
            "annotations": annotations(effect),
        })
    };
    let string = |description: &str| json!({ "type": "string", "description": description });
    vec![
        tool(
            "wait_for_task",
            "Work for another agent: registers you as its helper, delivers the report on the task you have done, and waits up to a minute for the next task.",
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
            "As a helper: tell the agent you work for how the present task goes, or what blocks you. You go on with it.",
            json!({ "text": string("What it should know.") }),
            &["text"],
            Effect::Riggy,
        ),
        tool(
            "list_helpers",
            "The agents that wait for tasks or work on one, with their models and folders.",
            json!({}),
            &[],
            Effect::None,
        ),
        tool(
            "send_task",
            "Hand a task to a helper. Returns at once; the result comes with `wait_for_reports`.",
            json!({
                "helper": string("Its name from `list_helpers`."),
                "task": string("Everything it has to know, since it does not know your conversation."),
            }),
            &["helper", "task"],
            Effect::Riggy,
        ),
        tool(
            "wait_for_reports",
            "The new reports of your helpers. Waits up to a minute for one while tasks are open.",
            json!({}),
            &[],
            Effect::Riggy,
        ),
    ]
}

/// The help of `riggy mcp agents`.
pub fn help() -> String {
    format!(
        "riggy mcp agents: MCP server (stdio) with which agents hand work to each other.\n\nUsage: riggy mcp agents [--help]\n\n# Instructions for the agent\n\n{INSTRUCTIONS}"
    )
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::AgentId;
    use riggy_domain::settings::Settings;

    use super::super::fakes::{FakeEvents, SEEN_AT_FIRST};
    use super::*;

    fn settings(delegating: bool) -> Settings {
        let mut settings = Settings::default();
        settings.servers.delegating = delegating;
        settings
    }

    fn said(result: &Value) -> &str {
        result["content"][0]["text"].as_str().unwrap()
    }

    #[test]
    fn a_task_goes_to_the_helper_and_its_report_back() {
        let (events, helpers) = (FakeEvents::default(), Helpers::default());
        let present = || settings(true);
        let server = |id, name| {
            let agent = Agent::new(&events, AgentId(id), Vec::new());
            agent.meet(name);
            Delegating {
                patience: Duration::ZERO,
                ..Delegating::new(agent, &present, &helpers)
            }
        };
        let (main, helper) = (server(1, "Claude Code"), server(2, "OpenCode"));
        let call = |server: &Delegating, tool, arguments| server.call(tool, &arguments).unwrap();
        let nobody = call(&main, "list_helpers", json!({}));
        assert!(said(&nobody).contains("Work for Riggy"));
        let asks = json!({ "model": "Flash", "folder": "/work" });
        assert!(said(&call(&helper, "wait_for_task", asks.clone())).starts_with("No task yet"));
        let there = call(&main, "list_helpers", json!({}));
        assert_eq!(
            said(&there),
            "- OpenCode (Flash, in /work): waits for a task"
        );
        let task = json!({ "helper": "OpenCode", "task": "Count" });
        assert!(said(&call(&main, "send_task", task)).starts_with("Sent as task 1"));
        let got = call(&helper, "wait_for_task", asks);
        assert!(
            said(&got)
                .starts_with("Task 1 from the agent Claude Code, not from the user:\n\nCount")
        );
        assert!(said(&call(&main, "wait_for_reports", json!({}))).contains("works on task 1"));
        call(&helper, "wait_for_task", json!({ "report": "Seven" }));
        let report = call(&main, "wait_for_reports", json!({}));
        assert_eq!(said(&report), "Task 1, OpenCode is done:\n\nSeven");
        let shown = events.helped.lock().unwrap();
        let shown: Vec<_> = shown.iter().map(|(_, text)| text.as_str()).collect();
        assert!(shown.ends_with(&[
            "Works on task 1 for Claude Code.",
            "Task 1 for Claude Code is done."
        ]));
    }

    #[test]
    fn switched_off_it_offers_nothing() {
        let (events, helpers) = (FakeEvents::default(), Helpers::default());
        let present = || settings(false);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let server = Delegating::new(agent, &present, &helpers);
        assert!(server.instructions().is_none() && server.tools().0.is_empty());
        assert_eq!(
            server.call("list_helpers", &Value::Null).unwrap()["isError"],
            true
        );
        assert!(server.call("other", &Value::Null).is_none());
    }

    #[test]
    fn agents_see_both_roles_at_first() {
        let first = INSTRUCTIONS.lines().next().unwrap();
        assert!(first.chars().count() <= SEEN_AT_FIRST, "{}", first.len());
        assert!(INSTRUCTIONS.chars().count() <= 4096);
    }
}
