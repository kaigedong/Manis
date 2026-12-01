//! Agent-first CLI frontend sharing the `manis` binary with the GPUI desktop app.
//!
//! Invoking `manis` with no arguments launches the desktop GUI. Passing a subcommand runs
//! headless against the live desktop control socket (falling back to the local config store
//! when offline) and exits without creating a window.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::control_api::{
    self, AuditRoutesData, AuditRoutesParams, ConnectionsData, ConnectionsFilter, ControlRequest,
    ControlResponse, DnsQueryData, DnsQueryParams, ExplainParams, LogsData, LogsFilter,
    PoliciesData, ResponseSource, RulesData, SelectPolicyParams, SetRoutingModeParams, StatusData,
    TrafficData, TrafficParams, ValidateConfigParams, protocol,
};
use crate::mcp;

const HELP_TEXT: &str = "\
Manis — policy-based proxy routing workbench & Agent CLI

USAGE:
  manis                                  Launch desktop GUI
  manis <COMMAND> [OPTIONS]

COMMANDS:
  status                                 Show runtime, version, proxy/routing mode, traffic
  policies                               List policy groups, current exits, and candidates
  connections                            List active live connections (requires running app)
  logs                                   Query recent Mihomo routing & app diagnostic logs
  dns <host>                             Resolve a host through Mihomo's live DNS engine
  audit                                  Audit observed process/domain routes & split-routing leaks
  traffic                                Show aggregated traffic statistics by node/app/rule/domain
  rules                                  List ordered manual rules, groups, and fallback
  explain <target>                       Trace rule -> policy group -> exit for host/IP
  select <group> <node>                  Switch a manual policy group's target node
  routing-mode <rule|global|direct>      Switch routing mode
  config show                            Show redacted configuration summary (no secrets)
  config validate <path|->               Dry-run validate a JSONC configuration file or stdin
  mcp                                    Start stdio MCP server for AI agents

COMMON OPTIONS:
  --json                                 Emit machine-readable JSON output
  --store-dir <path>                     Override Manis configuration/socket directory
  -V, --version                          Print version
  -h, --help                             Print help

EXPLAIN OPTIONS:
  --process <name>                       Match process-name rules (e.g. agy)
  --process-path <path>                  Match process-path rules
  --port <port>                          Match destination port rules

CONNECTIONS OPTIONS:
  --host <substr>                        Filter by host or destination IP
  --process <substr>                     Filter by process name or path
  --policy <substr>                      Filter by policy or exit chain
  --limit <n>                            Maximum rows to return (default 50, max 500)

LOGS OPTIONS:
  --source <all|kernel|app>              Log origin filter (default all)
  --level <error|warn|info|debug>        Severity filter
  --host <substr>                        Filter by target host or message substring
  --process <substr>                     Filter by process name or message substring
  --exit <substr>                        Filter by policy group or exit node
  --query <substr>                       General case-insensitive substring search
  --limit <n>                            Maximum log entries to return (default 50, max 500)

DNS OPTIONS:
  --type <A|AAAA|TXT|CNAME|HTTPS>        DNS record type (default A)

AUDIT OPTIONS:
  --process <substr>                     Filter observed routes by process name
  --domain <substr>                      Filter observed routes by host or ecosystem family
  --limit <n>                            Maximum host rows to return (default 60, max 300)

TRAFFIC OPTIONS:
  --range <today|24h|7d|30d|cycle|all>   Time window (default 24h)
  --by <node|app|rule|domain>            Ranking dimension (default node)
  --node <name>                          Show app breakdown for a specific exit node
  --app <name>                           Show node breakdown for a specific app
  --reset-day <1-31>                     Billing reset day override for --range cycle
  --limit <n>                            Maximum ranking rows (default 20, max 200)
  --no-direct, --proxy-only              Exclude DIRECT traffic from rankings and breakdowns
  --no-series                            Omit time-series buckets from JSON output";

#[derive(Clone, Debug, Eq, PartialEq)]
enum CliAction {
    Version,
    Help,
    Mcp {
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
/// Returns `None` when the process should launch the GPUI desktop window normally.
#[must_use]
pub fn try_run_from_env() -> Option<ExitCode> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.is_empty() || raw_args.iter().all(|arg| arg.starts_with("-psn_")) {
        return None;
    }

    let args: Vec<&str> = raw_args.iter().map(String::as_str).collect();
    match parse_args(&args) {
        Ok(CliAction::Version) => {
            println!("Manis {}", crate::version());
            Some(ExitCode::SUCCESS)
        }
        Ok(CliAction::Help) => {
            println!("{HELP_TEXT}");
            Some(ExitCode::SUCCESS)
        }
        Ok(CliAction::Mcp { store_dir }) => Some(mcp::run_stdio(store_dir.as_deref())),
        Ok(CliAction::Control {
            request,
            json,
            store_dir,
        }) => Some(run_control_action(&request, json, store_dir.as_deref())),
        Err(message) => {
            eprintln!("error: {message}\n\nRun `manis --help` for usage.");
            Some(ExitCode::from(2))
        }
    }
}

fn run_control_action(request: &ControlRequest, json: bool, store_dir: Option<&Path>) -> ExitCode {
    let response = control_api::execute(store_dir, request);
    if json {
        match serde_json::to_string_pretty(&response) {
            Ok(encoded) => println!("{encoded}"),
            Err(error) => {
                eprintln!("error: failed to serialize response: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        print_human_response(request, &response);
    }
    if response.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn parse_args(args: &[&str]) -> Result<CliAction, String> {
    let Some((&command, rest)) = args.split_first() else {
        return Ok(CliAction::Help);
    };
    match command {
        "-V" | "--version" => Ok(CliAction::Version),
        "-h" | "--help" | "help" => Ok(CliAction::Help),
        "mcp" => parse_mcp_args(rest),
        "status" => parse_simple_command(ControlRequest::Status, rest),
        "policies" => parse_simple_command(ControlRequest::Policies, rest),
        "rules" => parse_simple_command(ControlRequest::Rules, rest),
        "connections" => parse_connections_args(rest),
        "logs" => parse_logs_args(rest),
        "dns" => parse_dns_args(rest),
        "audit" => parse_audit_args(rest),
        "traffic" => parse_traffic_args(rest),
        "explain" => parse_explain_args(rest),
        "select" => parse_select_args(rest),
        "routing-mode" => parse_routing_mode_args(rest),
        "config" => parse_config_args(rest),
        other => Err(format!("unknown command '{other}'")),
    }
}

fn parse_mcp_args(args: &[&str]) -> Result<CliAction, String> {
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--store-dir" => {
                let value = next_arg(args, &mut index, "--store-dir")?;
                store_dir = Some(PathBuf::from(value));
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            other => return Err(format!("unexpected argument '{other}' for mcp")),
        }
        index += 1;
    }
    Ok(CliAction::Mcp { store_dir })
}

fn parse_simple_command(request: ControlRequest, args: &[&str]) -> Result<CliAction, String> {
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                let value = next_arg(args, &mut index, "--store-dir")?;
                store_dir = Some(PathBuf::from(value));
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            other => return Err(format!("unexpected argument '{other}'")),
        }
        index += 1;
    }
    Ok(CliAction::Control {
        request,
        json,
        store_dir,
    })
}

fn parse_connections_args(args: &[&str]) -> Result<CliAction, String> {
    let mut filter = ConnectionsFilter::default();
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "--host" => {
                filter.host = Some(next_arg(args, &mut index, "--host")?.to_owned());
            }
            "--process" => {
                filter.process = Some(next_arg(args, &mut index, "--process")?.to_owned());
            }
            "--policy" => {
                filter.policy = Some(next_arg(args, &mut index, "--policy")?.to_owned());
            }
            "--limit" => {
                let raw = next_arg(args, &mut index, "--limit")?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --limit '{raw}'"))?;
                filter.limit = Some(parsed);
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            other => return Err(format!("unexpected argument '{other}' for connections")),
        }
        index += 1;
    }
    Ok(CliAction::Control {
        request: ControlRequest::Connections(filter),
        json,
        store_dir,
    })
}

fn parse_logs_args(args: &[&str]) -> Result<CliAction, String> {
    let mut filter = LogsFilter::default();
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "--source" => {
                filter.source = Some(next_arg(args, &mut index, "--source")?.to_owned());
            }
            "--level" => {
                filter.level = Some(next_arg(args, &mut index, "--level")?.to_owned());
            }
            "--host" => {
                filter.host = Some(next_arg(args, &mut index, "--host")?.to_owned());
            }
            "--process" => {
                filter.process = Some(next_arg(args, &mut index, "--process")?.to_owned());
            }
            "--exit" => {
                filter.exit = Some(next_arg(args, &mut index, "--exit")?.to_owned());
            }
            "--query" => {
                filter.query = Some(next_arg(args, &mut index, "--query")?.to_owned());
            }
            "--limit" => {
                let raw = next_arg(args, &mut index, "--limit")?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --limit '{raw}'"))?;
                filter.limit = Some(parsed);
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            other => return Err(format!("unexpected argument '{other}' for logs")),
        }
        index += 1;
    }
    Ok(CliAction::Control {
        request: ControlRequest::Logs(filter),
        json,
        store_dir,
    })
}

fn parse_dns_args(args: &[&str]) -> Result<CliAction, String> {
    let mut host = None;
    let mut record_type = None;
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "--type" | "-t" => {
                record_type = Some(next_arg(args, &mut index, "--type")?.to_owned());
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            other if other.starts_with('-') => {
                return Err(format!("unexpected option '{other}' for dns"));
            }
            positional => {
                if host.is_some() {
                    return Err(format!("unexpected extra host '{positional}' for dns"));
                }
                host = Some(positional.to_owned());
            }
        }
        index += 1;
    }
    let Some(host) = host else {
        return Err("dns requires a <host> argument".to_owned());
    };
    Ok(CliAction::Control {
        request: ControlRequest::DnsQuery(DnsQueryParams { host, record_type }),
        json,
        store_dir,
    })
}

fn parse_audit_args(args: &[&str]) -> Result<CliAction, String> {
    let mut params = AuditRoutesParams::default();
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "--process" => {
                params.process = Some(next_arg(args, &mut index, "--process")?.to_owned());
            }
            "--domain" => {
                params.domain = Some(next_arg(args, &mut index, "--domain")?.to_owned());
            }
            "--limit" => {
                let raw = next_arg(args, &mut index, "--limit")?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --limit '{raw}'"))?;
                params.limit = Some(parsed);
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            other => return Err(format!("unexpected argument '{other}' for audit")),
        }
        index += 1;
    }
    Ok(CliAction::Control {
        request: ControlRequest::AuditRoutes(params),
        json,
        store_dir,
    })
}

fn parse_traffic_args(args: &[&str]) -> Result<CliAction, String> {
    let mut params = TrafficParams::default();
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "--range" => {
                params.range = Some(next_arg(args, &mut index, "--range")?.to_owned());
            }
            flag @ ("--by" | "--group-by") => {
                params.group_by = Some(next_arg(args, &mut index, flag)?.to_owned());
            }
            "--node" => {
                params.node = Some(next_arg(args, &mut index, "--node")?.to_owned());
            }
            "--app" => {
                params.app = Some(next_arg(args, &mut index, "--app")?.to_owned());
            }
            "--reset-day" => {
                let raw = next_arg(args, &mut index, "--reset-day")?;
                let parsed = raw
                    .parse::<u8>()
                    .map_err(|_| format!("invalid --reset-day '{raw}'"))?;
                params.reset_day = Some(parsed);
            }
            "--limit" => {
                let raw = next_arg(args, &mut index, "--limit")?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --limit '{raw}'"))?;
                params.limit = Some(parsed);
            }
            "--no-direct" | "--proxy-only" => params.include_direct = Some(false),
            "--no-series" => params.include_series = Some(false),
            "-h" | "--help" => return Ok(CliAction::Help),
            other => return Err(format!("unexpected argument '{other}' for traffic")),
        }
        index += 1;
    }
    Ok(CliAction::Control {
        request: ControlRequest::Traffic(params),
        json,
        store_dir,
    })
}

fn parse_explain_args(args: &[&str]) -> Result<CliAction, String> {
    let mut target: Option<String> = None;
    let mut process = None;
    let mut process_path = None;
    let mut port = None;
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "--process" => {
                process = Some(next_arg(args, &mut index, "--process")?.to_owned());
            }
            "--process-path" => {
                process_path = Some(next_arg(args, &mut index, "--process-path")?.to_owned());
            }
            "--port" => {
                let raw = next_arg(args, &mut index, "--port")?;
                let parsed = raw
                    .parse::<u16>()
                    .map_err(|_| format!("invalid --port '{raw}'"))?;
                port = Some(parsed);
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option '{flag}' for explain"));
            }
            value if target.is_none() => target = Some(value.to_owned()),
            other => return Err(format!("unexpected extra argument '{other}' for explain")),
        }
        index += 1;
    }
    let Some(target) = target else {
        return Err("explain requires a <target> host or IP".to_owned());
    };
    Ok(CliAction::Control {
        request: ControlRequest::Explain(ExplainParams {
            target,
            process,
            process_path,
            port,
        }),
        json,
        store_dir,
    })
}

fn parse_select_args(args: &[&str]) -> Result<CliAction, String> {
    let mut positionals = Vec::new();
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option '{flag}' for select"));
            }
            value => positionals.push(value.to_owned()),
        }
        index += 1;
    }
    if positionals.len() != 2 {
        return Err("select requires exactly <group> and <node>".to_owned());
    }
    let node = positionals.pop().unwrap_or_default();
    let group = positionals.pop().unwrap_or_default();
    Ok(CliAction::Control {
        request: ControlRequest::SelectPolicy(SelectPolicyParams { group, node }),
        json,
        store_dir,
    })
}

fn parse_routing_mode_args(args: &[&str]) -> Result<CliAction, String> {
    let mut mode = None;
    let mut json = false;
    let mut store_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--json" => json = true,
            "--store-dir" => {
                store_dir = Some(PathBuf::from(next_arg(args, &mut index, "--store-dir")?));
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option '{flag}' for routing-mode"));
            }
            value if mode.is_none() => mode = Some(value.to_owned()),
            other => return Err(format!("unexpected argument '{other}' for routing-mode")),
        }
        index += 1;
    }
    let Some(mode) = mode else {
        return Err("routing-mode requires <rule|global|direct>".to_owned());
    };
    Ok(CliAction::Control {
        request: ControlRequest::SetRoutingMode(SetRoutingModeParams { mode }),
        json,
        store_dir,
    })
}

fn parse_config_args(args: &[&str]) -> Result<CliAction, String> {
    let Some((&sub, rest)) = args.split_first() else {
        return Err("config requires a subcommand: show | validate <path|->".to_owned());
    };
    match sub {
        "show" => parse_simple_command(ControlRequest::ConfigSummary, rest),
        "validate" => {
            let mut path_arg = None;
            let mut json = false;
            let mut store_dir = None;
            let mut index = 0;
            while index < rest.len() {
                match rest[index] {
                    "--json" => json = true,
                    "--store-dir" => {
                        store_dir = Some(PathBuf::from(next_arg(rest, &mut index, "--store-dir")?));
                    }
                    "-h" | "--help" => return Ok(CliAction::Help),
                    "-" if path_arg.is_none() => path_arg = Some("-".to_owned()),
                    flag if flag.starts_with('-') => {
                        return Err(format!("unknown option '{flag}' for config validate"));
                    }
                    value if path_arg.is_none() => path_arg = Some(value.to_owned()),
                    other => {
                        return Err(format!("unexpected argument '{other}' for config validate"));
                    }
                }
                index += 1;
            }
            let Some(path_arg) = path_arg else {
                return Err("config validate requires <path> or '-' for stdin".to_owned());
            };
            let content = if path_arg == "-" {
                let mut buffer = String::new();
                std::io::stdin()
                    .read_to_string(&mut buffer)
                    .map_err(|error| format!("failed to read stdin: {error}"))?;
                buffer
            } else {
                fs::read_to_string(&path_arg)
                    .map_err(|error| format!("failed to read '{path_arg}': {error}"))?
            };
            Ok(CliAction::Control {
                request: ControlRequest::ValidateConfig(ValidateConfigParams { content }),
                json,
                store_dir,
            })
        }
        "-h" | "--help" => Ok(CliAction::Help),
        other => Err(format!("unknown config subcommand '{other}'")),
    }
}

fn next_arg<'a>(args: &[&'a str], index: &mut usize, flag: &str) -> Result<&'a str, String> {
    *index += 1;
    args.get(*index)
        .copied()
        .ok_or_else(|| format!("missing value for {flag}"))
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
        assert_eq!(parse_args(&["-h"]), Ok(CliAction::Help));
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
}
