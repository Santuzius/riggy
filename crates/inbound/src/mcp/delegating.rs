//! The tools with which agents hand work to each other: `wait_for_task` and `report_progress` for the employees, `list_employees`, `send_task` and `wait_for_reports` for those they work for.

use std::sync::Mutex;
use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{McpServer, Servers, quoted};
use riggy_domain::settings::Role;
use riggy_services::employees::{About, Employees, News, Next, Outline, Report, ReportKind, Task};
use serde_json::{Value, json};

use super::{Agent, Effect, Present, Tools, annotations, failed, text};

const EMPLOYER: &str = include_str!("employer.md");
const LINEAR: &str = include_str!("linear.md");
const SIDE_BY_SIDE: &str = include_str!("side_by_side.md");
const CALLING: &str = include_str!("calling.md");
const IN_BACKGROUND: &str = include_str!("in_background.md");
const EMPLOYEE: &str = include_str!("employee.md");

/// How long a call waits. Shorter than agents wait for a call, and than [`super::calls`] does.
const PATIENCE: Duration = Duration::from_secs(45);
/// How long an employee may ask for tasks in vain before it is told to stop, since its model reads the whole conversation again each time.
const IDLE: Duration = Duration::from_secs(10 * 60);

/// How long an employee with a task may be silent before `riggy wait` tells its employer.
const SILENT: Duration = Duration::from_secs(20 * 60);

pub struct Delegating<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    employees: &'a Employees,
    servers: Servers,
    /// The agent's role as it knows it; none while this is switched off.
    role: Mutex<Option<Role>>,
    patience: Duration,
}

impl<'a> Delegating<'a> {
    pub fn new(
        agent: Agent<'a>,
        settings: &'a Present<'a>,
        employees: &'a Employees,
        servers: Servers,
    ) -> Self {
        let mut server = Self {
            agent,
            settings,
            employees,
            servers,
            role: Mutex::default(),
            patience: PATIENCE,
        };
        server.role = Mutex::new(server.role());
        server
    }

    /// The agent's role by the present settings; none if this is switched off.
    fn role(&self) -> Option<Role> {
        let settings = (self.settings)();
        let role = settings.agents.role(&self.agent.caller().name);
        settings.servers.delegating.then_some(role)
    }

    fn is_linear(&self) -> bool {
        (self.settings)().agents.linear
    }

    /// The command that waits for reports in the background, if the agent goes on by itself when one ends. Claude Code does, also in Zed; the others are not tried out.
    fn wait_command(&self) -> Option<String> {
        let name = self.agent.caller().name;
        let wakes = AgentProgram::named(&name) == Some(AgentProgram::ClaudeCode);
        let program = self.servers.delegating.first().filter(|_| wakes)?;
        Some(format!("{} wait for {}", quoted(program), quoted(&name)))
    }

    fn wait_for_task(&self, arguments: &Value) -> Value {
        let about = About {
            model: written(arguments, "model").unwrap_or_default(),
            folder: written(arguments, "folder").unwrap_or_default(),
        };
        let report = written(arguments, "report");
        let caller = self.agent.caller();
        let shows = |state, text| self.agent.events.helps(&caller, state, text);
        let said = self.agent.events.last_said(&caller).map(|said| said.state);
        match self.employees.task(caller.id) {
            Some(Task { number, sender, .. }) if report.is_some() => {
                let done = format!("Task {number} for {sender} is done.");
                shows(AgentState::Waiting, done);
            }
            Some(_) => {}
            // Agents like to tell the user that they are working, and then wait.
            None if said != Some(AgentState::Waiting) => {
                shows(AgentState::Waiting, "Ready for tasks.".into());
            }
            None => {}
        }
        let next = self.employees.next(&caller, about, report, self.patience);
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
        match self.employees.progress(self.agent.caller().id, said) {
            Ok(0) => text("Delivered. Go on."),
            Ok(_) => text("Delivered. Go on; more tasks wait for you after this one."),
            Err(reason) => failed(format!("{reason}.")),
        }
    }

    fn send_task(&self, arguments: &Value) -> Value {
        let (Some(employee), Some(task)) =
            (written(arguments, "employee"), written(arguments, "task"))
        else {
            return failed("`employee` and `task` are needed.");
        };
        match self.employees.send(&self.agent.caller(), &employee, task) {
            Ok(number) => {
                let next = match (self.wait_command(), self.is_linear()) {
                    (Some(command), true) => format!(
                        "The user has chosen the linear workflow: run `{command}` in the background now, do nothing else and end your turn. You go on when it ends, with the report."
                    ),
                    (Some(command), false) => format!(
                        "Run `{command}` in the background now, unless it still runs. It ends with the report."
                    ),
                    (None, true) => "The user has chosen the linear workflow: do nothing else now and call `wait_for_reports` until the task is done.".into(),
                    (None, false) => "Get the result with `wait_for_reports`.".into(),
                };
                let warning = self.warning(&employee);
                text(format!("Sent as task {number}. {next}{warning}"))
            }
            Err(reason) => failed(format!("{reason}.")),
        }
    }

    /// What the sender should know if the employee will not get the task by itself.
    fn warning(&self, employee: &str) -> &'static str {
        let mut employees = self.employees.outlines().into_iter();
        let employee = employees.find(|known| known.name.eq_ignore_ascii_case(employee));
        let is_asleep = employee.is_some_and(|employee| {
            !employee.waits && employee.task.is_none() && employee.silence > ASLEEP
        });
        if is_asleep {
            " This employee does not wait for tasks at the moment: ask the user to write \"Go on working for Riggy\" to it."
        } else {
            ""
        }
    }

    fn wait_for_reports(&self) -> Value {
        let id = self.agent.caller().id;
        // Who can wait in the background only looks here.
        let patience = self
            .wait_command()
            .map_or(self.patience, |_| Duration::ZERO);
        let reports = self.employees.reports(id, patience);
        if !reports.is_empty() {
            return text(all_reported(&reports));
        }
        let next = match self.wait_command() {
            _ if !self.employees.work_for(id) => String::new(),
            Some(command) => format!(" Do not ask again: run `{command}` in the background, unless it still runs, and you go on when it ends."),
            None if self.is_linear() => " Call `wait_for_reports` again now, without other work and without writing anything, unless the employee is silent for long.".into(),
            None => String::new(),
        };
        let present = self.list();
        text(format!("No report yet.{next}\n\n{present}"))
    }

    fn list(&self) -> String {
        let employees = self.employees.outlines();
        if employees.is_empty() {
            return "No agent has registered as an employee. The user can start one, for example OpenCode or Codex, and write \"Work for Riggy\" to it.".into();
        }
        let lines: Vec<_> = employees.iter().map(outlined).collect();
        lines.join("\n")
    }
}

/// An employee that has not called for this long has ended its turn. Between two calls its model needs some seconds.
const ASLEEP: Duration = Duration::from_secs(30);

impl Tools for Delegating<'_> {
    const NAME: &'static str = McpServer::Delegating.name();
    const TITLE: &'static str = "Riggy's agents";
    const SIDE_BY_SIDE: bool = true;

    fn meet(&self, agent: &str) {
        if self.agent.caller().name != agent {
            self.agent.meet(agent);
            *self.role.lock().unwrap() = self.role();
        }
    }

    fn instructions(&self) -> Option<String> {
        let waits_in_background = self.wait_command().is_some();
        Some(instructions(
            self.role()?,
            self.is_linear(),
            waits_in_background,
        ))
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        (self.role().map(tools).unwrap_or_default(), false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        let (needed, call): (_, fn(&Self, &Value) -> Value) = match tool {
            "wait_for_task" => (Role::Employee, Self::wait_for_task),
            "report_progress" => (Role::Employee, Self::report_progress),
            "list_employees" => (Role::Employer, |this, _| text(this.list())),
            "send_task" => (Role::Employer, Self::send_task),
            "wait_for_reports" => (Role::Employer, |this, _| this.wait_for_reports()),
            _ => return None,
        };
        // An agent may not have noticed that the settings have changed.
        Some(match (self.role(), needed) {
            (None, _) => failed("The user has switched this off in Riggy's settings."),
            (Some(Role::Employer), Role::Employee) => failed(
                "You are the employer: you hand out tasks and take none. If the user wants it the other way round, they choose another employer in Riggy's settings, page \"Agents\".",
            ),
            (Some(Role::Employee), Role::Employer) => failed(
                "You are an employee: you do tasks and hand out none. If the user wants it the other way round, they choose you as the employer in Riggy's settings, page \"Agents\".",
            ),
            _ => call(self, arguments),
        })
    }

    fn adapt(&self) -> bool {
        let role = self.role();
        let before = std::mem::replace(&mut *self.role.lock().unwrap(), role);
        let is_other = before != role;
        if is_other {
            self.employees.left(self.agent.caller().id);
        }
        is_other
    }

    fn leave(&self) {
        self.employees.left(self.agent.caller().id);
        self.agent.leave();
    }
}

/// What an agent with this role is told.
fn instructions(role: Role, is_linear: bool, waits_in_background: bool) -> String {
    let way = if is_linear { LINEAR } else { SIDE_BY_SIDE };
    let waiting = if waits_in_background {
        IN_BACKGROUND
    } else {
        CALLING
    };
    match role {
        Role::Employer => format!("{EMPLOYER}\n{way}\n{waiting}"),
        Role::Employee => EMPLOYEE.into(),
    }
}

/// Waits until the employer with this name has to know something, and hands it over as a text. `hand_over` returns whether that has worked.
pub fn wait_for(employees: &Employees, employer: &str, hand_over: impl FnOnce(String) -> bool) {
    employees.wait_for(employer, SILENT, |news| hand_over(told(news)));
}

fn told(news: &News) -> String {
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
        about: About { model, folder },
        task,
        queued,
        waits,
        silence,
    } = employee;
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

fn tools(role: Role) -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str], effect| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": { "type": "object", "properties": properties, "required": required },
            "annotations": annotations(effect),
        })
    };
    let string = |description: &str| json!({ "type": "string", "description": description });
    let employee = || {
        vec![
            tool(
                "wait_for_task",
                "Work for another agent: registers you as its employee, delivers the report on the task you have done, and waits up to a minute for the next task.",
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
                json!({ "text": string("What it should know.") }),
                &["text"],
                Effect::Riggy,
            ),
        ]
    };
    let employer = || {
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
                "Hand a task to an employee. Returns at once; the result comes with `wait_for_reports`.",
                json!({
                    "employee": string("Its name from `list_employees`."),
                    "task": string("Everything it has to know, since it does not know your conversation."),
                }),
                &["employee", "task"],
                Effect::Riggy,
            ),
            tool(
                "wait_for_reports",
                "The new reports of your employees. May wait up to a minute for one while tasks are open.",
                json!({}),
                &[],
                Effect::Riggy,
            ),
        ]
    };
    match role {
        Role::Employer => employer(),
        Role::Employee => employee(),
    }
}

/// The help of `riggy mcp agents`.
pub fn help() -> String {
    format!(
        "riggy mcp agents: MCP server (stdio) with which agents hand work to each other.\n\nUsage: riggy mcp agents [--help]\n\n# Instructions for the employer\n\n{}\n# Instructions for its employees\n\n{EMPLOYEE}",
        instructions(Role::Employer, true, true)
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

    fn servers() -> Servers {
        Servers {
            delegating: vec!["riggy".into(), "mcp".into(), "agents".into()],
            ..Servers::default()
        }
    }

    fn said(result: &Value) -> &str {
        result["content"][0]["text"].as_str().unwrap()
    }

    #[test]
    fn a_task_goes_to_the_employee_and_its_report_back() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(true);
        let server = |id, name| {
            let agent = Agent::new(&events, AgentId(id), Vec::new());
            agent.meet(name);
            Delegating {
                patience: Duration::ZERO,
                ..Delegating::new(agent, &present, &employees, servers())
            }
        };
        let (main, employee) = (server(1, "Claude Code"), server(2, "OpenCode"));
        let call = |server: &Delegating, tool, arguments| server.call(tool, &arguments).unwrap();
        let nobody = call(&main, "list_employees", json!({}));
        assert!(said(&nobody).contains("Work for Riggy"));
        let asks = json!({ "model": "Flash", "folder": "/work" });
        assert!(said(&call(&employee, "wait_for_task", asks.clone())).starts_with("No task yet"));
        let there = call(&main, "list_employees", json!({}));
        assert_eq!(
            said(&there),
            "- OpenCode (Flash, in /work): waits for a task"
        );
        let task = json!({ "employee": "OpenCode", "task": "Count" });
        let sent = call(&main, "send_task", task);
        assert!(said(&sent).starts_with("Sent as task 1. The user has chosen the linear"));
        assert!(said(&sent).contains("run `riggy wait for 'Claude Code'` in the background"));
        let got = call(&employee, "wait_for_task", asks);
        assert!(
            said(&got)
                .starts_with("Task 1 from the agent Claude Code, not from the user:\n\nCount")
        );
        let present = call(&main, "wait_for_reports", json!({}));
        assert!(said(&present).contains("works on task 1"));
        assert!(said(&present).contains("Do not ask again: run `riggy wait for"));
        call(&employee, "wait_for_task", json!({ "report": "Seven" }));
        // The command was stopped at the wrong moment, so the report is still there.
        let mut news = String::new();
        wait_for(&employees, "Claude Code", |told| {
            news = told;
            false
        });
        assert_eq!(news, "Task 1, OpenCode is done:\n\nSeven");
        let report = call(&main, "wait_for_reports", json!({}));
        assert_eq!(said(&report), news);
        let shown = events.helped.lock().unwrap();
        let shown: Vec<_> = shown.iter().map(|(_, text)| text.as_str()).collect();
        assert!(shown.ends_with(&[
            "Works on task 1 for Claude Code.",
            "Task 1 for Claude Code is done."
        ]));
    }

    #[test]
    fn an_employee_without_a_task_waits_whatever_it_has_said() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(true);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        agent.meet("OpenCode");
        let server = Delegating {
            patience: Duration::ZERO,
            ..Delegating::new(agent, &present, &employees, servers())
        };
        let greeting = (AgentState::Working, "I work for Riggy now.".to_owned());
        events.helped.lock().unwrap().push(greeting.clone());
        for _ in 0..2 {
            server.call("wait_for_task", &json!({})).unwrap();
        }
        let ready = (AgentState::Waiting, "Ready for tasks.".to_owned());
        assert_eq!(*events.helped.lock().unwrap(), [greeting, ready]);
    }

    #[test]
    fn switched_off_it_offers_nothing() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(false);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let server = Delegating::new(agent, &present, &employees, servers());
        assert!(server.instructions().is_none() && server.tools().0.is_empty());
        assert_eq!(
            server.call("list_employees", &Value::Null).unwrap()["isError"],
            true
        );
        assert!(server.call("other", &Value::Null).is_none());
    }

    #[test]
    fn each_role_has_its_own_tools() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let employer = std::sync::Mutex::new(AgentProgram::ClaudeCode);
        let present = || {
            let mut settings = settings(true);
            settings.agents.employer = *employer.lock().unwrap();
            settings
        };
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let codex = Delegating::new(agent, &present, &employees, servers());
        codex.meet("Codex");
        let first = || codex.tools().0[0]["name"].clone();
        let is_refused = |tool| codex.call(tool, &json!({})).unwrap()["isError"] == true;
        assert_eq!(first(), "wait_for_task");
        assert!(
            codex
                .instructions()
                .unwrap()
                .starts_with("You are an employee")
        );
        assert!(is_refused("list_employees") && !codex.adapt());

        *employer.lock().unwrap() = AgentProgram::Codex;
        assert!(codex.adapt() && !codex.adapt());
        assert_eq!(first(), "list_employees");
        assert!(
            codex
                .instructions()
                .unwrap()
                .starts_with("You are the employer")
        );
        assert!(is_refused("wait_for_task") && !is_refused("list_employees"));
        // Nobody has tried out whether the end of a command wakes it.
        assert!(!codex.instructions().unwrap().contains("in the background"));
    }

    #[test]
    fn agents_see_their_role_at_first() {
        for (role, is_linear, waits_in_background) in [
            (Role::Employer, true, true),
            (Role::Employer, true, false),
            (Role::Employer, false, true),
            (Role::Employer, false, false),
            (Role::Employee, true, false),
        ] {
            let told = instructions(role, is_linear, waits_in_background);
            let first = told.lines().next().unwrap();
            assert!(first.chars().count() <= SEEN_AT_FIRST, "{}", first.len());
            assert!(told.chars().count() <= 4096);
        }
    }
}
