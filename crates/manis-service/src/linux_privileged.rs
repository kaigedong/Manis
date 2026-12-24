use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;
use std::time::Duration;

use manis_engine::CommandSpec;

use crate::diagnostics::{LogLevel, record_event};

const PKEXEC: &str = "/usr/bin/pkexec";
const GETCAP: &str = "/usr/bin/getcap";
const TUN_DNS_HELPER: &str = "/usr/lib/manis/manis-linux-helper";
const STALE_CORE_TERM_ATTEMPTS: usize = 30;
const STALE_CORE_KILL_ATTEMPTS: usize = 10;
const STALE_CORE_POLL_DELAY: Duration = Duration::from_millis(25);

#[derive(Debug)]
pub enum LinuxPrivilegeError {
    PackagedCoreUnavailable,
    UnsafePackagedCore,
    Inspect(std::io::Error),
    Authorization(std::io::Error),
    AuthorizationCanceled,
    VerificationFailed,
    DnsHelperUnavailable,
    UnsafeDnsHelper,
    TunInterfaceUnavailable,
    DnsHelperFailed(Option<i32>),
}

impl fmt::Display for LinuxPrivilegeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PackagedCoreUnavailable => formatter.write_str(
                "Linux TUN requires the packaged Manis routing core; reinstall manis-bin",
            ),
            Self::UnsafePackagedCore => formatter.write_str(
                "Linux TUN refused a packaged routing core that is not safely owned by root",
            ),
            Self::Inspect(error) => {
                write!(formatter, "TUN capabilities could not be inspected: {error}")
            }
            Self::Authorization(error) => {
                write!(formatter, "Linux TUN authorization could not be started: {error}")
            }
            Self::AuthorizationCanceled => {
                formatter.write_str("Linux TUN authorization was canceled")
            }
            Self::VerificationFailed => formatter.write_str(
                "the packaged routing core lacks Linux TUN capabilities; reinstall or upgrade manis-bin",
            ),
            Self::DnsHelperUnavailable => formatter.write_str(
                "Linux TUN DNS requires the packaged Manis helper; reinstall or upgrade manis-bin",
            ),
            Self::UnsafeDnsHelper => formatter
                .write_str("Linux TUN DNS refused a helper that is not safely owned by root"),
            Self::TunInterfaceUnavailable => formatter.write_str(
                "the routing core did not create the expected Linux TUN interface for DNS routing",
            ),
            Self::DnsHelperFailed(code) => write!(
                formatter,
                "the packaged Linux TUN DNS helper failed{}",
                code.map_or_else(String::new, |code| format!(" (exit code {code})"))
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TunDnsHelperAction {
    Install,
    Restore,
}

impl TunDnsHelperAction {
    const fn argument(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Restore => "restore",
        }
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn ensure_tun_capabilities() -> Result<PathBuf, LinuxPrivilegeError> {
    let binary = packaged_tun_core()?;
    if inspect_tun_capabilities(&binary)? {
        return Ok(binary);
    }
    Err(LinuxPrivilegeError::VerificationFailed)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn install_tun_dns() -> Result<(), LinuxPrivilegeError> {
    request_tun_dns_helper(TunDnsHelperAction::Install)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn restore_tun_dns() -> Result<(), LinuxPrivilegeError> {
    request_tun_dns_helper(TunDnsHelperAction::Restore)
}

fn request_tun_dns_helper(action: TunDnsHelperAction) -> Result<(), LinuxPrivilegeError> {
    if action == TunDnsHelperAction::Install && !tun_interface_path().is_dir() {
        return Err(LinuxPrivilegeError::TunInterfaceUnavailable);
    }
    let executable = trusted_packaged_dns_helper()?;
    let status = Command::new(PKEXEC)
        .arg(executable)
        .arg(action.argument())
        .status()
        .map_err(LinuxPrivilegeError::Authorization)?;
    if status.success() {
        Ok(())
    } else if status.code() == Some(126) {
        Err(LinuxPrivilegeError::AuthorizationCanceled)
    } else {
        Err(LinuxPrivilegeError::DnsHelperFailed(status.code()))
    }
}

fn tun_interface_path() -> PathBuf {
    Path::new("/sys/class/net").join(manis_profile::LINUX_TUN_DEVICE)
}

fn trusted_packaged_dns_helper() -> Result<PathBuf, LinuxPrivilegeError> {
    let path = PathBuf::from(TUN_DNS_HELPER);
    let metadata = path
        .metadata()
        .map_err(|_error| LinuxPrivilegeError::DnsHelperUnavailable)?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(LinuxPrivilegeError::UnsafeDnsHelper);
    }
    Ok(path)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn packaged_tun_core() -> Result<PathBuf, LinuxPrivilegeError> {
    let path = crate::core_update::bundled_seed_path()
        .ok_or(LinuxPrivilegeError::PackagedCoreUnavailable)?
        .canonicalize()
        .map_err(|_error| LinuxPrivilegeError::PackagedCoreUnavailable)?;
    let metadata = path
        .metadata()
        .map_err(|_error| LinuxPrivilegeError::PackagedCoreUnavailable)?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(LinuxPrivilegeError::UnsafePackagedCore);
    }
    Ok(path)
}

fn inspect_tun_capabilities(binary: &Path) -> Result<bool, LinuxPrivilegeError> {
    let output = Command::new(GETCAP)
        .arg(binary)
        .output()
        .map_err(LinuxPrivilegeError::Inspect)?;
    parse_getcap_output(&output)
}

fn parse_getcap_output(output: &Output) -> Result<bool, LinuxPrivilegeError> {
    if !output.status.success() {
        return Err(LinuxPrivilegeError::Inspect(std::io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.lines().any(line_has_tun_capabilities))
}

fn line_has_tun_capabilities(line: &str) -> bool {
    let Some(specification) = line.split_ascii_whitespace().next_back() else {
        return false;
    };
    let Some(separator) = specification.rfind(['=', '+']) else {
        return false;
    };
    let (capabilities, flags) = specification.split_at(separator);
    let flags = &flags[1..];
    let capabilities = capabilities.split(',').collect::<Vec<_>>();
    capabilities.contains(&"cap_net_admin")
        && capabilities.contains(&"cap_net_raw")
        && flags.contains('e')
        && flags.contains('p')
}

/// Reclaims any stale same-user Mihomo process left behind by an earlier abnormal exit whose
/// command line matches the exact managed launch arguments (`-d`, `-f`, `-ext-ctl-unix`).
///
/// # Errors
///
/// Returns an error if a matching stale process cannot be terminated within the bounded timeout.
pub(crate) fn reclaim_stale_managed_mihomo(launch: &CommandSpec) -> Result<(), String> {
    let current_uid = rustix::process::getuid().as_raw();
    let self_pid = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Ok(());
    };

    let mut matched_pids = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == 0 || pid == self_pid {
            continue;
        }
        let proc_dir = entry.path();
        let Ok(meta) = fs::metadata(&proc_dir) else {
            continue;
        };
        if meta.uid() != current_uid {
            continue;
        }
        let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) else {
            continue;
        };
        let argv = parse_proc_cmdline(&cmdline);
        if cmdline_matches_managed_launch(&argv, launch) {
            matched_pids.push(pid);
        }
    }

    for pid in matched_pids {
        record_event(
            LogLevel::Warn,
            "linux.stale_core.reclaiming",
            format!("pid={pid}"),
        );
        terminate_stale_managed_pid(pid, launch)?;
        record_event(
            LogLevel::Info,
            "linux.stale_core.reclaimed",
            format!("pid={pid}"),
        );
    }
    Ok(())
}

fn parse_proc_cmdline(bytes: &[u8]) -> Vec<OsString> {
    let mut parts: Vec<OsString> = bytes
        .split(|byte| *byte == 0)
        .map(|slice| OsStr::from_bytes(slice).to_os_string())
        .collect();
    while parts.last().is_some_and(|item| item.is_empty()) {
        parts.pop();
    }
    parts
}

fn cmdline_matches_managed_launch(argv: &[OsString], launch: &CommandSpec) -> bool {
    if argv.len() != 1 + launch.args().len() {
        return false;
    }
    let program = Path::new(&argv[0]);
    let program_matches =
        program == launch.program() || program.file_name() == launch.program().file_name();
    if !program_matches {
        return false;
    }
    argv[1..]
        .iter()
        .map(OsString::as_os_str)
        .eq(launch.args().iter().map(OsString::as_os_str))
}

fn proc_pid_still_matches(pid: u32, launch: &CommandSpec) -> bool {
    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    if let Ok(stat) = fs::read_to_string(proc_dir.join("stat"))
        && stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_ascii_whitespace().next())
            == Some("Z")
    {
        return false;
    }
    let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) else {
        return false;
    };
    let argv = parse_proc_cmdline(&cmdline);
    cmdline_matches_managed_launch(&argv, launch)
}

fn send_signal_to_pid(pid: u32, signal: rustix::process::Signal) -> Result<(), String> {
    let raw_pid = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .ok_or_else(|| format!("invalid stale Mihomo pid {pid}"))?;
    match rustix::process::kill_process(raw_pid, signal) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
        Err(error) => Err(format!(
            "failed to signal stale Mihomo pid {pid} with {signal:?}: {error}"
        )),
    }
}

fn terminate_stale_managed_pid(pid: u32, launch: &CommandSpec) -> Result<(), String> {
    if !proc_pid_still_matches(pid, launch) {
        return Ok(());
    }
    send_signal_to_pid(pid, rustix::process::Signal::TERM)?;
    for attempt in 0..STALE_CORE_TERM_ATTEMPTS {
        if !proc_pid_still_matches(pid, launch) {
            return Ok(());
        }
        if attempt + 1 < STALE_CORE_TERM_ATTEMPTS {
            thread::sleep(STALE_CORE_POLL_DELAY);
        }
    }
    if proc_pid_still_matches(pid, launch) {
        send_signal_to_pid(pid, rustix::process::Signal::KILL)?;
        for attempt in 0..STALE_CORE_KILL_ATTEMPTS {
            if !proc_pid_still_matches(pid, launch) {
                return Ok(());
            }
            if attempt + 1 < STALE_CORE_KILL_ATTEMPTS {
                thread::sleep(STALE_CORE_POLL_DELAY);
            }
        }
    }
    if proc_pid_still_matches(pid, launch) {
        return Err(format!(
            "stale Manis Mihomo process (pid {pid}) did not exit after SIGTERM/SIGKILL"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use manis_engine::{ControllerEndpoint, ManagedEngineConfig};

    use super::{cmdline_matches_managed_launch, line_has_tun_capabilities, parse_proc_cmdline};

    #[test]
    fn recognizes_required_effective_and_permitted_capabilities() {
        assert!(line_has_tun_capabilities(
            "/home/bobo/.local/share/manis/core/mihomo cap_net_admin,cap_net_raw=ep"
        ));
        assert!(line_has_tun_capabilities(
            "/path with spaces/mihomo cap_net_raw,cap_net_admin+eip"
        ));
    }

    #[test]
    fn rejects_partial_or_non_effective_capabilities() {
        assert!(!line_has_tun_capabilities("/core/mihomo cap_net_admin=ep"));
        assert!(!line_has_tun_capabilities(
            "/core/mihomo cap_net_admin,cap_net_raw=p"
        ));
        assert!(!line_has_tun_capabilities("/core/mihomo"));
        assert!(!line_has_tun_capabilities(""));
    }

    #[test]
    fn stale_cmdline_matcher_requires_exact_managed_arguments() {
        let data_dir = PathBuf::from("/home/example/.local/share/manis/mihomo");
        let launch = ManagedEngineConfig::new(
            PathBuf::from("/usr/lib/manis/mihomo"),
            data_dir.join("manis-generated.yaml"),
            data_dir.clone(),
            ControllerEndpoint::UnixSocket(data_dir.join("controller.sock")),
        )
        .launch_command();

        let exact = parse_proc_cmdline(
            b"/usr/lib/manis/mihomo\0-d\0/home/example/.local/share/manis/mihomo\0-f\0/home/example/.local/share/manis/mihomo/manis-generated.yaml\0-ext-ctl-unix\0/home/example/.local/share/manis/mihomo/controller.sock\0",
        );
        assert!(cmdline_matches_managed_launch(&exact, &launch));

        let user_core = parse_proc_cmdline(
            b"/home/example/.local/share/manis/core/mihomo\0-d\0/home/example/.local/share/manis/mihomo\0-f\0/home/example/.local/share/manis/mihomo/manis-generated.yaml\0-ext-ctl-unix\0/home/example/.local/share/manis/mihomo/controller.sock\0",
        );
        assert!(cmdline_matches_managed_launch(&user_core, &launch));

        let other_dir = parse_proc_cmdline(
            b"/usr/lib/manis/mihomo\0-d\0/tmp/other\0-f\0/tmp/other/config.yaml\0-ext-ctl-unix\0/tmp/other/controller.sock\0",
        );
        assert!(!cmdline_matches_managed_launch(&other_dir, &launch));

        let other_binary = parse_proc_cmdline(
            b"/usr/bin/verge-mihomo\0-d\0/home/example/.local/share/manis/mihomo\0-f\0/home/example/.local/share/manis/mihomo/manis-generated.yaml\0-ext-ctl-unix\0/home/example/.local/share/manis/mihomo/controller.sock\0",
        );
        assert!(!cmdline_matches_managed_launch(&other_binary, &launch));
    }
}
