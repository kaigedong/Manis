use std::os::windows::process::CommandExt as _;
use std::process::Command;

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

use crate::localization::{Language, copy};

use super::{
    ProxyPorts, RECOVERY_VERSION, SystemProxyError, delete_recovery_snapshot, encode_string,
    write_recovery_snapshot,
};
#[cfg(not(test))]
use super::{decode_string, read_recovery_snapshot};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const INTERNET_SETTINGS_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WinInetSnapshot {
    enabled: Option<String>,
    server: Option<String>,
}

pub(super) fn enable(
    ports: ProxyPorts,
    language: Language,
) -> Result<WinInetSnapshot, SystemProxyError> {
    let snapshot = WinInetSnapshot {
        enabled: query_dword("ProxyEnable", language)?,
        server: query_string("ProxyServer", language)?,
    };
    write_recovery_snapshot(&encode_snapshot(&snapshot), language)?;
    let http = ports.http.or(ports.socks).expect("ports were validated");
    let socks = ports.socks.or(ports.http).expect("ports were validated");
    let apply_result = (|| {
        set_string(
            "ProxyServer",
            &format!("http=127.0.0.1:{http};https=127.0.0.1:{http};socks=127.0.0.1:{socks}"),
            language,
        )?;
        set_dword("ProxyEnable", 1, language)?;
        notify(language)
    })();
    if let Err(error) = apply_result {
        if restore(&snapshot, language).is_err() {
            return Err(super::rollback_failed_message(language));
        }
        delete_recovery_snapshot(language)?;
        return Err(error);
    }
    Ok(snapshot)
}

pub(super) fn restore(
    snapshot: &WinInetSnapshot,
    language: Language,
) -> Result<(), SystemProxyError> {
    match snapshot.server.as_deref() {
        Some(value) => set_string("ProxyServer", value, language)?,
        None => delete("ProxyServer", language)?,
    }
    match snapshot.enabled.as_deref() {
        Some(value) => {
            let parsed = parse_dword(value).ok_or_else(|| {
                SystemProxyError::CommandFailed(
                    language
                        .localized(
                            copy::system_proxy::COULD_NOT_RESTORE_WINDOWS_SYSTEM_PROXY_SETTINGS,
                        )
                        .to_owned(),
                )
            })?;
            set_dword("ProxyEnable", parsed, language)?;
        }
        None => delete("ProxyEnable", language)?,
    }
    notify(language)
}

#[cfg(not(test))]
pub(super) fn recover_stale(language: Language) -> Result<(), SystemProxyError> {
    let Some(contents) = read_recovery_snapshot(language)? else {
        return Ok(());
    };
    let snapshot = decode_snapshot(&contents).ok_or_else(|| {
        SystemProxyError::CommandFailed(
            language
                .localized(copy::system_proxy::MANIS_SYSTEM_PROXY_RECOVERY_SNAPSHOT_IS_INVALID)
                .to_owned(),
        )
    })?;
    restore(&snapshot, language)?;
    delete_recovery_snapshot(language)
}

fn encode_snapshot(snapshot: &WinInetSnapshot) -> String {
    format!(
        "{RECOVERY_VERSION}\nplatform=windows-wininet\nsnapshot\t{}\t{}\n",
        encode_optional(snapshot.enabled.as_deref()),
        encode_optional(snapshot.server.as_deref()),
    )
}

#[cfg(not(test))]
fn decode_snapshot(contents: &str) -> Option<WinInetSnapshot> {
    let mut lines = contents.lines();
    super::recovery_version_supported(lines.next()?).then_some(())?;
    (lines.next()? == "platform=windows-wininet").then_some(())?;
    let fields: Vec<_> = lines.next()?.split('\t').collect();
    if fields.len() != 3 || fields[0] != "snapshot" {
        return None;
    }
    Some(WinInetSnapshot {
        enabled: decode_optional(fields[1])?.into_option(),
        server: decode_optional(fields[2])?.into_option(),
    })
}

fn encode_optional(value: Option<&str>) -> String {
    value.map_or_else(|| "-".to_owned(), encode_string)
}

#[cfg(not(test))]
enum DecodedOptional {
    Absent,
    Present(String),
}

#[cfg(not(test))]
impl DecodedOptional {
    fn into_option(self) -> Option<String> {
        match self {
            Self::Absent => None,
            Self::Present(value) => Some(value),
        }
    }
}

#[cfg(not(test))]
fn decode_optional(value: &str) -> Option<DecodedOptional> {
    if value == "-" {
        Some(DecodedOptional::Absent)
    } else {
        decode_string(value).map(DecodedOptional::Present)
    }
}

fn open_internet_settings_read(language: Language) -> Result<Option<RegKey>, SystemProxyError> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(INTERNET_SETTINGS_SUBKEY, KEY_READ)
    {
        Ok(key) => Ok(Some(key)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(SystemProxyError::Unavailable(
            language
                .localized(copy::system_proxy::COULD_NOT_START_WINDOWS_REG)
                .to_owned(),
        )),
    }
}

fn open_internet_settings_write(language: Language) -> Result<RegKey, SystemProxyError> {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(INTERNET_SETTINGS_SUBKEY)
        .map(|(key, _)| key)
        .map_err(|_| {
            SystemProxyError::Unavailable(
                language
                    .localized(copy::system_proxy::COULD_NOT_START_WINDOWS_REG)
                    .to_owned(),
            )
        })
}

fn query_dword(name: &str, language: Language) -> Result<Option<String>, SystemProxyError> {
    let Some(key) = open_internet_settings_read(language)? else {
        return Ok(None);
    };
    match key.get_value::<u32, _>(name) {
        Ok(value) => Ok(Some(value.to_string())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(SystemProxyError::CommandFailed(
            "could not read Windows system proxy status".to_owned(),
        )),
    }
}

fn query_string(name: &str, language: Language) -> Result<Option<String>, SystemProxyError> {
    let Some(key) = open_internet_settings_read(language)? else {
        return Ok(None);
    };
    match key.get_value::<String, _>(name) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(SystemProxyError::CommandFailed(
            "could not read Windows system proxy status".to_owned(),
        )),
    }
}

fn set_string(name: &str, value: &str, language: Language) -> Result<(), SystemProxyError> {
    let key = open_internet_settings_write(language)?;
    key.set_value(name, &value).map_err(|_| {
        SystemProxyError::CommandFailed(
            language
                .localized(copy::system_proxy::COULD_NOT_WRITE_WINDOWS_SYSTEM_PROXY_SETTINGS)
                .to_owned(),
        )
    })
}

fn set_dword(name: &str, value: u32, language: Language) -> Result<(), SystemProxyError> {
    let key = open_internet_settings_write(language)?;
    key.set_value(name, &value).map_err(|_| {
        SystemProxyError::CommandFailed(
            language
                .localized(copy::system_proxy::COULD_NOT_WRITE_WINDOWS_SYSTEM_PROXY_SETTINGS)
                .to_owned(),
        )
    })
}

fn parse_dword(value: &str) -> Option<u32> {
    let trimmed = value.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        trimmed.parse::<u32>().ok()
    }
}

fn delete(name: &str, language: Language) -> Result<(), SystemProxyError> {
    let key = match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(INTERNET_SETTINGS_SUBKEY, KEY_SET_VALUE)
    {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {
            return Err(SystemProxyError::Unavailable(
                language
                    .localized(copy::system_proxy::COULD_NOT_START_WINDOWS_REG)
                    .to_owned(),
            ));
        }
    };
    match key.delete_value(name) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SystemProxyError::CommandFailed(
            language
                .localized(copy::system_proxy::COULD_NOT_RESTORE_WINDOWS_SYSTEM_PROXY_SETTINGS)
                .to_owned(),
        )),
    }
}

fn notify(language: Language) -> Result<(), SystemProxyError> {
    let script = r#"$sig='[DllImport(\"wininet.dll\")]public static extern bool InternetSetOption(IntPtr h,int o,IntPtr b,int l);';Add-Type -MemberDefinition $sig -Name Native -Namespace Manis;[Manis.Native]::InternetSetOption([IntPtr]::Zero,39,[IntPtr]::Zero,0);[Manis.Native]::InternetSetOption([IntPtr]::Zero,37,[IntPtr]::Zero,0)"#;
    let status = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|_| {
            SystemProxyError::Unavailable(
                language
                    .localized(
                        copy::system_proxy::COULD_NOT_NOTIFY_WINDOWS_THAT_PROXY_SETTINGS_CHANGED,
                    )
                    .to_owned(),
            )
        })?;
    status.success().then_some(()).ok_or_else(|| {
        SystemProxyError::CommandFailed(
            language
                .localized(
                    copy::system_proxy::WINDOWS_PROXY_WAS_WRITTEN_BUT_THE_SYSTEM_REFRESH_FAILED,
                )
                .to_owned(),
        )
    })
}
