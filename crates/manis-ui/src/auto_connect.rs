//! Remembers whether opening Manis should start the managed kernel.
//!
//! The choice lives in `config.jsonc` next to the other startup preferences, so a user who prefers
//! a manual start keeps it across updates and a fresh install gets the familiar client behaviour:
//! open the app and the proxy is already running.

use std::path::{Path, PathBuf};

use crate::config_jsonc::{ConfigDocument, ConfigError};
use crate::diagnostics::{LogLevel, record_event};

const DEFAULT_AUTO_CONNECT: bool = true;

/// Reads the saved choice, defaulting to enabled on first use.
#[must_use]
pub(crate) fn load_preference(directory: Option<&Path>) -> bool {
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

pub(crate) fn save_preference_in(directory: &Path, enabled: bool) -> Result<PathBuf, ConfigError> {
    save_bool_preference_in(directory, |doc| {
        doc.startup.auto_connect = Some(enabled);
    })
}

pub(crate) fn load_bool_preference_in(
    directory: &Path,
    default: bool,
    read_failed_event: &'static str,
    select: impl FnOnce(&ConfigDocument) -> Option<bool>,
) -> bool {
    match crate::config_jsonc::load(directory) {
        Ok(doc) => select(&doc).unwrap_or(default),
        Err(error) => {
            record_event(LogLevel::Warn, read_failed_event, error.to_string());
            default
        }
    }
}

pub(crate) fn save_bool_preference_in(
    directory: &Path,
    mutate: impl FnOnce(&mut ConfigDocument),
) -> Result<PathBuf, ConfigError> {
    crate::config_jsonc::update(directory, std::convert::identity, |doc| {
        mutate(doc);
        Ok(())
    })?;
    crate::config_jsonc::config_path(directory)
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
        manis_profile::write_private_atomic(
            &directory,
            crate::config_jsonc::CONFIG_FILE_NAME,
            b"{invalid",
        )
        .expect("write invalid config");
        assert!(load_preference_in(&directory));
        let _ = std::fs::remove_dir_all(&directory);
    }
}
