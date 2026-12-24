# 多端功能对齐清单（Manis 3.0）

Manis 3.0 通过统一的纯 Rust 无头控制面（`crates/manis-service`）与各平台真原生前端（Android Jetpack Compose、macOS SwiftUI、Linux GTK4 + Libadwaita）实现 **手机端、macOS 端、Linux 端 100% 功能与视觉对齐**。

## 跨端核心能力对齐矩阵

| 领域 | Android (Compose M3) | macOS (SwiftUI) | Linux (GTK4 + Libadwaita) | 共享真源 |
| --- | --- | --- | --- | --- |
| **视觉系统** | Arctic Slate & Deep Carbon（零 Emoji） | Arctic Slate & Deep Carbon（零 Emoji） | Arctic Slate & Deep Carbon（零 Emoji） | `design-system/manis/tokens.json` |
| **便携配置** | `config.jsonc` (`manis-config-v2`) 预演校验 + SAF 文件导入导出 + 旧 `workspace.json` 自动迁移 | `config.jsonc` 预演校验 + `NSOpenPanel`/`NSSavePanel` 导入导出 | `config.jsonc` 预演校验 + 对话框编辑与导入导出 | `manis_service::config_jsonc` |
| **本机状态隔离** | `cache/local-state.json`（语言、节点选择、Tailscale、同步时间戳） | `cache/local-state.json` | `cache/local-state.json` | `manis_service::local_state` |
| **节点与策略 (`Nodes`)** | Hero 驾驶舱 + 吞吐量 Sparkline + 吸顶迷你条 + Bento 策略卡 + `ModalBottomSheet` 选择器 | Hero 驾驶舱 + `Canvas` Sparkline + 2 列 Bento 策略卡 + 搜索 Sheet + `MenuBarExtra` 浮窗 | Hero 驾驶舱 + Cairo Sparkline + 响应式 Bento 策略卡 + `AdwDialog` 选择器 + `ksni` 托盘 | `ManisService` |
| **路由规则 (`Rules`)** | Pipeline / Flow Lens 切换、复合 `AND` 规则构建器、本地规则组、远程 QX 规则源刷新、`FINAL` 兜底 | Pipeline / Flow Lens 切换、复合 `AND` 规则构建器、管线重排、远程规则源刷新、`FINAL` 兜底 | Pipeline / Flow Lens 切换、复合 `AND` 规则构建器、管线重排、远程规则源刷新、`FINAL` 兜底 | `ManisService` |
| **实时活动 (`Activity`)** | 实时连接流 + 3 段路由真值链路 + 分时段流量统计 | 实时连接流 + 3 段路由真值链路 + `Canvas` 流量柱状图与 Top-N 排行 | 实时连接流 + 3 段路由真值链路 + Cairo 流量柱状图与 Top-N 排行 | `ControlRequest::Connections` & `Traffic` |
| **诊断中心 (`Diagnostics`)** | 4 标签页：路由解释 `Explain`、实时 `DNS` (Fake-IP 检测)、路由审计 `Audit` (分流冲突预警)、结构化 `Logs` | 4 标签页：`Explain`、`DNS` (Fake-IP)、`Audit`、`Logs` (`⌘K` 直达) | 4 标签页：`Explain`、`DNS` (Fake-IP)、`Audit`、`Logs` | `ControlRequest::Explain` / `DnsQuery` / `AuditRoutes` / `Logs` |
| **系统接管与集成** | `ManisVpnService` + **Per-App VPN 分应用代理**（防自环）+ **Quick Settings 快捷磁贴** | System Proxy / Privileged Helper TUN + `MenuBarExtra(.window)` + 单实例唤醒 | System Proxy / Polkit `manis-linux-helper` TUN + `ksni` 托盘 + Wayland/Hyprland 平铺适配 | 平台原生集成 |
| **Agent CLI / MCP** | 本地同构 `ManisService` 指令协议 | `Manis.app/Contents/MacOS/Manis` 内置 `manis_try_run_cli()` | `manis` (`manis-gtk`) 内置 `manis_cli::try_run_from_env()` | `crates/manis-cli` |

## 统一 5 工作区导航结构

三端统一为完全一致的 5 个顶级工作区：
1. **节点与策略 (`Nodes`)**：连接状态、代理/路由模式、实时吞吐量曲线与策略组出口切换。
2. **路由规则 (`Rules`)**：Pipeline 顺序与 Flow Lens 流向双视角、复合 `AND` 规则、远程 QX 规则源与 `FINAL` 兜底。
3. **实时活动 (`Activity`)**：活跃连接的 3 段路由真值链路与分维度流量统计。
4. **诊断中心 (`Diagnostics`)**：`Explain`、`DNS` (Fake-IP)、`Audit` 与 `Logs` 四合一排障中心。
5. **设置 (`Settings`)**：订阅/单节点源（脱敏展示）、便携 `config.jsonc` 预演与导入导出、自定义 `DoH`、Tailscale、外观与语言。
