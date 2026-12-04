//! Built-in stdio Model Context Protocol (MCP) server (`manis mcp`).
//!
//! Exposes Manis observability, deterministic route explanation, and validated routing mutations
//! as JSON-Schema-typed MCP tools backed by the local Control API. All secrets are redacted.

use std::io::{self, BufRead as _, Write as _};
use std::path::Path;
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::control_api::{
    self, AuditRoutesParams, ConnectionsFilter, ControlRequest, DnsQueryParams, ExplainParams,
    LogsFilter, SelectPolicyParams, SetRoutingModeParams, TrafficParams, ValidateConfigParams,
};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Deserialize)]
struct JsonRpcRequest {
    #[serde(default, deserialize_with = "deserialize_present_id")]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

/// Distinguishes an explicit `"id": null` (`Some(Value::Null)`) from an omitted `"id"` field
/// (`None`, which denotes a JSON-RPC notification expecting no reply).
#[allow(clippy::unnecessary_wraps)]
fn deserialize_present_id<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

#[derive(Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Serialize)]
struct JsonRpcError {
    code: i64,
    message: String,
}

pub(crate) fn run_stdio(store_dir: Option<&Path>) -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle_jsonrpc_line(store_dir, &line)
            && (writeln!(out, "{reply}").is_err() || out.flush().is_err())
        {
            break;
        }
    }
    ExitCode::SUCCESS
}

pub(crate) fn handle_jsonrpc_line(store_dir: Option<&Path>, line: &str) -> Option<String> {
    let request = match serde_json::from_str::<JsonRpcRequest>(line) {
        Ok(req) => req,
        Err(error) => {
            return encode_response(&JsonRpcResponse {
                jsonrpc: "2.0",
                id: Value::Null,
                result: None,
                error: Some(JsonRpcError {
                    code: -32700,
                    message: format!("parse error: {error}"),
                }),
            });
        }
    };

    // JSON-RPC notifications have no id and expect no reply.
    let id = request.id?;

    let response = match request.method.as_str() {
        "initialize" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "manis",
                    "version": crate::version()
                }
            })),
            error: None,
        },
        "ping" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({})),
            error: None,
        },
        "tools/list" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({ "tools": tool_definitions() })),
            error: None,
        },
        "tools/call" => handle_tool_call(id, store_dir, &request.params),
        other => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code: -32601,
                message: format!("method not found: {other}"),
            }),
        },
    };
    encode_response(&response)
}

fn encode_response(response: &JsonRpcResponse) -> Option<String> {
    serde_json::to_string(response).ok()
}

fn handle_tool_call(id: Value, store_dir: Option<&Path>, params: &Value) -> JsonRpcResponse {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code: -32602,
                message: "tools/call requires string 'name'".to_owned(),
            }),
        };
    };
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let control_request = match parse_tool_request(name, &args) {
        Ok(request) => request,
        Err(message) => {
            return JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({
                    "content": [{ "type": "text", "text": message }],
                    "isError": true
                })),
                error: None,
            };
        }
    };

    let response = control_api::execute(store_dir, &control_request);
    let text = serde_json::to_string_pretty(&response)
        .unwrap_or_else(|error| json!({ "ok": false, "error": error.to_string() }).to_string());
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: Some(json!({
            "content": [{ "type": "text", "text": text }],
            "isError": !response.ok
        })),
        error: None,
    }
}

fn parse_tool_request(name: &str, args: &Value) -> Result<ControlRequest, String> {
    match name {
        "manis_status" => Ok(ControlRequest::Status),
        "manis_list_policies" => Ok(ControlRequest::Policies),
        "manis_list_connections" => {
            let filter: ConnectionsFilter = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::Connections(filter))
        }
        "manis_list_logs" => {
            let filter: LogsFilter = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::Logs(filter))
        }
        "manis_query_dns" => {
            let params: DnsQueryParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::DnsQuery(params))
        }
        "manis_audit_routes" => {
            let params: AuditRoutesParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::AuditRoutes(params))
        }
        "manis_get_traffic_stats" => {
            let params: TrafficParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::Traffic(params))
        }
        "manis_list_rules" => Ok(ControlRequest::Rules),
        "manis_explain_route" => {
            let params: ExplainParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::Explain(params))
        }
        "manis_select_policy" => {
            let params: SelectPolicyParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::SelectPolicy(params))
        }
        "manis_set_routing_mode" => {
            let params: SetRoutingModeParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::SetRoutingMode(params))
        }
        "manis_config_summary" => Ok(ControlRequest::ConfigSummary),
        "manis_validate_config" => {
            let params: ValidateConfigParams = serde_json::from_value(args.clone())
                .map_err(|error| format!("invalid arguments for {name}: {error}"))?;
            Ok(ControlRequest::ValidateConfig(params))
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Single declarative MCP tool catalog keeps schemas, hints, and names aligned"
)]
fn tool_definitions() -> Value {
    json!([
        {
            "name": "manis_status",
            "description": "Inspect Manis runtime status: app version, Mihomo core version, controller state, proxy mode, routing mode, active connection count, and DoH count.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_list_policies",
            "description": "List all policy groups with their strategy (manual/latency/fallback/load_balance), current selected exit, saved target, latency, and candidates.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_list_connections",
            "description": "List active live network connections observed by Mihomo, optionally filtered by host/IP, process name, or policy chain.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "host": { "type": "string", "description": "Case-insensitive substring match against host or destination IP" },
                    "process": { "type": "string", "description": "Case-insensitive substring match against process name or path" },
                    "policy": { "type": "string", "description": "Case-insensitive substring match against policy/exit chain" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum connections to return (default 50)" }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_list_logs",
            "description": "Query recent Mihomo routing logs and Manis app diagnostic logs chronologically (newest first), with structured target host, process, matched rule, policy group, and exit node parsed out. Essential for inspecting short-lived or closed connections not visible in manis_list_connections.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "enum": ["all", "kernel", "app"], "description": "Log origin filter (default 'all')" },
                    "level": { "type": "string", "enum": ["error", "warn", "info", "debug"], "description": "Severity filter" },
                    "host": { "type": "string", "description": "Case-insensitive substring match against target host or message" },
                    "process": { "type": "string", "description": "Case-insensitive substring match against process name or message" },
                    "exit": { "type": "string", "description": "Case-insensitive substring match against policy group or exit node" },
                    "query": { "type": "string", "description": "General case-insensitive substring match" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum log entries to return (default 50)" }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_query_dns",
            "description": "Resolve a domain name directly through Mihomo's live DNS engine (/dns/query), returning raw DNS answers, resolved IPs, and whether Fake-IP (198.18.0.0/15) was returned. Essential for diagnosing GeoIP(cn) leaks and DNS routing issues.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "host": { "type": "string", "description": "Domain name to resolve (e.g. 'clientservices.googleapis.com')" },
                    "record_type": { "type": "string", "enum": ["A", "AAAA", "TXT", "CNAME", "HTTPS"], "description": "DNS record type (default 'A')" }
                },
                "required": ["host"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_audit_routes",
            "description": "Audit observed routing across both active live connections and recent Mihomo kernel logs, grouped by process and domain ecosystem (e.g. google, openai, anthropic, apple). Automatically flags split-routing leaks where one app sends related domains across DIRECT and proxy exits or multiple different proxy exits.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "process": { "type": "string", "description": "Optional case-insensitive process name substring filter (e.g. 'Chrome')" },
                    "domain": { "type": "string", "description": "Optional case-insensitive host or domain family filter (e.g. 'google')" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 300, "description": "Maximum host route rows to return (default 60)" }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_get_traffic_stats",
            "description": "Query time-bucketed traffic statistics (exact global totals, proxy/direct split, attribution coverage, time series, and rankings by exit node, app, rule, or root domain) with optional Node<->App cross-breakdown and billing-cycle windows. Works live or offline from persisted telemetry.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "range": {
                        "type": "string",
                        "enum": ["today", "24h", "7d", "30d", "cycle", "all"],
                        "description": "Time window to aggregate (default '24h')"
                    },
                    "group_by": {
                        "type": "string",
                        "enum": ["node", "app", "rule", "domain"],
                        "description": "Primary ranking dimension (default 'node', or 'app' when 'app' filter is set)"
                    },
                    "node": {
                        "type": "string",
                        "description": "Optional exit node name to return its app cross-breakdown"
                    },
                    "app": {
                        "type": "string",
                        "description": "Optional application name to return its exit-node cross-breakdown"
                    },
                    "reset_day": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 31,
                        "description": "Optional monthly billing reset day override when range='cycle'"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 200,
                        "description": "Maximum ranking rows to return (default 20)"
                    },
                    "include_series": {
                        "type": "boolean",
                        "description": "Whether to include hourly/daily time-series buckets (default true)"
                    },
                    "include_direct": {
                        "type": "boolean",
                        "description": "Whether to include DIRECT traffic in rankings and cross-breakdowns (default true; set false for proxy-only)"
                    }
                },
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_list_rules",
            "description": "List ordered manual routing rules, local rule groups, remote rule sources, and the final fallback policy.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_explain_route",
            "description": "Deterministically explain how a host, IP, or process is routed: matching rule -> policy group -> multi-hop resolved exit node, plus any matching live connections.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Hostname (e.g. api.openai.com) or IP address (e.g. 8.133.123.137)" },
                    "process": { "type": "string", "description": "Optional process name (e.g. agy)" },
                    "process_path": { "type": "string", "description": "Optional full executable path" },
                    "port": { "type": "integer", "minimum": 1, "maximum": 65535, "description": "Optional destination port" }
                },
                "required": ["target"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_select_policy",
            "description": "Switch a manual-selection policy group to a validated candidate node or sub-group. Persists to config.toml and applies immediately if Manis is running.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "group": { "type": "string", "description": "Exact policy group name (e.g. Proxy or 🤖 AI Platforms)" },
                    "node": { "type": "string", "description": "Exact candidate node or sub-group name" }
                },
                "required": ["group", "node"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_set_routing_mode",
            "description": "Switch Manis routing mode between 'rule', 'global', and 'direct'. Persists to config.toml and applies live when running.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["rule", "global", "direct"] }
                },
                "required": ["mode"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_config_summary",
            "description": "Return a redacted summary of the Manis configuration (subscription names/hosts without tokens, DoH servers, policy groups, rule counts).",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        },
        {
            "name": "manis_validate_config",
            "description": "Dry-run validate a Manis JSONC configuration document without modifying disk state, returning counts or validation errors.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "content": { "type": "string", "description": "Full Manis JSONC configuration text to validate" }
                },
                "required": ["content"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::mihomo::save_managed_policy_in;
    use manis_core::{ManagedPolicyGroup, ManagedPolicyStrategy};

    #[cfg(not(windows))]
    fn seed_sample_traffic(store: &Path) {
        let collector = crate::telemetry::TrafficCollector::open(Some(store.to_path_buf()));
        let now_ms = crate::telemetry::now_unix_secs() * 1_000;
        let conn = |upload, download| manis_mihomo::Connection {
            id: Some("conn-1".to_owned()),
            metadata: manis_mihomo::ConnectionMetadata {
                host: Some("api.github.com".to_owned()),
                process: Some("Cursor".to_owned()),
                ..manis_mihomo::ConnectionMetadata::default()
            },
            upload,
            download,
            start: None,
            chains: vec!["HK-01".to_owned(), "Proxy".to_owned()],
            provider_chains: Vec::new(),
            rule: Some("DOMAIN-SUFFIX".to_owned()),
            rule_payload: Some("github.com".to_owned()),
        };
        collector.ingest_mihomo_at(
            now_ms,
            &manis_mihomo::ConnectionsState {
                download_total: 100,
                upload_total: 50,
                connections: vec![conn(50, 100)],
            },
        );
        collector.ingest_mihomo_at(
            now_ms + 1_000,
            &manis_mihomo::ConnectionsState {
                download_total: 4_100,
                upload_total: 1_050,
                connections: vec![conn(1_050, 4_100)],
            },
        );
        collector.flush();
    }

    #[cfg(not(windows))]
    #[test]
    fn mcp_initialize_list_and_call_tools_end_to_end() {
        let store = std::env::temp_dir().join(format!("manis-mcp-test-{}", std::process::id()));
        if store.exists() {
            fs::remove_dir_all(&store).expect("clean stale dir");
        }
        fs::create_dir_all(&store).expect("create temp store");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&store, fs::Permissions::from_mode(0o700)).expect("chmod 700");
        }
        let mut group = ManagedPolicyGroup::new("policy-1", "Proxy").expect("valid policy");
        group.strategy = ManagedPolicyStrategy::Manual;
        save_managed_policy_in(&store, &group).expect("save policy");

        // Initialize handshake
        let init_reply = handle_jsonrpc_line(
            Some(&store),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .expect("init reply");
        let init_json: Value = serde_json::from_str(&init_reply).expect("parse init");
        assert_eq!(init_json["result"]["serverInfo"]["name"], "manis");

        // Notification yields no response
        assert!(
            handle_jsonrpc_line(
                Some(&store),
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .is_none()
        );

        // Explicit `"id": null` is still a JSON-RPC request and must receive a reply with id: null
        let null_id_reply = handle_jsonrpc_line(
            Some(&store),
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
        )
        .expect("explicit null id must receive a reply");
        let null_id_json: Value = serde_json::from_str(&null_id_reply).expect("parse null id");
        assert_eq!(null_id_json["id"], Value::Null);
        assert!(null_id_json["result"].is_object());

        // List tools
        let list_reply = handle_jsonrpc_line(
            Some(&store),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        )
        .expect("list reply");
        let list_json: Value = serde_json::from_str(&list_reply).expect("parse list");
        let tools = list_json["result"]["tools"]
            .as_array()
            .expect("tools array");
        assert_eq!(tools.len(), 13);

        // Seed persisted traffic telemetry and query via manis_get_traffic_stats
        seed_sample_traffic(&store);

        let traffic_reply = handle_jsonrpc_line(
            Some(&store),
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"manis_get_traffic_stats","arguments":{"range":"24h","node":"HK-01","include_series":false}}}"#,
        )
        .expect("traffic reply");
        let traffic_json: Value = serde_json::from_str(&traffic_reply).expect("parse traffic");
        assert_eq!(traffic_json["result"]["isError"], false);
        let traffic_text = traffic_json["result"]["content"][0]["text"]
            .as_str()
            .expect("traffic text");
        assert!(traffic_text.contains("\"total_bytes\": 5000"));
        assert!(traffic_text.contains("\"Cursor\""));

        // Call manis_select_policy + manis_status
        let select_reply = handle_jsonrpc_line(
            Some(&store),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"manis_select_policy","arguments":{"group":"Proxy","node":"JP-01"}}}"#,
        )
        .expect("select reply");
        let select_json: Value = serde_json::from_str(&select_reply).expect("parse select");
        assert_eq!(select_json["result"]["isError"], false);

        let status_reply = handle_jsonrpc_line(
            Some(&store),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"manis_status","arguments":{}}}"#,
        )
        .expect("status reply");
        let status_json: Value = serde_json::from_str(&status_reply).expect("parse status");
        assert_eq!(status_json["result"]["isError"], false);
        assert!(
            status_json["result"]["content"][0]["text"]
                .as_str()
                .expect("text")
                .contains("\"policy_group_count\": 1")
        );

        fs::remove_dir_all(&store).expect("cleanup");
    }
}
