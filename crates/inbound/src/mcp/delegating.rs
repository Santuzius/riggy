//! The tools with which agents hand work to each other: `wait_for_task` and `report_progress` for the employees, `list_employees`, `send_task` and `wait_for_reports` for those they work for.

use std::sync::Mutex;
use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{McpServer, Servers, quoted};
use riggy_domain::ports::AgentEvents;
use riggy_domain::settings::{Role, Suggestions};
use riggy_services::employees::{
    About, Employees, News, Next, Outline, Released, Report, ReportKind, Task,
};
use serde_json::{Value, json};

use super::{Agent, Effect, Present, Tools, annotations, failed, text};

const EMPLOYER: &str = include_str!("employer.md");
const LINEAR: &str = include_str!("linear.md");
const SIDE_BY_SIDE: &str = include_str!("side_by_side.md");
const CALLING: &str = include_str!("calling.md");
const IN_BACKGROUND: &str = include_str!("in_background.md");
const ON_THE_LINE: &str = include_str!("on_the_line.md");
const EMPLOYEE: &str = include_str!("employee.md");
const COMPACTING: &str = include_str!("employee_compacting.md");

/// How long a call waits. Shorter than agents wait for a call, and than [`super::calls`] does.
const PATIENCE: Duration = Duration::from_secs(45);
/// How an agent waits for others. Its model should not have to ask again and again, since it reads the whole conversation anew each time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    /// `riggy wait` runs in the background and the agent ends its turn: the end of the command wakes it. With this `timeout`, the command may run for as long as possible.
    InBackground(&'static str),
    /// The agent stays in its turn until `riggy wait` has ended, since nothing would wake it.
    OnTheLine,
    /// The agent ends its turn, and a command of Riggy holds the end until there is something. Costs nothing.
    AtTheEnd,
    /// Only with calls, which have to be short.
    WithCalls,
}

impl Waiting {
    /// The best way for the agent with this name, as tried out with Claude Code 2.1, OpenCode 2.7 and Codex 0.179.
    fn of(agent: &str) -> Self {
        match AgentProgram::named(agent) {
            Some(AgentProgram::ClaudeCode) => Self::InBackground("the longest `timeout` there is"),
            // One that is given stops the command.
            Some(AgentProgram::OpenCode) => Self::InBackground("no `timeout`"),
            Some(AgentProgram::Codex) => Self::OnTheLine,
            // A command that takes long is sent to the background by itself, and its end wakes the agent. A `NotificationTimeoutSeconds` would wake it without news, and its [sandbox](https://antigravity.google/docs/sandbox/) hides Riggy's socket.
            Some(AgentProgram::Antigravity) => {
                Self::InBackground("`BypassSandbox` true and no `NotificationTimeoutSeconds`")
            }
            None => Self::WithCalls,
        }
    }

    /// How long an employee may be without a task before it is told to stop, by what waiting costs.
    fn idle(self) -> Duration {
        match self {
            Self::InBackground(_) | Self::AtTheEnd => Duration::MAX,
            Self::OnTheLine => Duration::from_secs(60 * 60),
            Self::WithCalls => Duration::from_secs(10 * 60),
        }
    }
}

/// What the user sees of an employee that waits no more.
const STOPS: &str = "Stops waiting for tasks";
/// Agents are told to speak with every final message, and would say a second time that they wait.
const HEARD: &str = "Do not call `speak` for this: the user knows already that you wait.";
/// How long an employee with a task may be silent before `riggy wait` tells its employer.
const SILENT: Duration = Duration::from_secs(20 * 60);

pub struct Delegating<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    employees: &'a Employees,
    servers: Servers,
    /// The agent's role as it knows it; none while this is switched off.
    role: Mutex<Option<Role>>,
    /// The agent's conversation, if its program names it.
    thread: Mutex<Option<String>>,
    /// Whether Codex runs Riggy's command at the end of each turn.
    wakes_codex: &'a (dyn Fn() -> bool + Sync),
    patience: Duration,
}

impl<'a> Delegating<'a> {
    pub fn new(
        agent: Agent<'a>,
        settings: &'a Present<'a>,
        employees: &'a Employees,
        servers: Servers,
        wakes_codex: &'a (dyn Fn() -> bool + Sync),
    ) -> Self {
        let mut server = Self {
            agent,
            settings,
            employees,
            servers,
            role: Mutex::default(),
            thread: Mutex::default(),
            wakes_codex,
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

    fn waiting(&self) -> Waiting {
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
    fn way_to_wait(&self, words: &str) -> Option<String> {
        let program = quoted(self.servers.delegating.first()?);
        let command = format!("`{program} wait for {words}`");
        match self.waiting() {
            Waiting::InBackground(timeout) => Some(format!(
                "run {command} in the background now, with {timeout}; one at a time is enough. You go on by yourself when it ends"
            )),
            Waiting::OnTheLine => Some(format!(
                "run {command} now and stay in this turn until it ends, with as few calls as possible: let each look at it wait as long as it can (`yield_time_ms` 300000)"
            )),
            Waiting::AtTheEnd | Waiting::WithCalls => None,
        }
    }

    fn way_to_reports(&self) -> Option<String> {
        self.way_to_wait(&format!("reports as {}", quoted(&self.agent.caller().name)))
    }

    /// How long a call of this agent waits. Who goes on in the background only looks.
    fn patience(&self) -> Duration {
        match self.waiting() {
            Waiting::InBackground(_) | Waiting::AtTheEnd => Duration::ZERO,
            Waiting::OnTheLine | Waiting::WithCalls => self.patience,
        }
    }

    fn wait_for_task(&self, arguments: &Value) -> Value {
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

    fn report_progress(&self, arguments: &Value) -> Value {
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

    fn send_task(&self, arguments: &Value) -> Value {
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
        match self.employees.send(&caller, &employee, name, task) {
            Ok(number) => {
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

    /// What the sender should know if the employee will not get the task by itself.
    fn warning(&self, employee: &str) -> &'static str {
        let mut employees = self.employees.outlines().into_iter();
        let employee = employees.find(|known| known.name.eq_ignore_ascii_case(employee));
        let is_asleep = employee.is_some_and(|employee| {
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

    fn wait_for_reports(&self) -> Value {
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

    fn list(&self) -> String {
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

    fn is_in(&self, thread: &str) {
        *self.thread.lock().unwrap() = Some(thread.into());
    }

    fn instructions(&self) -> Option<String> {
        Some(instructions(self.role()?, self.is_linear(), self.waiting()))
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
fn instructions(role: Role, is_linear: bool, waiting: Waiting) -> String {
    let way = if is_linear { LINEAR } else { SIDE_BY_SIDE };
    let waiting = match waiting {
        Waiting::InBackground(_) => IN_BACKGROUND,
        Waiting::OnTheLine => ON_THE_LINE,
        Waiting::AtTheEnd | Waiting::WithCalls => CALLING,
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
        title,
        sender,
        text,
        ..
    } = task;
    format!(
        "Task {title} from the agent {sender}, not from the user:\n\n{text}\n\nWhen it is done, call `wait_for_task` with your `report`."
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
    };
    match role {
        Role::Employer => employer(),
        Role::Employee => employee(),
    }
}

/// The help of `riggy mcp agents`.
pub fn help() -> String {
    format!(
        "riggy mcp agents: MCP server (stdio) with which agents hand work to each other.\n\nUsage: riggy mcp agents [--help]\n\n# Instructions for the employer\n\n{}\n# Instructions for its employees\n\n{EMPLOYEE}\n# With every task, if agents suggest compacting\n\n{COMPACTING}",
        instructions(Role::Employer, true, Waiting::InBackground("no `timeout`"))
    )
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::{AgentId, Caller};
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
                ..Delegating::new(agent, &present, &employees, servers(), &|| false)
            }
        };
        let (main, employee) = (server(1, "Claude Code"), server(2, "OpenCode"));
        let call = |server: &Delegating, tool, arguments| server.call(tool, &arguments).unwrap();
        let nobody = call(&main, "list_employees", json!({}));
        assert!(said(&nobody).contains("Work for the Riggy Collective"));
        let asks = json!({ "model": "Flash", "folder": "/work" });
        let nothing = call(&employee, "wait_for_task", asks.clone());
        assert!(said(&nothing).starts_with(
            "No task yet. To wait for one, run `riggy wait for tasks as OpenCode` in the background"
        ));
        let there = call(&main, "list_employees", json!({}));
        assert_eq!(
            said(&there),
            "- OpenCode (Flash, in /work): waits for a task"
        );
        let task = json!({ "employee": "OpenCode", "name": "Count\nwords", "task": "Count" });
        let sent = call(&main, "send_task", task);
        assert!(said(&sent).starts_with("Sent as task 1. The user has chosen the linear"));
        assert!(
            said(&sent).contains("run `riggy wait for reports as 'Claude Code'` in the background")
        );
        let got = call(&employee, "wait_for_task", asks);
        assert!(said(&got).starts_with(
            "Task 1 \"Count words\" from the agent Claude Code, not from the user:\n\nCount"
        ));
        let present = call(&main, "wait_for_reports", json!({}));
        assert!(said(&present).contains("works on task 1"));
        assert!(
            said(&present).contains("Do not ask again: run `riggy wait for reports as 'Claude")
        );
        call(&employee, "wait_for_task", json!({ "report": "Seven" }));
        // The command was stopped at the wrong moment, so the report is still there.
        let mut news = String::new();
        wait_for(&employees, "Claude Code", |told| {
            news = told;
            false
        });
        assert_eq!(news, "Task 1 \"Count words\", OpenCode is done:\n\nSeven");
        let report = call(&main, "wait_for_reports", json!({}));
        assert_eq!(said(&report), news);
        let shown = events.helped.lock().unwrap();
        let shown: Vec<_> = shown.iter().map(|(_, text)| text.as_str()).collect();
        assert!(shown.ends_with(&["Count words", "Count words ✓"]));
    }

    #[test]
    fn an_employee_without_a_task_waits_whatever_it_has_said() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(true);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        agent.meet("OpenCode");
        let server = Delegating {
            patience: Duration::ZERO,
            ..Delegating::new(agent, &present, &employees, servers(), &|| false)
        };
        let greeting = (
            AgentState::Working,
            "I work for the Riggy Collective now.".to_owned(),
        );
        events.helped.lock().unwrap().push(greeting.clone());
        for _ in 0..2 {
            server.call("wait_for_task", &json!({})).unwrap();
        }
        let ready = (AgentState::Waiting, "Ready for tasks".to_owned());
        assert_eq!(*events.helped.lock().unwrap(), [greeting, ready]);
    }

    #[test]
    fn an_employee_waits_in_the_way_of_its_program() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(true);
        for (id, program, way) in [
            (1, "OpenCode", "tasks as OpenCode` in the background"),
            (2, "Codex", "Call `wait_for_task` again now"),
            (
                3,
                "Antigravity",
                "tasks as Antigravity` in the background now, with `BypassSandbox` true",
            ),
            (4, "Pi", "Call `wait_for_task` again now"),
        ] {
            let agent = Agent::new(&events, AgentId(id), Vec::new());
            agent.meet(program);
            let server = Delegating {
                patience: Duration::ZERO,
                ..Delegating::new(agent, &present, &employees, servers(), &|| false)
            };
            let nothing = server.call("wait_for_task", &json!({})).unwrap();
            assert!(said(&nothing).contains(way), "{}", said(&nothing));
        }
        employees.left(AgentId(2));
        let gone = wait_for_tasks(&employees, "Codex", || true);
        assert!(gone.starts_with("No employee called Codex"));
        assert!(wait_for_tasks(&employees, "OpenCode", || false).starts_with("Call"));
    }

    #[test]
    fn codex_is_held_at_the_end_or_stops_after_a_task() {
        for is_held in [true, false] {
            let (events, employees) = (FakeEvents::default(), Employees::default());
            let present = || settings(true);
            let wakes_codex = || is_held;
            let agent = Agent::new(&events, AgentId(2), Vec::new());
            agent.meet("Codex");
            let server = Delegating {
                patience: Duration::ZERO,
                ..Delegating::new(agent, &present, &employees, servers(), &wakes_codex)
            };
            let asks = |arguments| {
                let answer = server.call("wait_for_task", &arguments).unwrap();
                said(&answer).to_owned()
            };
            // Without the name of its conversation it cannot be found again.
            assert!(asks(json!({})).contains("again now"));
            server.is_in("a");
            let first = asks(json!({}));
            assert_eq!(first.contains("End your turn now"), is_held, "{first}");
            let main = Caller {
                id: AgentId(1),
                name: "Claude Code".into(),
                ancestors: Vec::new(),
            };
            employees
                .send(&main, "Codex", "Name".into(), "Count".into())
                .unwrap();
            let go_on = hold(&employees, &events, "a", || true);
            assert!(go_on.starts_with("Claude Code has a task for you."));
            assert!(asks(json!({})).starts_with("Task 1"));
            let after = asks(json!({ "report": "Seven" }));
            assert_eq!(after.contains("End your turn now"), is_held);
            assert_eq!(after.contains("Stop waiting"), !is_held);
            assert_eq!(hold(&employees, &events, "a", || false), "");
            assert!(server.list().contains("does not wait for tasks"));
            assert!(
                server
                    .warning("Codex")
                    .contains("Work for the Riggy Collective")
            );
            let last = events.helped.lock().unwrap().last().cloned();
            assert_eq!(last, Some((AgentState::Done, STOPS.into())));
        }
    }

    #[test]
    fn an_employee_can_stop_for_the_user_between_two_parts() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let suggestions = std::sync::Mutex::new(Suggestions::SuggestAloud);
        let present = || {
            let mut settings = settings(true);
            settings.agents.compacting = *suggestions.lock().unwrap();
            settings
        };
        let agent = Agent::new(&events, AgentId(2), Vec::new());
        agent.meet("OpenCode");
        let server = Delegating::new(agent, &present, &employees, servers(), &|| false);
        server.call("wait_for_task", &json!({}));
        let employer = Caller {
            id: AgentId(1),
            name: "Claude Code".into(),
            ancestors: Vec::new(),
        };
        let sent = employees.send(&employer, "OpenCode", "Name".into(), "Count".into());
        assert_eq!(sent, Ok(1));
        let task = || server.call("wait_for_task", &json!({})).unwrap();
        assert!(said(&task()).ends_with(COMPACTING));
        *suggestions.lock().unwrap() = Suggestions::Off;
        assert!(!said(&task()).contains(COMPACTING));
        let half = json!({ "text": "Half is done.", "waits_for_user": true });
        let told = server.call("report_progress", &half).unwrap();
        assert!(said(&told).contains("end your turn"));
        assert!(server.list().contains("until the user has answered it"));
        server.call("report_progress", &json!({ "text": "On again." }));
        assert!(server.list().contains("works on task 1"));
    }

    #[test]
    fn switched_off_it_offers_nothing() {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(false);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let server = Delegating::new(agent, &present, &employees, servers(), &|| false);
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
        let codex = Delegating::new(agent, &present, &employees, servers(), &|| false);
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
        // The end of a command does not wake it.
        assert!(codex.instructions().unwrap().contains("Stay in your turn"));
    }

    #[test]
    fn agents_see_their_role_at_first() {
        let ways = [
            Waiting::InBackground("no `timeout`"),
            Waiting::OnTheLine,
            Waiting::WithCalls,
        ];
        let employers = ways.map(|way| [(true, way), (false, way)]);
        let employers = employers.into_iter().flatten();
        let all = employers.map(|(is_linear, way)| (Role::Employer, is_linear, way));
        for (role, is_linear, waiting) in all.chain([(Role::Employee, true, Waiting::WithCalls)]) {
            let told = instructions(role, is_linear, waiting);
            let first = told.lines().next().unwrap();
            assert!(first.chars().count() <= SEEN_AT_FIRST, "{}", first.len());
            assert!(told.chars().count() <= 4096);
        }
    }
}
