use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use crate::brand;
use crate::localization::{Language, copy};

use super::SystemProxyError;

const RECOVERY_FILE: &str = "system-proxy.recovery";
pub(super) const RECOVERY_VERSION: &str = "manis-system-proxy-v1";
pub(super) const LEGACY_RELAY_RECOVERY_VERSION: &str = "relay-system-proxy-v1";
#[cfg_attr(windows, allow(dead_code))]
const TUN_DNS_RECOVERY_FILE: &str = "tun-dns.recovery";
#[cfg_attr(windows, allow(dead_code))]
pub(super) const TUN_DNS_RECOVERY_VERSION: &str = "manis-tun-dns-v1";
#[cfg_attr(all(windows, test), allow(dead_code))]
const MAX_RECOVERY_BYTES: u64 = 1024 * 1024;

pub(super) fn recovery_version_supported(version: &str) -> bool {
    matches!(version, RECOVERY_VERSION | LEGACY_RELAY_RECOVERY_VERSION)
}

fn recovery_snapshot_path(language: Language) -> Result<PathBuf, SystemProxyError> {
    brand::data_dir()
        .map(|directory| directory.join(RECOVERY_FILE))
        .ok_or_else(|| {
            SystemProxyError::Unavailable(
                language
                    .localized(copy::system_proxy::COULD_NOT_DETERMINE_MANIS_DATA_DIRECTORY_FOR_SYSTEM_PROXY_RECOVERY)
                    .to_owned(),
            )
        })
}

#[cfg_attr(windows, allow(dead_code))]
fn tun_dns_recovery_snapshot_path(language: Language) -> Result<PathBuf, SystemProxyError> {
    brand::data_dir()
        .map(|directory| directory.join(TUN_DNS_RECOVERY_FILE))
        .ok_or_else(|| {
            SystemProxyError::Unavailable(
                language
                    .localized(copy::system_proxy::COULD_NOT_DETERMINE_MANIS_DATA_DIRECTORY_FOR_TUN_DNS_RECOVERY)
                    .to_owned(),
            )
        })
}

#[cfg(all(any(target_os = "macos", target_os = "linux"), not(test)))]
pub(super) fn read_tun_dns_recovery_snapshot(
    language: Language,
) -> Result<Option<String>, SystemProxyError> {
    let path = tun_dns_recovery_snapshot_path(language)?;
    read_recovery_snapshot_at(&path, language)
}

#[cfg_attr(windows, allow(dead_code))]
pub(super) fn write_tun_dns_recovery_snapshot(
    contents: &str,
    language: Language,
) -> Result<(), SystemProxyError> {
    let path = tun_dns_recovery_snapshot_path(language)?;
    write_recovery_snapshot_at(&path, contents, language)
}

#[cfg_attr(windows, allow(dead_code))]
pub(super) fn delete_tun_dns_recovery_snapshot(language: Language) -> Result<(), SystemProxyError> {
    let path = tun_dns_recovery_snapshot_path(language)?;
    delete_recovery_snapshot_at(&path, language)
}

#[cfg(any(
    all(target_os = "linux", not(test)),
    all(target_os = "windows", not(test)),
    all(target_os = "macos", not(test))
))]
pub(super) fn read_recovery_snapshot(
    language: Language,
) -> Result<Option<String>, SystemProxyError> {
    let path = recovery_snapshot_path(language)?;
    read_recovery_snapshot_at(&path, language)
}

#[cfg_attr(all(windows, test), allow(dead_code))]
pub(super) fn read_recovery_snapshot_at(
    path: &Path,
    language: Language,
) -> Result<Option<String>, SystemProxyError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_error) => return Err(recovery_read_error(language)),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_RECOVERY_BYTES
    {
        return Err(recovery_read_error(language));
    }
    #[cfg(unix)]
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(recovery_read_error(language));
    }
    let file = fs::File::open(path).map_err(|_error| recovery_read_error(language))?;
    let mut contents = String::new();
    file.take(MAX_RECOVERY_BYTES + 1)
        .read_to_string(&mut contents)
        .map_err(|_error| recovery_read_error(language))?;
    if contents.len() as u64 > MAX_RECOVERY_BYTES {
        return Err(recovery_read_error(language));
    }
    Ok(Some(contents))
}

#[cfg_attr(all(windows, test), allow(dead_code))]
fn recovery_read_error(language: Language) -> SystemProxyError {
    SystemProxyError::CommandFailed(
        language
            .localized(
                copy::system_proxy::COULD_NOT_SAFELY_READ_MANIS_SYSTEM_PROXY_RECOVERY_SNAPSHOT,
            )
            .to_owned(),
    )
}

pub(super) fn write_recovery_snapshot(
    contents: &str,
    language: Language,
) -> Result<(), SystemProxyError> {
    let path = recovery_snapshot_path(language)?;
    write_recovery_snapshot_at(&path, contents, language)
}

pub(super) fn write_recovery_snapshot_at(
    path: &Path,
    contents: &str,
    language: Language,
) -> Result<(), SystemProxyError> {
    let Some(directory) = path.parent() else {
        return Err(SystemProxyError::Unavailable(
            language
                .localized(
                    copy::system_proxy::COULD_NOT_DETERMINE_MANIS_SYSTEM_PROXY_RECOVERY_DIRECTORY,
                )
                .to_owned(),
        ));
    };
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(RECOVERY_FILE);
    manis_profile::write_private_atomic(directory, file_name, contents.as_bytes()).map_err(
        |_error| {
            SystemProxyError::CommandFailed(
                language
                    .localized(
                        copy::system_proxy::COULD_NOT_WRITE_MANIS_SYSTEM_PROXY_RECOVERY_SNAPSHOT,
                    )
                    .to_owned(),
            )
        },
    )?;
    Ok(())
}

pub(super) fn delete_recovery_snapshot(language: Language) -> Result<(), SystemProxyError> {
    let path = recovery_snapshot_path(language)?;
    delete_recovery_snapshot_at(&path, language)
}

pub(super) fn delete_recovery_snapshot_at(
    path: &Path,
    language: Language,
) -> Result<(), SystemProxyError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_error) => Err(SystemProxyError::CommandFailed(
            language
                .localized(
                    copy::system_proxy::COULD_NOT_REMOVE_MANIS_SYSTEM_PROXY_RECOVERY_SNAPSHOT,
                )
                .to_owned(),
        )),
    }
}

pub(super) fn rollback_failed_message(language: Language) -> SystemProxyError {
    SystemProxyError::CommandFailed(
        language
            .localized(
                copy::system_proxy::COULD_NOT_APPLY_THE_SYSTEM_PROXY_OR_RESTORE_EVERY_PREVIOUS,
            )
            .to_owned(),
    )
}

pub(super) fn encode_string(value: &str) -> String {
    hex::encode(value.as_bytes())
}

#[cfg_attr(all(windows, test), allow(dead_code))]
pub(super) fn decode_string(value: &str) -> Option<String> {
    let bytes = hex::decode(value).ok()?;
    String::from_utf8(bytes).ok()
}
