//! Headless Agent CLI and stdio MCP server backed by `manis-service`.

mod cli;
mod mcp;

pub use cli::{try_run_from_env, try_run_from_env_status};

/// Runs the standalone CLI binary, printing usage help when invoked without a subcommand.
#[must_use]
pub fn run_standalone() -> std::process::ExitCode {
    if let Some(code) = try_run_from_env() {
        return code;
    }
    cli::run_help()
}
