---
name: Manis
description: True-native multi-platform proxy routing workbench (Arctic Slate & Deep Carbon)
colors:
  # Manis UI 3.0 — Arctic Slate & Deep Carbon. design-system/manis/tokens.json is the single source of truth.
  surface-canvas-light: "#f5f6f8"
  surface-chrome-light: "#edeff3"
  surface-low-light: "#eef0f4"
  surface-elevated-light: "#ffffff"
  surface-high-light: "#e2e5ec"
  surface-overlay-light: "#ffffff"
  text-primary-light: "#0f172a"
  text-secondary-light: "#334155"
  text-tertiary-light: "#475569"
  outline-subtle-light: "#dce0e8"
  outline-strong-light: "#707b8e"
  action-primary-light: "#4338ca"
  action-primary-hover-light: "#3730a3"
  action-primary-active-light: "#312e81"
  action-on-primary-light: "#ffffff"
  action-soft-light: "#eef2ff"
  focus-ring-light: "#4338ca"
  button-bg-light: "#f1f3f7"
  button-hover-light: "#e6e9f0"
  button-active-light: "#dbe0ea"
  route-trace-light: "#6d28d9"
  route-soft-light: "#f3e8ff"
  status-success-light: "#0f763e"
  status-success-soft-light: "#e8f8ee"
  status-warning-light: "#924e04"
  status-warning-soft-light: "#fef5e7"
  status-error-light: "#c01b1b"
  status-error-soft-light: "#fef2f2"
  surface-canvas-dark: "#0b0c0f"
  surface-chrome-dark: "#111318"
  surface-low-dark: "#161920"
  surface-elevated-dark: "#14171d"
  surface-high-dark: "#212630"
  surface-overlay-dark: "#1b1f27"
  text-primary-dark: "#f3f5f9"
  text-secondary-dark: "#b4bcc8"
  text-tertiary-dark: "#94a3b8"
  outline-subtle-dark: "#262b36"
  outline-strong-dark: "#737e91"
  action-primary-dark: "#818cf8"
  action-primary-hover-dark: "#939dfa"
  action-primary-active-dark: "#a5b4fc"
  action-on-primary-dark: "#0b0c0f"
  action-soft-dark: "#191d38"
  focus-ring-dark: "#818cf8"
  button-bg-dark: "#1f242e"
  button-hover-dark: "#292f3b"
  button-active-dark: "#333a48"
  route-trace-dark: "#c4b5fd"
  route-soft-dark: "#231c38"
  status-success-dark: "#4ade80"
  status-success-soft-dark: "#11291e"
  status-warning-dark: "#fbbf24"
  status-warning-soft-dark: "#2b2111"
  status-error-dark: "#f87171"
  status-error-soft-dark: "#301619"
  danger-fill: "#c01b1b"
  danger-hover: "#9e1515"
  danger-active: "#7f1111"
  danger-label: "#ffffff"
typography:
  page-title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "22px"
    fontWeight: 700
    lineHeight: "30px"
  section-title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 600
    lineHeight: "22px"
  body:
    fontFamily: "system-ui, sans-serif"
    fontSize: "13.5px"
    fontWeight: 400
    lineHeight: "20px"
  label:
    fontFamily: "system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 500
    lineHeight: "18px"
  metadata:
    fontFamily: "system-ui, sans-serif"
    fontSize: "11.5px"
    fontWeight: 400
    lineHeight: "16px"
  data:
    fontFamily: "monospace"
    fontSize: "12px"
    fontWeight: 500
    lineHeight: "18px"
rounded:
  badge: "6px"
  control: "10px"
  row: "10px"
  card: "14px"
  sheet: "20px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "24px"
---
# Design System: Manis 3.0

> **Single Source of Truth**: [design-system/manis/MASTER.md](../design-system/manis/MASTER.md) +
> [design-system/manis/tokens.json](../design-system/manis/tokens.json), projected verbatim into:
> - macOS SwiftUI: `apps/macos/Sources/ManisKit/ManisTheme.swift`
> - Linux GTK4 + Libadwaita: `crates/manis-gtk/src/style.css`
> - Android Jetpack Compose: `android/app/src/main/java/dev/manis/app/ui/theme/Theme.kt`
> - Windows GPUI: `crates/manis-ui/src/theme.rs`

## Creative North Star — Arctic Slate & Deep Carbon

Manis 3.0 is a quiet, true-native multi-platform network routing workbench:
- **Arctic Slate (Light)** uses `#F5F6F8` canvas, crisp `#FFFFFF` elevated cards, and Electric Indigo (`#4338CA`) primary actions.
- **Deep Carbon (Dark)** uses `#0B0C0F` OLED canvas, layered `#14171D` / `#1B1F27` charcoal cards, and luminous Electric Indigo (`#818CF8`) actions.
- **The Route Accent Rule**: Royal/Lavender Violet (`#6D28D9` light / `#C4B5FD` dark) is reserved exclusively for the `rule -> policy group -> exit` Route Truth Chain.
- **Zero-Emoji Discipline**: All surfaces use native vector icon sets (SF Symbols on macOS, GTK Symbolic icons on Linux, VectorDrawable on Android) and the geometric brand mark (`assets/brand/manis-mark.svg`).
- **Tabular Monospace Telemetry**: Latency (`ms`), live rates, byte totals, IP addresses, and rule indices always render in tabular monospace digits.
- **Accessible Contrast**: Every normal text/status pair meets WCAG AA `>= 4.5:1` and every interactive control/focus border meets `>= 3.0:1` (automatically verified by `cargo test -p manis-ui theme::tests`).

## Aligned 5-Workspace Shell

1. **Nodes**: Hero Cockpit (Proxy Mode, Routing Mode, Live Throughput Sparkline) + Bento Policy Groups + searchable node picker.
2. **Rules**: Pipeline vs Flow Lens view switcher, Compound `AND` rule builder, pipeline priority reordering, remote rule sync, and `FINAL` fallback selector.
3. **Activity**: Live Connections with 3-segment Route Truth Chain + time-bucketed Traffic analytics chart & Top-N rankings.
4. **Diagnostics**: 4-tab Diagnostics Center (`Explain`, live `DNS` with Fake-IP badge, `Audit` for split-routing `DIRECT` leaks, structured `Logs`).
5. **Settings**: Redacted Subscriptions & VLESS Single Nodes, portable `config.jsonc` (`manis-config-v2`) dry-run validation & file import/export, Custom `DoH`, per-device Tailscale state (`cache/local-state.json`), appearance, and language.
