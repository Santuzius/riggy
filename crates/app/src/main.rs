//! The program `riggy`: chooses the adapters and starts the core or the MCP server of an agent.

use std::process::ExitCode;
use std::sync::Arc;

use riggy_domain::ports::CoreLink;
use riggy_inbound::command_line::{self, Invocation, USAGE};
use riggy_inbound::mcp::McpServer;
use riggy_inbound::socket;
use riggy_infrastructure::core_socket::CoreSocket;
use riggy_infrastructure::folders;
use riggy_services::Riggy;

fn main() -> ExitCode {
    let result = match command_line::invocation(std::env::args()) {
        Ok(Invocation::Core) => core(),
        Ok(Invocation::Mcp) => mcp_server(),
        Ok(Invocation::Help) => {
            println!("{USAGE}");
            Ok(())
        }
        Err(message) => {
            eprintln!("riggy: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("riggy: {err}");
            ExitCode::FAILURE
        }
    }
}

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn core() -> Outcome {
    let path = folders::socket();
    let listener = socket::listener(&path)
        .map_err(|err| format!("cannot listen on {}: {err}", path.display()))?;
    socket::serve(&listener, &Arc::new(Riggy::default()));
    Ok(())
}

fn mcp_server() -> Outcome {
    let connect = |client| {
        CoreSocket::connected(&folders::socket(), client)
            .map(|link| Box::new(link) as Box<dyn CoreLink>)
    };
    McpServer::new(&connect).serve(std::io::stdin().lock(), std::io::stdout())?;
    Ok(())
}
