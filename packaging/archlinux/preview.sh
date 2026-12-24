#!/usr/bin/env bash
set -euo pipefail

# Side-by-side preview launcher for Manis 3.0 GTK4.
# Opens an isolated "Manis (Preview)" window alongside an already-running installed Manis
# without touching /usr/bin/manis, ~/.config/manis, ~/.local/share/manis, or active proxy routes.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

PREVIEW_DIR="/tmp/manis-preview-${USER:-$(id -un)}"
MODE="auto"
READONLY_PROXY=1

for arg in "$@"; do
  case "$arg" in
    --demo)
      MODE="demo"
      ;;
    --reset)
      MODE="reset"
      ;;
    --allow-proxy)
      READONLY_PROXY=0
      ;;
    -h|--help)
      cat <<'USAGE'
Usage: preview.sh [--demo] [--reset] [--allow-proxy]

Opens the newly built Manis GTK4 binary in an isolated sandbox directory so you can
inspect themes, drag-and-drop rule reordering, and all views side-by-side with your
installed Manis instance.

Options:
  --demo         Start with sample policy groups & rule groups (resets preview sandbox)
  --reset        Re-copy a fresh read-only snapshot from ~/.config/manis into sandbox
  --allow-proxy  Allow System Proxy / TUN takeover inside preview (only if no other
                 Manis instance is currently active)
USAGE
      exit 0
      ;;
    *)
      echo "Unknown option: $arg (use --help)" >&2
      exit 2
      ;;
  esac
done

BIN=""
for candidate in \
  "$REPO_ROOT/target/archlinux/release/manis-gtk" \
  "$REPO_ROOT/target/release/manis-gtk" \
  "$REPO_ROOT/target/debug/manis-gtk"; do
  if [[ -x "$candidate" ]]; then
    BIN="$candidate"
    break
  fi
done

if [[ -z "$BIN" ]]; then
  echo "manis-gtk binary not found; build with: cargo build -p manis-gtk --bin manis-gtk --release" >&2
  exit 1
fi

seed_demo_store() {
  mkdir -p "$PREVIEW_DIR/cache" "$PREVIEW_DIR/mihomo/proxy_providers"
  cat > "$PREVIEW_DIR/config.jsonc" <<'EOF'
{
  "format": "manis-config-v2",
  "routing": { "mode": "rule" },
  "subscriptions": [
    {
      "id": "source-1",
      "name": "主力机场订阅",
      "url": "https://sub.example.invalid/feed",
      "enabled": true
    }
  ],
  "nodes": [
    {
      "id": "saved-1",
      "name": "自建东京 VLESS",
      "url": "vless://11111111-1111-1111-1111-111111111111@jp.example.invalid:443?security=tls&sni=jp.example.invalid#Tokyo-VLESS",
      "enabled": true
    }
  ],
  "groups": [
    { "id": "policy-1", "name": "高速自动", "strategy": "latency", "matcher": "all" },
    { "id": "policy-2", "name": "AI 与开发", "strategy": "manual", "matcher": "all" },
    { "id": "policy-3", "name": "日本低延迟", "strategy": "manual", "matcher": "name", "filter": "日本" },
    { "id": "policy-4", "name": "香港专线", "strategy": "manual", "matcher": "name", "filter": "香港" }
  ],
  "rules": [
    {
      "type": "manual",
      "items": [
        { "target": "AI 与开发", "conditions": [{ "kind": "host-suffix", "parameter": "openai.com" }] },
        {
          "target": "AI 与开发",
          "conditions": [
            { "kind": "host-suffix", "parameter": "anthropic.com" },
            { "kind": "dst-port", "parameter": "443" }
          ]
        }
      ]
    },
    {
      "type": "local",
      "id": "local-rule-1",
      "name": "公司内网直连",
      "target": "DIRECT",
      "enabled": true,
      "items": [
        { "conditions": [{ "kind": "host-suffix", "parameter": "corp.internal" }] },
        { "conditions": [{ "kind": "host-suffix", "parameter": "local.dev" }] }
      ]
    },
    {
      "type": "remote",
      "id": "qx-rule-1",
      "name": "AI Services (QX)",
      "url": "https://rules.example.invalid/ai.list",
      "target": "AI 与开发",
      "enabled": true
    },
    {
      "type": "remote",
      "id": "qx-rule-2",
      "name": "China Direct (QX)",
      "url": "https://rules.example.invalid/cn.list",
      "target": "DIRECT",
      "enabled": true
    }
  ],
  "final": "高速自动",
  "proxyDns": [
    { "server": "https://1.1.1.1/dns-query", "enabled": true }
  ]
}
EOF
  cat > "$PREVIEW_DIR/mihomo/proxy_providers/subscription-1.yaml" <<'EOF'
proxies:
  - name: "香港 IEPL 01"
    type: trojan
    server: hk1.example.invalid
    port: 443
  - name: "香港 BGP 02"
    type: ss
    server: hk2.example.invalid
    port: 443
  - name: "日本东京 01"
    type: vless
    server: jp1.example.invalid
    port: 443
  - name: "日本大阪 02"
    type: hysteria2
    server: jp2.example.invalid
    port: 443
  - name: "新加坡直连 01"
    type: trojan
    server: sg1.example.invalid
    port: 443
  - name: "台湾台北 01"
    type: vmess
    server: tw1.example.invalid
    port: 443
  - name: "美国圣何塞 01"
    type: vless
    server: us1.example.invalid
    port: 443
  - name: "德国法兰克福 01"
    type: hysteria2
    server: de1.example.invalid
    port: 443
EOF
  cat > "$PREVIEW_DIR/cache/benchmarks.state" <<'EOF'
{
  "version": 1,
  "benchmarks": {},
  "node_latencies": {
    "香港 IEPL 01": { "delay_ms": 38, "measured_at_epoch_secs": 1766100000 },
    "香港 BGP 02": { "delay_ms": 54, "measured_at_epoch_secs": 1766100000 },
    "日本东京 01": { "delay_ms": 62, "measured_at_epoch_secs": 1766100000 },
    "日本大阪 02": { "delay_ms": 79, "measured_at_epoch_secs": 1766100000 },
    "新加坡直连 01": { "delay_ms": 88, "measured_at_epoch_secs": 1766100000 },
    "台湾台北 01": { "delay_ms": 112, "measured_at_epoch_secs": 1766100000 },
    "美国圣何塞 01": { "delay_ms": 186, "measured_at_epoch_secs": 1766100000 },
    "德国法兰克福 01": { "delay_ms": 248, "measured_at_epoch_secs": 1766100000 },
    "自建东京 VLESS": { "delay_ms": 71, "measured_at_epoch_secs": 1766100000 }
  }
}
EOF
  cat > "$PREVIEW_DIR/cache/local-state.json" <<'EOF'
{
  "language": "zh-CN",
  "nodeSelections": {
    "global": { "source": "source-1", "node": "香港 IEPL 01" },
    "policies": {
      "高速自动": "香港 IEPL 01",
      "AI 与开发": "美国圣何塞 01",
      "日本低延迟": "日本东京 01",
      "香港专线": "香港 IEPL 01"
    }
  }
}
EOF
  chmod 700 "$PREVIEW_DIR" "$PREVIEW_DIR/cache" "$PREVIEW_DIR/mihomo" "$PREVIEW_DIR/mihomo/proxy_providers"
  chmod 600 "$PREVIEW_DIR/config.jsonc" "$PREVIEW_DIR/cache/local-state.json" "$PREVIEW_DIR/cache/benchmarks.state" "$PREVIEW_DIR/mihomo/proxy_providers/subscription-1.yaml"
}

snapshot_live_store() {
  local live_cfg_dir="${XDG_CONFIG_HOME:-$HOME/.config}/manis"
  local live_data_dir="${XDG_DATA_HOME:-$HOME/.local/share}/manis"
  if [[ -f "$live_cfg_dir/config.jsonc" ]]; then
    mkdir -p "$PREVIEW_DIR/cache"
    chmod 700 "$PREVIEW_DIR" "$PREVIEW_DIR/cache"
    cp "$live_cfg_dir/config.jsonc" "$PREVIEW_DIR/config.jsonc"
    chmod 600 "$PREVIEW_DIR/config.jsonc"
    if [[ -f "$live_data_dir/cache/local-state.json" ]]; then
      cp "$live_data_dir/cache/local-state.json" "$PREVIEW_DIR/cache/local-state.json"
      chmod 600 "$PREVIEW_DIR/cache/local-state.json"
    elif [[ -f "$live_cfg_dir/cache/local-state.json" ]]; then
      cp "$live_cfg_dir/cache/local-state.json" "$PREVIEW_DIR/cache/local-state.json"
      chmod 600 "$PREVIEW_DIR/cache/local-state.json"
    fi
    if [[ -d "$live_data_dir/qx-rule-cache" ]]; then
      mkdir -p "$PREVIEW_DIR/qx-rule-cache"
      chmod 700 "$PREVIEW_DIR/qx-rule-cache"
      cp -R "$live_data_dir/qx-rule-cache/." "$PREVIEW_DIR/qx-rule-cache/" 2>/dev/null || true
      find "$PREVIEW_DIR/qx-rule-cache" -type f -exec chmod 600 {} +
    fi
    if [[ -d "$live_data_dir/mihomo/proxy_providers" ]]; then
      mkdir -p "$PREVIEW_DIR/mihomo/proxy_providers"
      chmod 700 "$PREVIEW_DIR/mihomo" "$PREVIEW_DIR/mihomo/proxy_providers"
      cp "$live_data_dir/mihomo/proxy_providers"/*.yaml "$PREVIEW_DIR/mihomo/proxy_providers/" 2>/dev/null || true
      find "$PREVIEW_DIR/mihomo/proxy_providers" -type f -exec chmod 600 {} +
    fi
    if [[ -f "$live_data_dir/cache/benchmarks.state" ]]; then
      cp "$live_data_dir/cache/benchmarks.state" "$PREVIEW_DIR/cache/benchmarks.state"
      chmod 600 "$PREVIEW_DIR/cache/benchmarks.state"
    fi
    if "$BIN" config validate "$PREVIEW_DIR/config.jsonc" --json >/dev/null 2>&1; then
      return 0
    fi
    rm -rf "$PREVIEW_DIR"
  fi
  seed_demo_store
}

if [[ "$MODE" == "demo" ]]; then
  rm -rf "$PREVIEW_DIR"
  seed_demo_store
elif [[ "$MODE" == "reset" || ! -f "$PREVIEW_DIR/config.jsonc" ]]; then
  rm -rf "$PREVIEW_DIR"
  snapshot_live_store
fi

export MANIS_STORE_DIR="$PREVIEW_DIR"
if [[ "$READONLY_PROXY" == "1" ]]; then
  export MANIS_PREVIEW_READONLY_PROXY=1
else
  unset MANIS_PREVIEW_READONLY_PROXY || true
fi

exec "$BIN"
