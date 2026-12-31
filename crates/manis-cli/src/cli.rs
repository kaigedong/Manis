//! Agent-first CLI frontend sharing the `manis` binary with the GPUI desktop app.
//!
//! Invoking `manis` with no arguments launches the desktop GUI. Passing a subcommand runs
//! headless against the live desktop control socket (falling back to the local config store
//! when offline) and exits without creating a window.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::mcp;
use manis_service::control_api::{
    self, AuditRoutesData, AuditRoutesParams, ConnectionsData, ConnectionsFilter, ControlRequest,
    ControlResponse, DnsQueryData, DnsQueryParams, ExplainParams, LogsData, LogsFilter,
    PoliciesData, ReloadData, ResponseSource, RulesData, SelectPolicyParams, SetRoutingModeParams,
    StatusData, TrafficData, TrafficParams, ValidateConfigParams, protocol,
};

#[derive(Debug, Parser)]
#[command(
    name = "manis",
    about = "Manis — policy-based proxy routing workbench & Agent CLI",
    version = manis_service::version(),
    disable_version_flag = false
)]
struct Cli {
    /// Emit machine-readable JSON output.
    #[arg(long, global = true)]
    json: bool,
    /// Override Manis configuration/socket directory.
    #[arg(long, global = true, value_name = "PATH")]
    store_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: CliCommand,
}

#[derive(Debug, Subcommand)]
enum CliCommand {
    /// Show runtime, version, proxy/routing mode, traffic.
    Status,
    /// List policy groups, current exits, and candidates.
    Policies,
    /// List active live connections (requires running app).
    Connections {
        /// Filter by host or destination IP.
        #[arg(long)]
        host: Option<String>,
        /// Filter by process name or path.
        #[arg(long)]
        process: Option<String>,
        /// Filter by policy or exit chain.
        #[arg(long)]
        policy: Option<String>,
        /// Maximum rows to return (default 50, max 500).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Query recent Mihomo routing & app diagnostic logs.
    Logs {
        /// Log origin filter (`all`, `kernel`, `app`; default `all`).
        #[arg(long)]
        source: Option<String>,
        /// Severity filter (`error`, `warn`, `info`, `debug`).
        #[arg(long)]
        level: Option<String>,
        /// Filter by target host or message substring.
        #[arg(long)]
        host: Option<String>,
        /// Filter by process name or message substring.
        #[arg(long)]
        process: Option<String>,
        /// Filter by policy group or exit node.
        #[arg(long)]
        exit: Option<String>,
        /// General case-insensitive substring search.
        #[arg(long)]
        query: Option<String>,
        /// Maximum log entries to return (default 50, max 500).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Resolve a host through Mihomo's live DNS engine.
    Dns {
        /// Hostname to resolve.
        host: String,
        /// DNS record type (`A`, `AAAA`, `TXT`, `CNAME`, `HTTPS`; default `A`).
        #[arg(short = 't', long = "type")]
        record_type: Option<String>,
    },
    /// Audit observed process/domain routes & split-routing leaks.
    Audit {
        /// Filter observed routes by process name.
        #[arg(long)]
        process: Option<String>,
        /// Filter observed routes by host or ecosystem family.
        #[arg(long)]
        domain: Option<String>,
        /// Maximum host rows to return (default 60, max 300).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Show aggregated traffic statistics by node/app/rule/domain.
    Traffic {
        /// Time window (`today`, `24h`, `7d`, `30d`, `cycle`, `all`; default `24h`).
        #[arg(long)]
        range: Option<String>,
        /// Ranking dimension (`node`, `app`, `rule`, `domain`; default `node`).
        #[arg(long = "by", alias = "group-by")]
        group_by: Option<String>,
        /// Show app breakdown for a specific exit node.
        #[arg(long)]
        node: Option<String>,
        /// Show node breakdown for a specific app.
        #[arg(long)]
        app: Option<String>,
        /// Billing reset day override (`1..=31`) for `--range cycle`.
        #[arg(long)]
        reset_day: Option<u8>,
        /// Maximum ranking rows to return (default 20, max 200).
        #[arg(long)]
        limit: Option<usize>,
        /// Exclude DIRECT traffic from rankings and breakdowns.
        #[arg(long = "no-direct", alias = "proxy-only")]
        no_direct: bool,
        /// Omit time-series buckets from JSON output.
        #[arg(long = "no-series")]
        no_series: bool,
    },
    /// List ordered manual rules, groups, and fallback.
    Rules,
    /// Trace rule -> policy group -> exit for host/IP.
    Explain {
        /// Hostname or IP address to trace.
        target: String,
        /// Match process-name rules (e.g. `agy`).
        #[arg(long)]
        process: Option<String>,
        /// Match process-path rules.
        #[arg(long)]
        process_path: Option<String>,
        /// Match destination port rules.
        #[arg(long)]
        port: Option<u16>,
    },
    /// Switch a manual policy group's target node.
    Select {
        /// Policy group name.
        group: String,
        /// Target node or sub-group name.
        node: String,
    },
    /// Switch routing mode (`rule`, `global`, `direct`).
    RoutingMode {
        /// Target routing mode.
        mode: String,
    },
    /// Inspect, validate, or reload configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Validate config.jsonc and hot-reload the running Manis service and Mihomo kernel.
    Reload,
    /// Start stdio MCP server for AI agents.
    Mcp,
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Show redacted configuration summary (no secrets).
    Show,
    /// Dry-run validate a JSONC configuration file or stdin (`-`).
    Validate {
        /// Path to JSONC file or `-` to read stdin.
        #[arg(allow_hyphen_values = true)]
        path: String,
    },
    /// Validate config.jsonc on disk and hot-reload the running daemon and Mihomo kernel.
    Reload,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CliAction {
    Version,
    Help(String),
    Mcp {
        store_dir: Option<PathBuf>,
    },
    ValidateConfigFile {
        path: String,
        json: bool,
        store_dir: Option<PathBuf>,
    },
    Control {
        request: ControlRequest,
        json: bool,
        store_dir: Option<PathBuf>,
    },
}

/// Checks process arguments and runs the CLI if a subcommand or flag was supplied.
///
/// Returns `None` when the process should launch the desktop window normally.
#[must_use]
pub fn try_run_from_env() -> Option<ExitCode> {
    try_run_from_env_status().map(ExitCode::from)
}

/// Checks process arguments and runs the CLI if a subcommand or flag was supplied, returning a
/// numeric exit status code (`0`, `1`, or `2`) suitable for C-ABI frontends.
///
/// Returns `None` when the process should launch the desktop window normally.
#[must_use]
pub fn try_run_from_env_status() -> Option<u8> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.is_empty() || raw_args.iter().all(|arg| arg.starts_with("-psn_")) {
        return None;
    }

    let args: Vec<&str> = raw_args.iter().map(String::as_str).collect();
    match parse_args(&args) {
        Ok(CliAction::Version) => {
            println!("Manis {}", manis_service::version());
            Some(0)
        }
        Ok(CliAction::Help(text)) => {
            print!("{text}");
            Some(0)
        }
        Ok(CliAction::Mcp { store_dir }) => {
            let _ = mcp::run_stdio(store_dir.as_deref());
            Some(0)
        }
        Ok(CliAction::ValidateConfigFile {
            path,
            json,
            store_dir,
        }) => match read_config_input(&path) {
            Ok(content) => Some(run_control_action_status(
                &ControlRequest::ValidateConfig(ValidateConfigParams { content }),
                json,
                store_dir.as_deref(),
            )),
            Err(message) => {
                eprintln!("error: {message}");
                Some(2)
            }
        },
        Ok(CliAction::Control {
            request,
            json,
            store_dir,
        }) => Some(run_control_action_status(
            &request,
            json,
            store_dir.as_deref(),
        )),
        Err(message) => {
            eprintln!("{message}");
            Some(2)
        }
    }
}

pub(crate) fn run_help() -> ExitCode {
    if let Ok(CliAction::Help(text)) = parse_args(&["--help"]) {
        print!("{text}");
    }
    ExitCode::SUCCESS
}

fn read_config_input(path_arg: &str) -> Result<String, String> {
    if path_arg == "-" {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| format!("failed to read stdin: {error}"))?;
        Ok(buffer)
    } else {
        fs::read_to_string(path_arg)
            .map_err(|error| format!("failed to read '{path_arg}': {error}"))
    }
}

fn run_control_action_status(request: &ControlRequest, json: bool, store_dir: Option<&Path>) -> u8 {
    let response = control_api::execute(store_dir, request);
    if json {
        match serde_json::to_string_pretty(&response) {
            Ok(encoded) => println!("{encoded}"),
            Err(error) => {
                eprintln!("error: failed to serialize response: {error}");
                return 1;
            }
        }
    } else {
        print_human_response(request, &response);
    }
    u8::from(!response.ok)
}

fn parse_args(args: &[&str]) -> Result<CliAction, String> {
    let command_line = std::iter::once("manis").chain(args.iter().copied());
    match Cli::try_parse_from(command_line) {
        Ok(parsed) => Ok(parsed.command.into_action(parsed.json, parsed.store_dir)),
        Err(error) => match error.kind() {
            clap::error::ErrorKind::DisplayVersion => Ok(CliAction::Version),
            clap::error::ErrorKind::DisplayHelp => Ok(CliAction::Help(error.to_string())),
            _ => Err(error.to_string()),
        },
    }
}

impl CliCommand {
    fn into_action(self, json: bool, store_dir: Option<PathBuf>) -> CliAction {
        match self {
            Self::Mcp => CliAction::Mcp { store_dir },
            Self::Config {
                command: ConfigCommand::Validate { path },
            } => CliAction::ValidateConfigFile {
                path,
                json,
                store_dir,
            },
            other => CliAction::Control {
                request: other.into_control_request(),
                json,
                store_dir,
            },
        }
    }

    fn into_control_request(self) -> ControlRequest {
        match self {
            Self::Status => ControlRequest::Status,
            Self::Policies => ControlRequest::Policies,
            Self::Rules => ControlRequest::Rules,
            Self::Connections {
                host,
                process,
                policy,
                limit,
            } => ControlRequest::Connections(ConnectionsFilter {
                host,
                process,
                policy,
                limit,
            }),
            Self::Logs {
                source,
                level,
                host,
                process,
                exit,
                query,
                limit,
            } => ControlRequest::Logs(LogsFilter {
                source,
                level,
                host,
                process,
                exit,
                query,
                limit,
            }),
            Self::Dns { host, record_type } => {
                ControlRequest::DnsQuery(DnsQueryParams { host, record_type })
            }
            Self::Audit {
                process,
                domain,
                limit,
            } => ControlRequest::AuditRoutes(AuditRoutesParams {
                process,
                domain,
                limit,
            }),
            Self::Traffic {
                range,
                group_by,
                node,
                app,
                reset_day,
                limit,
                no_direct,
                no_series,
            } => ControlRequest::Traffic(TrafficParams {
                range,
                group_by,
                node,
                app,
                reset_day,
                limit,
                include_series: no_series.then_some(false),
                include_direct: no_direct.then_some(false),
            }),
            Self::Explain {
                target,
                process,
                process_path,
                port,
            } => ControlRequest::Explain(ExplainParams {
                target,
                process,
                process_path,
                port,
            }),
            Self::Select { group, node } => {
                ControlRequest::SelectPolicy(SelectPolicyParams { group, node })
            }
            Self::RoutingMode { mode } => {
                ControlRequest::SetRoutingMode(SetRoutingModeParams { mode })
            }
            Self::Config {
                command: ConfigCommand::Show,
            } => ControlRequest::ConfigSummary,
            Self::Reload
            | Self::Config {
                command: ConfigCommand::Reload,
            } => ControlRequest::Reload,
            Self::Mcp
            | Self::Config {
                command: ConfigCommand::Validate { .. },
            } => unreachable!("handled in into_action"),
        }
    }
}

fn print_human_response(request: &ControlRequest, response: &ControlResponse) {
    if !response.ok {
        if let Some(error) = &response.error {
            eprintln!("error [{}]: {}", error.code, error.message);
        } else {
            eprintln!("error: request failed");
        }
        return;
    }
    let Some(data) = &response.data else {
        return;
    };
    let source_tag = match response.source {
        ResponseSource::LiveDaemon => "live",
        ResponseSource::OfflineStore => "offline",
    };

    match request {
        ControlRequest::Status => print_status(data, source_tag),
        ControlRequest::Policies => print_policies(data, source_tag),
        ControlRequest::Connections(_) => print_connections(data),
        ControlRequest::Logs(_) => print_logs(data),
        ControlRequest::DnsQuery(_) => print_dns(data),
        ControlRequest::AuditRoutes(_) => print_audit(data),
        ControlRequest::Traffic(_) => print_traffic(data, source_tag),
        ControlRequest::Rules => print_rules(data, source_tag),
        ControlRequest::Explain(_) => print_explain(data, source_tag),
        ControlRequest::Reload => print_reload(data, source_tag),
        ControlRequest::SelectPolicy(_)
        | ControlRequest::SetRoutingMode(_)
        | ControlRequest::ConfigSummary
        | ControlRequest::ValidateConfig(_) => {
            if let Ok(pretty) = serde_json::to_string_pretty(data) {
                println!("{pretty}");
            }
        }
    }
}

fn print_reload(data: &serde_json::Value, source_tag: &str) {
    if let Ok(reload) = serde_json::from_value::<ReloadData>(data.clone()) {
        let kernel = if reload.applied_kernel {
            "applied"
        } else {
            "skipped (disconnected)"
        };
        println!(
            "Reloaded configuration ({source_tag})\n  kernel:        {kernel}\n  proxy mode:    {}\n  subscriptions: {}\n  single nodes:  {}\n  policies:      {}",
            reload.proxy_mode, reload.subscriptions, reload.single_nodes, reload.policy_groups
        );
    }
}

fn print_status(data: &serde_json::Value, source_tag: &str) {
    if let Ok(status) = serde_json::from_value::<StatusData>(data.clone()) {
        println!(
            "Manis {} ({source_tag})\n  core:        {}\n  controller:  {}\n  proxy mode:  {}\n  routing:     {}\n  policies:    {}\n  connections: {}\n  custom DoH:  {}/{}",
            status.app_version,
            status.core_version.as_deref().unwrap_or("unknown"),
            status.controller_state,
            status.proxy_mode,
            status.routing_mode,
            status.policy_group_count,
            status.active_connections,
            status.custom_doh_enabled_count,
            status.custom_doh_total_count
        );
        if status.ui_memory_bytes.is_some() || status.kernel_memory_bytes.is_some() {
            let format_mib = |bytes: Option<u64>| {
                bytes.map_or_else(
                    || "—".to_owned(),
                    |b| {
                        const MIB: u64 = 1024 * 1024;
                        format!("{}.{} MiB", b / MIB, (b % MIB) * 10 / MIB)
                    },
                )
            };
            println!(
                "  memory:      ui={} core={}",
                format_mib(status.ui_memory_bytes),
                format_mib(status.kernel_memory_bytes),
            );
        }
    }
}

fn print_policies(data: &serde_json::Value, source_tag: &str) {
    if let Ok(policies) = serde_json::from_value::<PoliciesData>(data.clone()) {
        println!("Routing mode: {} ({source_tag})", policies.routing_mode);
        for group in policies.groups {
            let current = group.current.as_deref().unwrap_or("—");
            let latency = group
                .latency_ms
                .map_or_else(String::new, |ms| format!(" ({ms}ms)"));
            println!(
                "  {} [{}] -> {current}{latency} ({} candidates)",
                group.name,
                group.strategy,
                group.candidates.len()
            );
        }
    }
}

fn print_connections(data: &serde_json::Value) {
    if let Ok(conns) = serde_json::from_value::<ConnectionsData>(data.clone()) {
        println!(
            "Active connections: {} (showing {})",
            conns.total_active, conns.returned
        );
        for conn in conns.connections {
            let proc = conn.process.as_deref().unwrap_or("-");
            let rule = conn.rule.as_deref().unwrap_or("-");
            let exit = conn.exit.as_deref().unwrap_or("-");
            println!("  {} [{}]  {rule} -> {exit}", conn.target, proc);
        }
    }
}

fn print_rules(data: &serde_json::Value, source_tag: &str) {
    if let Ok(rules) = serde_json::from_value::<RulesData>(data.clone()) {
        println!(
            "Rules ({source_tag}, mode={}, final={})",
            rules.routing_mode, rules.final_target
        );
        for rule in rules.manual_rules {
            let state = if rule.enabled { "on " } else { "off" };
            println!(
                "  [{state}] #{} {} -> {}",
                rule.index, rule.match_expression, rule.target_policy
            );
        }
        for group in rules.local_groups {
            println!(
                "  [local] {} -> {} ({} rules)",
                group.name, group.target_policy, group.rule_count
            );
        }
        for source in rules.remote_sources {
            println!(
                "  [remote] {} -> {} ({} rules)",
                source.name, source.target_policy, source.rule_count
            );
        }
    }
}

fn print_explain(data: &serde_json::Value, source_tag: &str) {
    if let Ok(explain) = serde_json::from_value::<protocol::ExplainData>(data.clone()) {
        println!("Target:  {} ({source_tag})", explain.target);
        if !explain.resolved_ips.is_empty() {
            println!("DNS:     {}", explain.resolved_ips.join(", "));
        }
        println!(
            "Match:   {} ({})",
            explain.matched_rule, explain.matched_source
        );
        println!("Route:   {}", explain.policy_chain.join(" -> "));
        if let Some(note) = explain.note {
            println!("Note:    {note}");
        }
        for conn in explain.matching_live_connections.iter().take(3) {
            let proc = conn.process.as_deref().unwrap_or("-");
            let rule = conn.rule.as_deref().unwrap_or("-");
            let exit = conn.exit.as_deref().unwrap_or("-");
            println!("Live:    {} [{proc}]  {rule} -> {exit}", conn.target);
        }
        for entry in explain.matching_recent_logs.iter().take(3) {
            let proc = entry.process.as_deref().unwrap_or("-");
            let rule = entry.rule_kind.as_deref().unwrap_or("-");
            let exit = entry.exit.as_deref().unwrap_or("-");
            println!(
                "Log:     {} [{proc}]  {rule} -> {exit}",
                entry.target_host.as_deref().unwrap_or("-")
            );
        }
    }
}

fn print_logs(data: &serde_json::Value) {
    let Ok(logs) = serde_json::from_value::<LogsData>(data.clone()) else {
        return;
    };
    println!(
        "Logs: {} buffered (showing {})",
        logs.total_buffered, logs.returned
    );
    for entry in logs.entries {
        if let (Some(host), Some(exit)) = (entry.target_host.as_deref(), entry.exit.as_deref()) {
            let proc = entry.process.as_deref().unwrap_or("-");
            let rule = match (entry.rule_kind.as_deref(), entry.rule_payload.as_deref()) {
                (Some(kind), Some(payload)) if !payload.is_empty() => format!("{kind}({payload})"),
                (Some(kind), _) => kind.to_owned(),
                _ => "-".to_owned(),
            };
            let group_prefix = entry
                .policy_group
                .as_deref()
                .map_or_else(String::new, |group| format!("{group} -> "));
            println!(
                "  [{} #{}] {host} [{proc}]  {rule} -> {group_prefix}{exit}",
                entry.source, entry.sequence
            );
        } else {
            println!(
                "  [{} #{} {}] {}",
                entry.source, entry.sequence, entry.level, entry.message
            );
        }
    }
}

fn print_dns(data: &serde_json::Value) {
    let Ok(dns) = serde_json::from_value::<DnsQueryData>(data.clone()) else {
        return;
    };
    let fake_tag = if dns.contains_fake_ip {
        " (contains Fake-IP)"
    } else {
        ""
    };
    println!(
        "DNS {} [{}] status={}{fake_tag}",
        dns.host, dns.record_type, dns.status
    );
    if dns.answers.is_empty() {
        println!("  (no answers)");
    } else {
        for answer in dns.answers {
            println!(
                "  {}  TTL={}  type={}  {}",
                answer.name, answer.ttl, answer.record_type, answer.data
            );
        }
    }
}

fn print_audit(data: &serde_json::Value) {
    let Ok(audit) = serde_json::from_value::<AuditRoutesData>(data.clone()) else {
        return;
    };
    println!(
        "Route Audit: {} observation(s), {} split-routing warning(s)",
        audit.total_observations,
        audit.warnings.len()
    );
    for warning in &audit.warnings {
        println!(
            "  ⚠ [{} · {}] exits=[{}]  {}",
            warning.process,
            warning.domain_family,
            warning.exits.join(", "),
            warning.detail
        );
    }
    if !audit.process_summaries.is_empty() {
        println!("  Processes:");
        for summary in audit.process_summaries.iter().take(15) {
            let exits = summary
                .exits
                .iter()
                .map(|e| format!("{} ({})", e.exit, e.count))
                .collect::<Vec<_>>()
                .join(", ");
            println!("    {:<24} -> {exits}", summary.process);
        }
    }
    if !audit.hosts.is_empty() {
        println!("  Observed host routes:");
        for row in audit.hosts.iter().take(30) {
            let rule = row.rule.as_deref().unwrap_or("-");
            println!(
                "    {} [{}]  {rule} -> {} ({}x, {})",
                row.host,
                row.process,
                row.exit,
                row.observations,
                row.sources.join("+")
            );
        }
    }
}

fn print_traffic(data: &serde_json::Value, source_tag: &str) {
    let Ok(traffic) = serde_json::from_value::<TrafficData>(data.clone()) else {
        return;
    };
    let cycle_suffix = match (
        traffic.billing_reset_day,
        traffic.cycle_start_date.as_deref(),
    ) {
        (Some(day), Some(start)) => format!(", cycle since {start} [reset day {day}]"),
        _ => String::new(),
    };
    let scope_suffix = if traffic.include_direct {
        ""
    } else {
        ", proxy-only"
    };
    println!(
        "Traffic ({source_tag}, range={}, by={}{scope_suffix}{cycle_suffix})",
        traffic.range, traffic.group_by
    );
    println!(
        "  total:        {} (↓ {} · ↑ {})",
        format_cli_bytes(traffic.totals.total_bytes),
        format_cli_bytes(traffic.totals.download_bytes),
        format_cli_bytes(traffic.totals.upload_bytes),
    );
    println!(
        "  split:        proxy={} · direct={} · unattributed={} ({} attributed)",
        format_cli_bytes(traffic.totals.proxy_bytes),
        format_cli_bytes(traffic.totals.direct_bytes),
        format_cli_bytes(traffic.totals.unattributed_bytes),
        format_cli_bps_percent(traffic.totals.attribution_bps),
    );
    if let Some(rate) = traffic.current_rate {
        println!(
            "  live rate:    ↓ {}/s · ↑ {}/s",
            format_cli_bytes(rate.download_bps),
            format_cli_bytes(rate.upload_bps),
        );
    }
    if traffic.rankings.is_empty() {
        println!("  rankings:     (none)");
    } else {
        println!("  rankings ({}):", traffic.group_by);
        for (idx, row) in traffic.rankings.iter().enumerate() {
            println!(
                "    {:>2}. {:<28} {:>10}  (↓ {:>9} · ↑ {:>9})  {}",
                idx + 1,
                row.key,
                format_cli_bytes(row.total_bytes),
                format_cli_bytes(row.download_bytes),
                format_cli_bytes(row.upload_bytes),
                format_cli_bps_percent(row.share_bps),
            );
        }
    }
    if let (Some(target), Some(dim)) = (
        traffic.cross_target.as_deref(),
        traffic.cross_dimension.as_deref(),
    ) {
        println!("  breakdown for {target} by {dim}:");
        if traffic.cross_breakdown.is_empty() {
            println!("    (none)");
        } else {
            for (idx, row) in traffic.cross_breakdown.iter().enumerate() {
                println!(
                    "    {:>2}. {:<28} {:>10}  (↓ {:>9} · ↑ {:>9})  {}",
                    idx + 1,
                    row.key,
                    format_cli_bytes(row.total_bytes),
                    format_cli_bytes(row.download_bytes),
                    format_cli_bytes(row.upload_bytes),
                    format_cli_bps_percent(row.share_bps),
                );
            }
        }
    }
}

fn format_cli_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes >= GIB {
        format!("{}.{:02} GiB", bytes / GIB, (bytes % GIB) * 100 / GIB)
    } else if bytes >= MIB {
        format!("{}.{} MiB", bytes / MIB, (bytes % MIB) * 10 / MIB)
    } else if bytes >= KIB {
        format!("{}.{} KiB", bytes / KIB, (bytes % KIB) * 10 / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn format_cli_bps_percent(bps: u16) -> String {
    format!("{}.{}%", bps / 100, (bps % 100) / 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_core_cli_subcommands_and_flags() {
        assert_eq!(parse_args(&["--version"]), Ok(CliAction::Version));
        assert!(matches!(parse_args(&["-h"]), Ok(CliAction::Help(_))));
        assert_eq!(
            parse_args(&["status", "--json"]),
            Ok(CliAction::Control {
                request: ControlRequest::Status,
                json: true,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&[
                "explain",
                "api.openai.com",
                "--process",
                "agy",
                "--port",
                "443",
                "--json"
            ]),
            Ok(CliAction::Control {
                request: ControlRequest::Explain(ExplainParams {
                    target: "api.openai.com".to_owned(),
                    process: Some("agy".to_owned()),
                    process_path: None,
                    port: Some(443),
                }),
                json: true,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&["select", "🤖 AI Platforms", "233boy-tcp-66.98.118.202"]),
            Ok(CliAction::Control {
                request: ControlRequest::SelectPolicy(SelectPolicyParams {
                    group: "🤖 AI Platforms".to_owned(),
                    node: "233boy-tcp-66.98.118.202".to_owned(),
                }),
                json: false,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&["routing-mode", "global", "--json"]),
            Ok(CliAction::Control {
                request: ControlRequest::SetRoutingMode(SetRoutingModeParams {
                    mode: "global".to_owned(),
                }),
                json: true,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&["mcp", "--store-dir", "/tmp/manis-test"]),
            Ok(CliAction::Mcp {
                store_dir: Some(PathBuf::from("/tmp/manis-test")),
            })
        );
        assert_eq!(
            parse_args(&[
                "traffic",
                "--range",
                "cycle",
                "--by",
                "node",
                "--node",
                "HK-01",
                "--reset-day",
                "15",
                "--limit",
                "10",
                "--no-direct",
                "--no-series",
                "--json"
            ]),
            Ok(CliAction::Control {
                request: ControlRequest::Traffic(TrafficParams {
                    range: Some("cycle".to_owned()),
                    group_by: Some("node".to_owned()),
                    node: Some("HK-01".to_owned()),
                    app: None,
                    reset_day: Some(15),
                    limit: Some(10),
                    include_series: Some(false),
                    include_direct: Some(false),
                }),
                json: true,
                store_dir: None,
            })
        );
        assert!(parse_args(&["explain"]).is_err());
        assert!(parse_args(&["select", "only-one"]).is_err());
        assert!(parse_args(&["nonexistent"]).is_err());
    }

    #[test]
    fn parses_diagnostic_cli_subcommands() {
        assert_eq!(
            parse_args(&[
                "logs",
                "--source",
                "kernel",
                "--level",
                "warn",
                "--host",
                "googleapis",
                "--process",
                "Chrome",
                "--exit",
                "DIRECT",
                "--limit",
                "25",
                "--json"
            ]),
            Ok(CliAction::Control {
                request: ControlRequest::Logs(LogsFilter {
                    source: Some("kernel".to_owned()),
                    level: Some("warn".to_owned()),
                    host: Some("googleapis".to_owned()),
                    process: Some("Chrome".to_owned()),
                    exit: Some("DIRECT".to_owned()),
                    query: None,
                    limit: Some(25),
                }),
                json: true,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&["dns", "clientservices.googleapis.com", "--type", "AAAA"]),
            Ok(CliAction::Control {
                request: ControlRequest::DnsQuery(DnsQueryParams {
                    host: "clientservices.googleapis.com".to_owned(),
                    record_type: Some("AAAA".to_owned()),
                }),
                json: false,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&[
                "audit",
                "--process",
                "Chrome",
                "--domain",
                "google",
                "--json"
            ]),
            Ok(CliAction::Control {
                request: ControlRequest::AuditRoutes(AuditRoutesParams {
                    process: Some("Chrome".to_owned()),
                    domain: Some("google".to_owned()),
                    limit: None,
                }),
                json: true,
                store_dir: None,
            })
        );
        assert!(parse_args(&["dns"]).is_err());
    }

    #[test]
    fn parses_reload_and_config_reload_subcommands() {
        assert_eq!(
            parse_args(&["reload", "--json"]),
            Ok(CliAction::Control {
                request: ControlRequest::Reload,
                json: true,
                store_dir: None,
            })
        );
        assert_eq!(
            parse_args(&["config", "reload", "--json"]),
            Ok(CliAction::Control {
                request: ControlRequest::Reload,
                json: true,
                store_dir: None,
            })
        );
    }
}
