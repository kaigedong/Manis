use std::{fmt, io};

use thiserror::Error;

use crate::ProcessExit;

/// Errors from configuration validation and owned child lifecycle operations.
#[derive(Debug, Error)]
pub enum EngineError {
    /// A caller supplied an unsafe or incomplete managed configuration.
    #[error("{0}")]
    InvalidConfig(String),
    /// An operating-system operation failed.
    #[error("{operation}: {source}")]
    Io {
        /// Stable operation label without user secrets.
        operation: &'static str,
        /// Original standard-library error.
        #[source]
        source: io::Error,
    },
    /// The selected kernel rejected the runtime configuration.
    #[error("kernel config validation failed ({0})")]
    ValidationFailed(ProcessExit),
    /// A second start was requested while an owned child exists.
    #[error("a managed kernel child is already running")]
    AlreadyRunning,
    /// The owned child exited before its controller became ready.
    #[error("managed kernel exited before readiness ({0})")]
    ExitedEarly(ProcessExit),
    /// The owned child exited after it had become ready.
    #[error("managed kernel exited ({0})")]
    Exited(ProcessExit),
    /// The controller did not become ready within the bounded policy.
    #[error("managed kernel controller was not ready after {attempts} attempts")]
    ReadinessTimeout { attempts: usize },
}

impl fmt::Display for ProcessExit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code() {
            Some(code) => write!(formatter, "exit code {code}"),
            None => formatter.write_str("terminated by signal"),
        }
    }
}
