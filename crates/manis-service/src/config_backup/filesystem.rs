use std::fs;
use std::path::{Path, PathBuf};

use crate::private_io::{self, PrivateIoError};

use super::{BACKUP_DIRECTORY_NAME, BackupError};

pub(super) fn backup_current_store(directory: &Path, backup_dir: &Path) -> Result<(), BackupError> {
    require_clean_absolute_path(directory)?;
    require_clean_absolute_path(backup_dir)?;
    let source = crate::config_jsonc::read_source(directory)?;
    manis_profile::write_private_atomic(backup_dir, "previous.jsonc", source.as_bytes())
        .map(|_| ())
        .map_err(|_| BackupError::Unavailable)
}

pub(super) fn create_backup_dir(directory: &Path) -> Result<PathBuf, BackupError> {
    let root = backup_root(directory);
    require_clean_absolute_path(&root)?;
    fs::create_dir_all(&root).map_err(|_| BackupError::Unavailable)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
            .map_err(|_| BackupError::Unavailable)?;
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix("backup-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .tempdir_in(&root)
        .map_err(|_| BackupError::Unavailable)?;
    Ok(dir.keep())
}

pub(super) fn backup_root(configuration_directory: &Path) -> PathBuf {
    crate::brand::data_subdir_for_config(configuration_directory, BACKUP_DIRECTORY_NAME)
}

pub(super) fn require_clean_absolute_path(path: &Path) -> Result<(), BackupError> {
    private_io::require_clean_absolute_directory(path).map_err(|error| match error {
        PrivateIoError::UnsafePath => BackupError::UnsafePath,
        PrivateIoError::Oversized => BackupError::Oversized,
        PrivateIoError::InvalidUtf8 => BackupError::InvalidFormat,
        PrivateIoError::Unavailable => BackupError::Unavailable,
    })
}
