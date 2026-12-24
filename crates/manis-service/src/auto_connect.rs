//! Remembers whether opening Manis should start the managed kernel.
//!
//! The choice lives in per-device local state (`cache/local-state.json`), so a user who prefers
//! a manual start keeps it across updates without leaking device preferences into portable
//! `config.jsonc` exports.

use std::path::{Path, PathBuf};

use crate::diagnostics::{LogLevel, record_event};
use crate::local_state::{LocalStateDocument, LocalStateError};

const DEFAULT_AUTO_CONNECT: bool = true;

/// Reads the saved choice, defaulting to enabled on first use.
#[must_use]
pub fn load_preference(directory: Option<&Path>) -> bool {
    directory.map_or(DEFAULT_AUTO_CONNECT, load_preference_in)
}

fn load_preference_in(directory: &Path) -> bool {
    load_bool_preference_in(
        directory,
        DEFAULT_AUTO_CONNECT,
        "auto_connect.preference.read_failed",
        |doc| doc.startup.auto_connect,
    )
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_preference_in(directory: &Path, enabled: bool) -> Result<PathBuf, LocalStateError> {
    save_bool_preference_in(directory, |doc| {
        doc.startup.auto_connect = Some(enabled);
    })
}

pub fn load_bool_preference_in(
    directory: &Path,
    default: bool,
    read_failed_event: &'static str,
    select: impl FnOnce(&LocalStateDocument) -> Option<bool>,
) -> bool {
    match crate::local_state::load(directory) {
        Ok(doc) => select(&doc).unwrap_or(default),
        Err(error) => {
            record_event(LogLevel::Warn, read_failed_event, error.to_string());
            default
        }
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn save_bool_preference_in(
    directory: &Path,
    mutate: impl FnOnce(&mut LocalStateDocument),
) -> Result<PathBuf, LocalStateError> {
    crate::local_state::update(directory, std::convert::identity, |doc| {
        mutate(doc);
        Ok(())
    })?;
    crate::local_state::local_state_path(directory)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{load_preference_in, save_preference_in};

    fn scratch(name: &str) -> PathBuf {
        let prefix = format!("manis-auto-connect-{name}-");
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        builder.tempdir().expect("scratch dir").keep()
    }

    #[test]
    fn round_trips_the_saved_choice() {
        let directory = scratch("round-trip");
        assert!(load_preference_in(&directory), "default is enabled");

        save_preference_in(&directory, false).expect("save disabled");
        assert!(!load_preference_in(&directory));

        save_preference_in(&directory, true).expect("save enabled");
        assert!(load_preference_in(&directory));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn falls_back_to_enabled_when_config_is_invalid() {
        let directory = scratch("invalid");
        let cache_dir = crate::local_state::local_state_dir(&directory).expect("local state dir");
        manis_profile::write_private_atomic(
            &cache_dir,
            crate::local_state::LOCAL_STATE_FILE_NAME,
            b"{invalid",
        )
        .expect("write invalid local state");
        assert!(load_preference_in(&directory));
        let _ = std::fs::remove_dir_all(&directory);
    }
}
