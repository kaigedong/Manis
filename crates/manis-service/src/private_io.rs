//! Shared safe I/O helpers for private configuration, device state, and cache files.
//!
//! Centralizes symlink rejection, Unix `0o600` permission verification, `O_NOFOLLOW` opening,
//! bounded reads, and clean absolute-directory checks so security invariants cannot drift across
//! storage modules.

use std::fs;
use std::io::{self, Read as _};
use std::path::{Component, Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrivateIoError {
    UnsafePath,
    Oversized,
    InvalidUtf8,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionPolicy {
    /// Reject files readable or writable by group or others (`mode & 0o077 != 0` on Unix).
    StrictPrivate,
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn require_clean_absolute_directory(directory: &Path) -> Result<(), PrivateIoError> {
    if !directory.is_absolute()
        || !directory.components().all(|component| {
            matches!(
                component,
                Component::Prefix(_) | Component::RootDir | Component::Normal(_)
            )
        })
    {
        return Err(PrivateIoError::UnsafePath);
    }
    match fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(PrivateIoError::UnsafePath)
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(PrivateIoError::Unavailable),
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn read_private_bytes(
    path: &Path,
    max_bytes: u64,
    permissions: PermissionPolicy,
) -> Result<Option<Vec<u8>>, PrivateIoError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(PrivateIoError::Unavailable),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(PrivateIoError::UnsafePath);
    }
    if metadata.len() > max_bytes {
        return Err(PrivateIoError::Oversized);
    }
    #[cfg(unix)]
    if matches!(permissions, PermissionPolicy::StrictPrivate) {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(PrivateIoError::UnsafePath);
        }
    }
    #[cfg(not(unix))]
    let _ = permissions;

    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(path)
        .map_err(|_| PrivateIoError::Unavailable)?;
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| PrivateIoError::Unavailable)?;
    if bytes.len() as u64 > max_bytes {
        return Err(PrivateIoError::Oversized);
    }
    Ok(Some(bytes))
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn read_private_text(
    path: &Path,
    max_bytes: u64,
    permissions: PermissionPolicy,
) -> Result<Option<String>, PrivateIoError> {
    let Some(bytes) = read_private_bytes(path, max_bytes, permissions)? else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| PrivateIoError::InvalidUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_returns_none_and_clean_directory_rejects_parent_segments() {
        let dir = tempfile::Builder::new()
            .prefix("manis-private-io-")
            .tempdir()
            .expect("tempdir");
        assert_eq!(
            require_clean_absolute_directory(dir.path()),
            Ok(()),
            "clean absolute directory should pass"
        );
        assert_eq!(
            require_clean_absolute_directory(&dir.path().join("../escape")),
            Err(PrivateIoError::UnsafePath)
        );
        assert_eq!(
            read_private_text(
                &dir.path().join("absent.json"),
                1024,
                PermissionPolicy::StrictPrivate,
            ),
            Ok(None)
        );
    }

    #[cfg(unix)]
    #[test]
    fn strict_private_read_enforces_mode_size_and_symlink_checks() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::Builder::new()
            .prefix("manis-private-io-unix-")
            .tempdir()
            .expect("tempdir");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).expect("chmod dir");

        let file = dir.path().join("secret.json");
        fs::write(&file, "hello").expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("chmod 600");
        assert_eq!(
            read_private_text(&file, 16, PermissionPolicy::StrictPrivate),
            Ok(Some("hello".to_owned()))
        );
        assert_eq!(
            read_private_text(&file, 3, PermissionPolicy::StrictPrivate),
            Err(PrivateIoError::Oversized)
        );

        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("chmod 644");
        assert_eq!(
            read_private_text(&file, 16, PermissionPolicy::StrictPrivate),
            Err(PrivateIoError::UnsafePath)
        );

        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        assert_eq!(
            read_private_text(&link, 16, PermissionPolicy::StrictPrivate),
            Err(PrivateIoError::UnsafePath)
        );
    }
}
