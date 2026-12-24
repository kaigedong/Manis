# Manis UI 3.0 — Master Design System

> **Creative North Star: "Arctic Slate & Deep Carbon"（极地石板与深碳 · 真原生多端精密路由工作台）**
>
> Manis 3.0 采用 **统一纯 Rust 无头控制面（`crates/manis-service`）+ 各平台真原生界面（macOS `SwiftUI` / Linux `GTK4 + Libadwaita` / Android `Jetpack Compose Material 3` / Windows `GPUI`）** 架构。所有平台共享 100% 一致的视觉 token、5 大核心工作区、路由真值语义与零 Emoji 矢量图标纪律，同时彻底遵循每个操作系统的原生窗口材质、系统托盘/菜单栏、导航骨架与交互人体工学。

---

## 1. 架构与平台原生落位

| 平台 | 原生技术栈 | 桥接层 | 平台原生特性 |
| --- | --- | --- | --- |
| **macOS (13.0+)** | Swift + **SwiftUI** (`apps/macos/`) | `crates/manis-ffi` (`libmanis_ffi.a`) | `NavigationSplitView` 毛玻璃侧栏、`MenuBarExtra(.window)` 菜单栏浮窗、原生 `Settings`、`⌘1-3` / `⌘K` / `⌘,` 快捷键、原生 `ManisPrivilegedHelper` |
| **Linux** | Rust + **GTK4 + Libadwaita** (`crates/manis-gtk`) | 直连 `manis-service` | `AdwNavigationSplitView` 响应式断点（`740sp`）、`AdwPreferencesPage`、`ksni` StatusNotifierItem 托盘、Hyprland/Sway 平铺窗口自适应、Polkit `manis-linux-helper` |
| **Android** | Kotlin + **Jetpack Compose + Material 3** (`android/`) | `crates/manis-android` (JNI -> `manis-service`) | 滚动吸顶迷你条、`ModalBottomSheet` 策略节点选择器、Per-App VPN 分应用代理、Quick Settings 磁贴、便携 `config.jsonc` 文件导入导出 |
| **Windows** | Rust + **GPUI** (`crates/manis-ui`) | 直连 `manis-service` | 保留 Windows 桌面构建与离屏视觉回归测试框架 |
| **Headless / AI** | Rust `manis-cli` (`crates/manis-cli`) | 本地 Control API + `manis-service` | 13 个结构化 `--json` CLI 子命令与内置 stdio `manis mcp` 服务器 |

---

## 2. 视觉语言与色彩系统（WCAG AA/AAA 数学校验）

单一真源为 [tokens.json](tokens.json)，直译到：
- macOS：`apps/macos/Sources/ManisKit/ManisTheme.swift`
- Linux：`crates/manis-gtk/src/style.css`
- Android：`android/app/src/main/java/dev/manis/app/ui/theme/Theme.kt`
- Windows：`crates/manis-ui/src/theme.rs`（含 10 项自动 WCAG 对比度单元测试）

### 2.1 语义色板对照表

| 语义角色 | Light (Arctic Slate) | Dark (Deep Carbon) | 对比度保障 | 唯一用途 |
| --- | --- | --- | --- | --- |
| `surface.canvas` | `#F5F6F8` | `#0B0C0F` | — | 主画布底色 |
| `surface.chrome` | `#EDEFF3` | `#111318` | — | 侧边导航栏、顶栏、底栏 |
| `surface.low` | `#EEF0F4` | `#161920` | — | 分段控件槽位、输入框底、图表底板 |
| `surface.elevated` | `#FFFFFF` | `#14171D` | — | Bento 策略组卡、规则块、设置卡片 |
| `surface.high` | `#E2E5EC` | `#212630` | — | 悬停、按压、次级抬升 |
| `surface.overlay` | `#FFFFFF` | `#1B1F27` | — | 弹窗、Sheet、菜单栏浮窗、编辑器 |
| `text.primary` | `#0F172A` | `#F3F5F9` | `>= 16:1` | 标题、节点名、规则主体、主指标 |
| `text.secondary` | `#334155` | `#B4BCC8` | `>= 8.4:1` | 说明文案、策略标签、协议类型 |
| `text.tertiary` | `#475569` | `#94A3B8` | `>= 5.6:1` | 元数据、时间戳、空态提示（全表面 `>= 4.5:1`） |
| `accent.primary` | `#4338CA` | `#818CF8` | `>= 6.8:1` (配 `onPrimary`) | **电光靛蓝**：主 CTA、当前选中项、焦点环 |
| `accent.soft` | `#EEF2FF` | `#191D38` | `>= 4.5:1` (配 `primary`) | 选中行底色、激活胶囊 |
| `route.trace` | `#6D28D9` | `#C4B5FD` | `>= 7.2:1` (配 `route.soft`) | **皇家紫（路由专属色）**：仅用于 `规则 -> 策略组 -> 出口` 真值链路 |
| `status.success` | `#0F763E` | `#4ADE80` | `>= 4.5:1` | 已连通、低延迟 `< 120ms` |
| `status.warning` | `#924E04` | `#FBBF24` | `>= 4.5:1` | 中延迟 `120–350ms`、Fake-IP / 分流冲突警告 |
| `status.error` | `#C01B1B` | `#F87171` | `>= 4.5:1` | 高延迟 `> 350ms`、错误、破坏性操作 |

> **严格色彩与图标纪律**：
> 1. **零 Emoji 原则（Zero Emoji）**：全端界面严禁出现任何 Emoji（含国旗与状态 Emoji），统一使用平台矢量图标（SF Symbols / GTK Symbolic / Android VectorDrawable）与官方矢量品牌轮廓 `assets/brand/manis-mark.svg`。
> 2. **路由专属色**：`route.trace`（皇家紫 / 薰衣草紫）仅用于路由命中链路与目标策略胶囊。
> 3. **等宽表格数字（Tabular Mono）**：所有速率、延迟（`ms`）、连接数、流量、IP 与规则序号强制使用等宽数字字体，杜绝实时刷新抖动。

---

## 3. 跨端对齐的 5 大工作区

手机端（Android）、macOS 端、Linux 端拥有完全一致的信息架构与功能闭环：

| 顺序 | 工作区 | 图标语义 | 核心功能（三端 100% 对齐） |
| --- | --- | --- | --- |
| 1 | **节点与策略 (`Nodes`)** | Network / Globe | Hero 连接驾驶舱（Off / System / TUN 或 VPN）、Rule / Global / Direct 分段切换、实时吞吐量折线图（Sparkline）、Bento 策略组卡片与可搜索节点选择器（Android 额外提供 Per-App VPN 入口与滚动吸顶迷你条） |
| 2 | **路由规则 (`Rules`)** | Branch / Layers | **管线顺序（Pipeline）vs 流向视图（Flow Lens）** 双视角切换、多条件复合 `AND` 规则构建器（最多 4 条件）、手动/本地/远程规则块排序与启停、远程 QX 规则源一键刷新、`FINAL` 兜底策略选择 |
| 3 | **实时活动 (`Activity`)** | Waveform / Pulse | 实时连接流与 **3 段路由真值链路**（`[规则] -> [策略组] -> [出口]`）、主机/进程筛选、分时段流量柱状图（`24h` / `7d` / `30d`）及按节点/应用/规则/域名维度的 Top-N 占比条 |
| 4 | **诊断中心 (`Diagnostics`)** | Stethoscope | 4 标签页诊断台：① **路由解释 (`Explain`)** 4 步决策链 + 实测连接比对；② **实时 DNS** 与 `198.18.0.0/15` Fake-IP 高亮检测；③ **路由审计 (`Audit`)** 进程分流冲突与 `DIRECT` 泄漏预警；④ **结构化日志 (`Logs`)** 级别/域名过滤 |
| 5 | **设置 (`Settings`)** | Sliders | 订阅源与 VLESS 单节点管理（默认脱敏 URL 主机）、便携 `config.jsonc` (`manis-config-v2`) 预演校验与文件导入/导出、自定义代理 `DoH`、本机隔离的 Tailscale 配置（`cache/local-state.json`）、外观与多语言切换 |

---

## 4. 签名组件（Signature Components）

1. **Hero Cockpit + Live Throughput Sparkline**：将连接控制、代理/路由模式切换、活跃连接数与 30 点双轨实时吞吐量曲线（下载主色渐变面积 + 上行路由紫细线）凝聚在首屏驾驶舱。
2. **Route Truth Chain（3 段路由真值链路）**：`[命中规则] -> [策略组] -> [最终出口]`，明确区分静态预测与实时内核观测。
3. **Pipeline vs Flow Lens**：支持从“自上而下匹配顺序”一键切换至“按目标策略汇总的流量归口视图”，快速检查哪些规则流向同一策略组。
4. **4-Tab Diagnostics Center**：把原本仅存在于 CLI 的 `explain` / `dns` / `audit` / `logs` 全部一等可视化呈现到三端原生界面。
