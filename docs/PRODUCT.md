# Product

## Platform

True-native multi-platform (`macOS`, `Linux`, `Android`, and `Windows`), powered by a single pure-Rust headless core.

## Stack

Manis separates the domain/runtime core from platform-native presentation:
- **Unified Pure-Rust Core (`crates/manis-service`)**: Owns portable `config.jsonc` (`manis-config-v2`), per-device `cache/local-state.json` (`0o600`), Mihomo profile compilation, subscription & remote QX rule sync, deterministic routing `Explain` / `DNS` / `Audit` / `Traffic`, managed engine orchestration, and the local Unix-socket Control API.
- **Headless Agent Surface (`crates/manis-cli`)**: Provides 13 structured CLI subcommands and a stdio MCP server (`manis mcp`), shared identically by the desktop binaries and standalone `manis`.
- **Native Per-Platform UIs**:
  - **macOS (13.0+)**: Swift + **SwiftUI** (`apps/macos/`, `ManisMac` + reusable `ManisKit`) bridged through `crates/manis-ffi` (`libmanis_ffi.a`), with `NavigationSplitView`, `MenuBarExtra(.window)`, native `Settings`, and `ManisPrivilegedHelper`.
  - **Linux**: Rust + **GTK4 + Libadwaita** (`crates/manis-gtk`) with `AdwNavigationSplitView`, `ksni` StatusNotifierItem tray, Wayland/Hyprland tiling adaptation, and Polkit `manis-linux-helper`.
  - **Android**: Kotlin + **Jetpack Compose + Material 3** (`android/`) bridged through `crates/manis-android` JNI into `manis-service`, with `VpnService`, Per-App VPN filtering, and Quick Settings Tile.
  - **Windows**: Rust + **GPUI** (`crates/manis-ui`), also hosting the offscreen snapshot fixture harness.

## Users

Primary users are desktop and mobile proxy users who understand the intent of “some traffic should use one route and other traffic another,” without wanting to hand-edit Clash/Mihomo YAML or lose visibility into why a connection took a given exit.

## Product Purpose

Make rule-based proxy routing understandable, verifiable, and consistent across every device. Users manage ordered rules and policy groups in portable `config.jsonc`, and inspect the actual `rule -> policy group -> exit` chain live or offline.

## Positioning

The product treats `rule -> policy group -> exit` as the primary visible object across Nodes, Rules (Pipeline & Flow Lens), Activity (3-segment Route Truth Chain), and the 4-tab Diagnostics Center (Explain, Live DNS with Fake-IP detection, Route Audit, and Logs).

## Capabilities and Constraints

- 100% aligned 5-workspace experience across Android, macOS, and Linux (`Nodes`, `Rules`, `Activity`, `Diagnostics`, `Settings`).
- Ordered rule pipeline with Compound `AND` rules (up to 4 conditions), Pipeline vs Flow Lens switching, remote QX rule source sync, and explicit `FINAL` fallback.
- Policy groups supporting manual selection and automatic latency testing, with searchable candidate pickers and live throughput sparklines.
- Live connection stream with 3-segment Route Truth Chain and time-bucketed traffic analytics (`24h` / `7d` / `30d` by node, app, rule, or domain).
- Built-in 4-tab Diagnostics Center: deterministic `Explain`, live Mihomo `DNS` query with Fake-IP (`198.18.0.0/15`) detection, `Audit` for split-routing `DIRECT` leaks, and structured `Logs`.
- Portable `config.jsonc` (`manis-config-v2`) with dry-run validation & file import/export, strictly isolated from per-device state (`cache/local-state.json`, Tailscale identity, UI language, node selections).
- Unprivileged GUI everywhere: privileged TUN/DNS operations remain isolated in signed/audited helpers (`ManisPrivilegedHelper` on macOS, `manis-linux-helper` via Polkit on Linux, Android `VpnService`).

## Brand Commitments

`Manis` is the confirmed product and repository name, taken from the Latin genus name for Asian pangolins. The visual baseline is **Manis UI 3.0 — Arctic Slate & Deep Carbon**, defined in [design-system/manis/MASTER.md](../design-system/manis/MASTER.md) and [design-system/manis/tokens.json](../design-system/manis/tokens.json): Arctic Slate light surfaces (`#F5F6F8` / `#FFFFFF`), Deep Carbon OLED dark surfaces (`#0B0C0F` / `#14171D`), Electric Indigo primary actions, dedicated Royal/Lavender Violet for routing traces, tabular monospace telemetry, and zero emojis across all native interfaces. The geometric mark in `assets/brand/manis-mark.svg` is used as the compact vector product mark across every platform.

## Product Principles

1. Explain the route before exposing engine terminology.
2. Make common policy changes one obvious action away.
3. Keep all platforms truly native in feel while sharing one Rust source of truth.
4. Keep portable routing configuration (`config.jsonc`) cleanly separated from device-local state (`local-state.json`).
5. Keep the GUI unprivileged and redact all credentials across agent and diagnostic surfaces by default.

## Accessibility & Inclusion

All core operations support keyboard and pointer/touch interaction (`>= 48dp` touch targets on mobile); color is never the sole carrier of health or routing state. Light/dark modes, WCAG AA `>= 4.5:1` contrast, tabular numbers, and platform text scaling are first-class requirements.
