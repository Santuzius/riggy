//! The tools with which agents hand work to each other: `wait_for_task` and `report_progress` for the employees, `list_employees`, `send_task` and `wait_for_reports` for those they work for.

mod employee;
mod employer;
#[cfg(test)]
mod tests;
mod waiting;

use std::sync::Mutex;
use std::time::Duration;

use riggy_domain::messages::{McpServer, Servers};
use riggy_domain::roles::Role;
use riggy_services::employees::Employees;
use serde_json::{Value, json};

use crate::mcp::{Agent, Effect, Present, Tools, annotations, failed, text};
use employee::{COMPACTING, EMPLOYEE};
use waiting::{PATIENCE, Waiting};

pub use waiting::{hold, wait_for, wait_for_tasks};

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
}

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
                "You are the employer: you hand out tasks and take none. If the user wants it the other way round, they choose another employer in Riggy's settings, under \"MCP servers\" on the tab \"Teamwork\".",
            ),
            (Some(Role::Employee), Role::Employer) => failed(
                "You are an employee: you do tasks and hand out none. If the user wants it the other way round, they choose you as the employer in Riggy's settings, under \"MCP servers\" on the tab \"Teamwork\".",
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
    match role {
        Role::Employer => employer::instructions(is_linear, waiting),
        Role::Employee => EMPLOYEE.into(),
    }
}

/// The argument with this name, if there is something in it.
fn written(arguments: &Value, name: &str) -> Option<String> {
    let text = arguments[name].as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

fn tools(role: Role) -> Vec<Value> {
    match role {
        Role::Employer => employer::tools(),
        Role::Employee => employee::tools(),
    }
}

/// A tool as MCP describes it.
fn tool(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    effect: Effect,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
        "annotations": annotations(effect),
    })
}

/// An argument of a tool that is a text.
fn string(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

/// The help of `riggy mcp agents`.
pub fn help() -> String {
    format!(
        "riggy mcp agents: MCP server (stdio) with which agents hand work to each other.\n\nUsage: riggy mcp agents [--help]\n\n# Instructions for the employer\n\n{}\n# Instructions for its employees\n\n{EMPLOYEE}\n# With every task, if agents suggest compacting\n\n{COMPACTING}",
        instructions(
            Role::Employer,
            true,
            Waiting::InBackground("with no `timeout`")
        )
    )
}
