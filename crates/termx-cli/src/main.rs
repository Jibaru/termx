//! The command line of termx, one program with three uses:
//!
//! - `termx-cli hook`, which the hooks of the termx plugin for Claude Code
//!   run: it reads the event Claude Code reports on its standard input and
//!   passes the little termx needs on to the termx it runs in (see
//!   `termx_protocol::hook`). Whatever happens it prints nothing and exits
//!   0, so that it can never disturb Claude Code. It is dispatched before
//!   anything else is parsed, to start in a few milliseconds.
//! - `termx`, for people and scripts: the plugin puts it on the `PATH` of
//!   the Bash tool of Claude Code as `termx` (see `commands`).
//! - `termx-cli mcp`, the MCP server Claude Code starts through the plugin
//!   (see `mcp`).
//!
//! Run without a command, the program says how to use it on its standard
//! error only when that is a terminal, and exits 0: an older Claude Code
//! that ran it without its argument must not see a failure either.

mod cli;
mod commands;
mod connect;
mod mcp;

use std::io::IsTerminal;
use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    match first.as_deref().and_then(|arg| arg.to_str()) {
        Some("hook") => {
            let _ = termx_protocol::hook::run(
                |name| std::env::var(name).ok(),
                std::io::stdin(),
                termx_protocol::parent::claude_process,
            );
            return ExitCode::SUCCESS;
        }
        Some("mcp") => {
            let env = |name: &str| std::env::var(name).ok();
            let stdin = std::io::stdin().lock();
            let stdout = std::io::stdout().lock();
            return match mcp::serve(stdin, stdout, &env) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        None => {
            if std::io::stderr().is_terminal() {
                let _ = cli::Cli::try_parse_from(["termx", "--help"]).map_err(|help| help.print());
            }
            return ExitCode::SUCCESS;
        }
        Some(_) => {}
    }
    let cli = match cli::Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            return ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2));
        }
    };
    let env = |name: &str| std::env::var(name).ok();
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    let mut io = commands::Io {
        env: &env,
        out: &mut out,
        err: &mut err,
        cwd: std::env::current_dir().ok(),
        // No configuration file outside termx yet: the configuration
        // system of termx is not part of this build.
        direct: None,
    };
    let outcome = commands::run(cli, &mut io);
    ExitCode::from(outcome.status)
}
