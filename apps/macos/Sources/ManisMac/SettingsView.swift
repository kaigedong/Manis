import AppKit
import ManisKit
import SwiftUI
import UniformTypeIdentifiers

struct SettingsView: View {
    @EnvironmentObject private var store: ManisStore

    @State private var expandConfig = true
    @State private var expandGeneral = true
    @State private var expandSources = false
    @State private var expandRemoteRules = false
    @State private var expandTailscale = false
    @State private var expandCore = false

    @State private var showPortableConfigSheet = false
    @State private var showSubscriptionSheet = false
    @State private var editingSubscription: RedactedSubscriptionData?
    @State private var showSingleNodeSheet = false
    @State private var editingSingleNode: RedactedSingleNodeData?
    @State private var showRemoteSourceSheet = false

    @State private var pendingImportText: String?
    @State private var pendingImportSummary: ValidateConfigData?
    @State private var showImportConfirmAlert = false
    @State private var importErrorText: String?

    @State private var tsEnabled: Bool = false
    @State private var tsHostname: String = ""
    @State private var tsAuthKey: String = ""
    @State private var tsControlUrl: String = ""
    @State private var tsExitNode: String = ""
    @State private var tsSubnetsText: String = ""

    private var availableTargets: [String] {
        var list = store.snapshot.policies.groups.map(\.name)
        for builtin in ["DIRECT", "REJECT"] where !list.contains(builtin) {
            list.append(builtin)
        }
        return list
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                portableConfigCard
                generalCard
                proxySourcesCard
                remoteRulesCard
                tailscaleCard
                coreAndAboutCard
            }
            .frame(maxWidth: 880, alignment: .leading)
            .padding(16)
        }
        .background(ManisTheme.canvas)
        .onAppear(perform: hydrateFields)
        .onChange(of: store.snapshot.revision) { _ in
            hydrateFields()
        }
        .sheet(isPresented: $showSubscriptionSheet) {
            SubscriptionEditorSheet(
                existing: editingSubscription,
                dnsInfo: editingSubscription.flatMap { sub in
                    store.snapshot.subscriptionDns.first(where: { $0.id == sub.id })
                }
            )
            .environmentObject(store)
        }
        .sheet(isPresented: $showSingleNodeSheet) {
            SingleNodeEditorSheet(existing: editingSingleNode)
                .environmentObject(store)
        }
        .sheet(isPresented: $showRemoteSourceSheet) {
            RemoteRuleSourceSheet(availableTargets: availableTargets)
                .environmentObject(store)
        }
        .sheet(isPresented: $showPortableConfigSheet) {
            PortableConfigEditorSheet()
                .environmentObject(store)
        }
        .alert(
            ManisFormat.tr(store.zh, "确认导入便携配置", "Confirm Portable Config Import"),
            isPresented: $showImportConfirmAlert
        ) {
            Button(ManisFormat.tr(store.zh, "取消", "Cancel"), role: .cancel) {
                pendingImportText = nil
                pendingImportSummary = nil
            }
            Button(ManisFormat.tr(store.zh, "确认导入并生效", "Import & Apply")) {
                if let text = pendingImportText {
                    _ = store.importPortableConfig(text)
                }
                pendingImportText = nil
                pendingImportSummary = nil
            }
        } message: {
            if let summary = pendingImportSummary {
                Text(
                    ManisFormat.tr(
                        store.zh,
                        "预演校验通过：\n• 订阅源：\(summary.subscriptions)  • 单节点：\(summary.singleNodes)\n• 策略组：\(summary.policyGroups)  • 本地规则组：\(summary.localRuleGroups)\n• 远程规则源：\(summary.ruleSources)  • 手动规则：\(summary.manualRules)\n\n导入前将自动备份当前 config.jsonc，本机 Tailscale 身份保持不变。",
                        "Dry-run validation passed:\n• Subscriptions: \(summary.subscriptions)  • Single nodes: \(summary.singleNodes)\n• Policy groups: \(summary.policyGroups)  • Local rule groups: \(summary.localRuleGroups)\n• Remote sources: \(summary.ruleSources)  • Manual rules: \(summary.manualRules)\n\nCurrent config.jsonc will be backed up automatically. Per-device Tailscale state is preserved."
                    )
                )
            }
        }
    }

    // MARK: - 1. Portable Config (config.jsonc)

    private var portableConfigCard: some View {
        CollapsibleSettingsSection(
            icon: "doc.text",
            title: ManisFormat.tr(store.zh, "配置导入与导出 (config.jsonc)", "Config Import & Export (config.jsonc)"),
            summary: "manis-config-v2",
            isExpanded: $expandConfig
        ) {
            VStack(alignment: .leading, spacing: 10) {
                Text(
                    ManisFormat.tr(
                        store.zh,
                        "跨设备迁移完整 config.jsonc（包含订阅、节点 DoH、单节点、策略组与规则管道；不含本机 Tailscale 密钥）。导入前会先执行预演校验并自动备份。",
                        "Migrate complete config.jsonc across devices (subscriptions, per-subscription DoH, single nodes, policies, and rules; never leaks per-device secrets). Imports dry-run validate and auto-backup first."
                    )
                )
                .font(.system(size: 11.5))
                .foregroundColor(ManisTheme.inkSecondary)

                if let importErrorText, !importErrorText.isEmpty {
                    HStack(spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundColor(ManisTheme.danger)
                        Text(importErrorText)
                            .font(.system(size: 11.5, design: .monospaced))
                            .foregroundColor(ManisTheme.danger)
                        Spacer()
                        Button {
                            self.importErrorText = nil
                        } label: {
                            Image(systemName: "xmark")
                                .font(.system(size: 10))
                        }
                        .buttonStyle(.borderless)
                    }
                    .padding(8)
                    .background(ManisTheme.dangerSoft)
                    .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                }

                HStack(spacing: 8) {
                    Button {
                        importConfigFile()
                    } label: {
                        Label(ManisFormat.tr(store.zh, "导入文件", "Import File"), systemImage: "square.and.arrow.down")
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(ManisTheme.accent)
                    .controlSize(.small)

                    Button {
                        exportConfigFile()
                    } label: {
                        Label(ManisFormat.tr(store.zh, "导出文件", "Export File"), systemImage: "square.and.arrow.up")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Button {
                        showPortableConfigSheet = true
                    } label: {
                        Label(ManisFormat.tr(store.zh, "JSONC 编辑器", "JSONC Editor"), systemImage: "curlybraces")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Spacer()
                }
            }
        }
    }

    // MARK: - 2. Appearance, Language & Startup

    private var generalCard: some View {
        CollapsibleSettingsSection(
            icon: "slider.horizontal.3",
            title: ManisFormat.tr(store.zh, "外观、语言与启动", "Appearance, Language & Startup"),
            summary: store.appearance.title(zh: store.zh),
            isExpanded: $expandGeneral
        ) {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(ManisFormat.tr(store.zh, "主题外观", "Appearance"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundColor(ManisTheme.inkPrimary)
                    Spacer()
                    Picker("", selection: $store.appearance) {
                        ForEach(ManisAppearanceMode.allCases) { mode in
                            Text(mode.title(zh: store.zh)).tag(mode)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(width: 240)
                }

                Divider().opacity(0.4)

                HStack {
                    Text(ManisFormat.tr(store.zh, "界面语言", "Language"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundColor(ManisTheme.inkPrimary)
                    Spacer()
                    Picker("", selection: Binding(
                        get: { store.snapshot.language },
                        set: { store.setLanguage($0) }
                    )) {
                        Text(ManisFormat.tr(store.zh, "跟随系统", "System")).tag("system")
                        Text("English").tag("en")
                        Text("简体中文").tag("zh")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(width: 240)
                }

                Divider().opacity(0.4)

                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(ManisFormat.tr(store.zh, "开机自动启动", "Launch at Login"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundColor(ManisTheme.inkPrimary)
                        Text(ManisFormat.tr(store.zh, "随系统登录自动常驻菜单栏", "Start in menu bar on login"))
                            .font(.system(size: 11))
                            .foregroundColor(ManisTheme.inkMuted)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(
                        get: { store.snapshot.startup.launchAtLogin },
                        set: { store.setStartupPreferences(launchAtLogin: $0) }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
                }

                Divider().opacity(0.4)

                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(ManisFormat.tr(store.zh, "启动自动连接", "Auto-Connect on Startup"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundColor(ManisTheme.inkPrimary)
                        Text(ManisFormat.tr(store.zh, "启动应用后自动恢复上次代理模式", "Restore proxy connection when app starts"))
                            .font(.system(size: 11))
                            .foregroundColor(ManisTheme.inkMuted)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(
                        get: { store.snapshot.startup.autoConnect },
                        set: { store.setStartupPreferences(autoConnect: $0) }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
                }
            }
        }
    }

    // MARK: - 3. Proxy Sources (Subscriptions + Per-Sub DoH + Single Nodes)

    private var proxySourcesCard: some View {
        let subs = store.snapshot.config.subscriptions
        let singles = store.snapshot.config.singleNodes
        let summary = ManisFormat.tr(
            store.zh,
            "\(subs.count) 订阅 · \(singles.count) 单节点",
            "\(subs.count) subs · \(singles.count) nodes"
        )
        return CollapsibleSettingsSection(
            icon: "network",
            title: ManisFormat.tr(store.zh, "代理来源（订阅与单节点）", "Proxy Sources (Subscriptions & Nodes)"),
            summary: summary,
            isExpanded: $expandSources
        ) {
            VStack(alignment: .leading, spacing: 10) {
                Text(
                    ManisFormat.tr(
                        store.zh,
                        "节点域名 DoH 归属每个订阅条目管理；点击编辑可切换「跟随订阅（自动）」或手动指定国内直连 DoH。",
                        "Node hostname DoH is configured per subscription; edit any subscription to switch between Auto and Manual domestic-direct DoH."
                    )
                )
                .font(.system(size: 11))
                .foregroundColor(ManisTheme.inkSecondary)

                if subs.isEmpty && singles.isEmpty {
                    Text(ManisFormat.tr(store.zh, "尚未配置订阅或单节点。", "No subscriptions or single nodes configured yet."))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkMuted)
                }

                ForEach(subs) { sub in
                    HStack(spacing: 8) {
                        Toggle("", isOn: Binding(
                            get: { sub.enabled },
                            set: { store.toggleSubscription(id: sub.id, enabled: $0) }
                        ))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .labelsHidden()

                        VStack(alignment: .leading, spacing: 2) {
                            Text(sub.name)
                                .font(.system(size: 12.5, weight: .semibold))
                                .foregroundColor(sub.enabled ? ManisTheme.inkPrimary : ManisTheme.inkMuted)
                            Text(sub.urlHost ?? "redacted")
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundColor(ManisTheme.inkMuted)
                        }

                        Spacer()

                        if sub.customProxyDns {
                            ManisPill(
                                ManisFormat.tr(store.zh, "DoH 自定义", "DoH Custom"),
                                foreground: ManisTheme.accent,
                                background: ManisTheme.accentSoft
                            )
                        } else if sub.proxyDnsCount > 0 {
                            ManisPill(
                                ManisFormat.tr(store.zh, "DoH 订阅 \(sub.proxyDnsCount)", "DoH Sub \(sub.proxyDnsCount)"),
                                foreground: ManisTheme.inkSecondary,
                                background: ManisTheme.surfaceSubtle
                            )
                        } else {
                            ManisPill(
                                ManisFormat.tr(store.zh, "DoH 自动", "DoH Auto"),
                                foreground: ManisTheme.inkMuted,
                                background: ManisTheme.surfaceSubtle
                            )
                        }

                        Button {
                            store.refreshSubscription(id: sub.id)
                        } label: {
                            Image(systemName: "arrow.clockwise")
                                .font(.system(size: 11.5))
                        }
                        .buttonStyle(.borderless)
                        .help(ManisFormat.tr(store.zh, "刷新订阅节点", "Refresh Subscription"))

                        Button {
                            editingSubscription = sub
                            showSubscriptionSheet = true
                        } label: {
                            Image(systemName: "slider.horizontal.3")
                                .font(.system(size: 11.5))
                        }
                        .buttonStyle(.borderless)
                        .help(ManisFormat.tr(store.zh, "编辑订阅与节点 DoH", "Edit Subscription & DoH"))

                        Button(role: .destructive) {
                            store.removeSubscription(id: sub.id)
                        } label: {
                            Image(systemName: "trash")
                                .font(.system(size: 11.5))
                        }
                        .buttonStyle(.borderless)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .background(ManisTheme.surfaceSubtle)
                    .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                }

                ForEach(singles) { node in
                    HStack(spacing: 8) {
                        Toggle("", isOn: Binding(
                            get: { node.enabled },
                            set: { store.toggleSingleNode(id: node.id, enabled: $0) }
                        ))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .labelsHidden()

                        Image(systemName: "point.3.connected.trianglepath.dotted")
                            .font(.system(size: 11.5))
                            .foregroundColor(ManisTheme.inkSecondary)

                        Text(node.name)
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundColor(node.enabled ? ManisTheme.inkPrimary : ManisTheme.inkMuted)

                        Spacer()

                        Button {
                            editingSingleNode = node
                            showSingleNodeSheet = true
                        } label: {
                            Image(systemName: "pencil")
                                .font(.system(size: 11.5))
                        }
                        .buttonStyle(.borderless)
                        .help(ManisFormat.tr(store.zh, "编辑单节点", "Edit Single Node"))

                        Button(role: .destructive) {
                            store.removeSingleNode(id: node.id)
                        } label: {
                            Image(systemName: "trash")
                                .font(.system(size: 11.5))
                        }
                        .buttonStyle(.borderless)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .background(ManisTheme.surfaceSubtle)
                    .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                }

                HStack(spacing: 8) {
                    Button {
                        editingSubscription = nil
                        showSubscriptionSheet = true
                    } label: {
                        Label(ManisFormat.tr(store.zh, "添加订阅", "Add Subscription"), systemImage: "plus")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Button {
                        editingSingleNode = nil
                        showSingleNodeSheet = true
                    } label: {
                        Label(ManisFormat.tr(store.zh, "添加 VLESS 节点", "Add VLESS Node"), systemImage: "link.badge.plus")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Spacer()
                }
            }
        }
    }

    // MARK: - 4. Remote Rule Sources

    private var remoteRulesCard: some View {
        let sources = store.snapshot.rules.remoteSources
        let summary = ManisFormat.tr(store.zh, "\(sources.count) 个规则源", "\(sources.count) sources")
        return CollapsibleSettingsSection(
            icon: "arrow.triangle.branch",
            title: ManisFormat.tr(store.zh, "远程规则源", "Remote Rule Sources"),
            summary: summary,
            isExpanded: $expandRemoteRules
        ) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button {
                        store.refreshRemoteRuleSources()
                    } label: {
                        Label(ManisFormat.tr(store.zh, "刷新全部", "Refresh All"), systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Button {
                        showRemoteSourceSheet = true
                    } label: {
                        Label(ManisFormat.tr(store.zh, "添加远程源", "Add Remote Source"), systemImage: "plus")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Spacer()
                }

                if sources.isEmpty {
                    Text(ManisFormat.tr(store.zh, "尚未添加远程规则源。", "No remote rule sources added yet."))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkMuted)
                } else {
                    ForEach(sources) { src in
                        HStack(spacing: 8) {
                            Toggle("", isOn: Binding(
                                get: { src.enabled },
                                set: { store.toggleRuleBlock(blockId: src.id, enabled: $0) }
                            ))
                            .toggleStyle(.switch)
                            .controlSize(.small)
                            .labelsHidden()

                            VStack(alignment: .leading, spacing: 1) {
                                Text(src.name)
                                    .font(.system(size: 12.5, weight: .semibold))
                                    .foregroundColor(src.enabled ? ManisTheme.inkPrimary : ManisTheme.inkMuted)
                                Text(ManisFormat.tr(store.zh, "\(src.ruleCount) 条规则", "\(src.ruleCount) rules"))
                                    .font(.system(size: 10.5))
                                    .foregroundColor(ManisTheme.inkMuted)
                            }

                            Spacer()

                            ManisPill(
                                "→ \(src.targetPolicy)",
                                foreground: ManisTheme.routeTrace,
                                background: ManisTheme.routeTraceSoft,
                                monospaced: true
                            )

                            Button(role: .destructive) {
                                store.removeRemoteRuleSource(id: src.id)
                            } label: {
                                Image(systemName: "trash")
                                    .font(.system(size: 11.5))
                            }
                            .buttonStyle(.borderless)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(ManisTheme.surfaceSubtle)
                        .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                    }
                }
            }
        }
    }

    // MARK: - 5. Tailscale Device Identity (cache/local-state.json)

    private var tailscaleCard: some View {
        let statusLabel = tsEnabled
            ? ManisFormat.tr(store.zh, "已启用", "Enabled")
            : ManisFormat.tr(store.zh, "未启用", "Disabled")
        return CollapsibleSettingsSection(
            icon: "lock.shield",
            title: ManisFormat.tr(store.zh, "Tailscale 本机组网", "Tailscale Device Networking"),
            summary: statusLabel,
            isExpanded: $expandTailscale
        ) {
            VStack(alignment: .leading, spacing: 10) {
                Text(
                    ManisFormat.tr(
                        store.zh,
                        "Tailscale 密钥与设备状态仅保存在本机 cache/local-state.json，绝不写入便携 config.jsonc。",
                        "Tailscale keys and device state live exclusively in cache/local-state.json and are never exported to config.jsonc."
                    )
                )
                .font(.system(size: 11))
                .foregroundColor(ManisTheme.inkSecondary)

                HStack {
                    Text(ManisFormat.tr(store.zh, "启用内置 Tailscale 出站", "Enable Built-In Tailscale Outbound"))
                        .font(.system(size: 12.5, weight: .medium))
                    Spacer()
                    Toggle("", isOn: $tsEnabled)
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .labelsHidden()
                }

                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(ManisFormat.tr(store.zh, "设备主机名", "Hostname"))
                            .font(.system(size: 11))
                            .foregroundColor(ManisTheme.inkSecondary)
                        TextField("manis-mac", text: $tsHostname)
                            .textFieldStyle(.roundedBorder)
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Auth Key")
                            .font(.system(size: 11))
                            .foregroundColor(ManisTheme.inkSecondary)
                        SecureField(
                            store.snapshot.config.tailscale?.hasAuthKey == true
                                ? ManisFormat.tr(store.zh, "已配置（留空保持不变）", "Configured (leave blank to keep)")
                                : "tskey-auth-...",
                            text: $tsAuthKey
                        )
                        .textFieldStyle(.roundedBorder)
                    }
                }

                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(ManisFormat.tr(store.zh, "自定义 Control URL (Headscale 可选)", "Control URL (optional)"))
                            .font(.system(size: 11))
                            .foregroundColor(ManisTheme.inkSecondary)
                        TextField("https://headscale.example.com", text: $tsControlUrl)
                            .textFieldStyle(.roundedBorder)
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text(ManisFormat.tr(store.zh, "Exit Node (可选)", "Exit Node (optional)"))
                            .font(.system(size: 11))
                            .foregroundColor(ManisTheme.inkSecondary)
                        TextField("exit-node-name", text: $tsExitNode)
                            .textFieldStyle(.roundedBorder)
                    }
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text(ManisFormat.tr(store.zh, "子网路由 CIDR（每行一条，可选）", "Subnet Route CIDRs (one per line, optional)"))
                        .font(.system(size: 11))
                        .foregroundColor(ManisTheme.inkSecondary)
                    TextEditor(text: $tsSubnetsText)
                        .font(.system(size: 11.5, design: .monospaced))
                        .frame(height: 64)
                        .overlay(
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .strokeBorder(ManisTheme.hairline, lineWidth: 1)
                        )
                }

                HStack(spacing: 8) {
                    Button(role: .destructive) {
                        store.resetTailscaleState()
                    } label: {
                        Label(ManisFormat.tr(store.zh, "重置设备状态", "Reset Device State"), systemImage: "arrow.counterclockwise")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Spacer()

                    Button {
                        let cidrs = tsSubnetsText
                            .split(whereSeparator: \.isNewline)
                            .map { $0.trimmingCharacters(in: .whitespaces) }
                            .filter { !$0.isEmpty }
                        store.setTailscale(
                            enabled: tsEnabled,
                            hostname: tsHostname,
                            authKey: tsAuthKey.isEmpty ? nil : tsAuthKey,
                            controlUrl: tsControlUrl.isEmpty ? nil : tsControlUrl,
                            exitNode: tsExitNode.isEmpty ? nil : tsExitNode,
                            subnetCidrs: cidrs
                        )
                        tsAuthKey = ""
                    } label: {
                        Text(ManisFormat.tr(store.zh, "保存 Tailscale", "Save Tailscale"))
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(ManisTheme.accent)
                    .controlSize(.small)
                }
            }
        }
    }

    // MARK: - 6. Core & About

    private var coreAndAboutCard: some View {
        CollapsibleSettingsSection(
            icon: "cpu",
            title: ManisFormat.tr(store.zh, "内核与版本", "Core & Version"),
            summary: "v\(store.snapshot.status.appVersion)",
            isExpanded: $expandCore
        ) {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(ManisFormat.tr(store.zh, "Manis 版本", "Manis Version"))
                        .font(.system(size: 12.5))
                        .foregroundColor(ManisTheme.inkSecondary)
                    Spacer()
                    Text("v\(store.snapshot.status.appVersion)")
                        .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
                        .foregroundColor(ManisTheme.inkPrimary)
                }

                Divider().opacity(0.4)

                HStack {
                    Text(ManisFormat.tr(store.zh, "Mihomo 内核版本", "Mihomo Core Version"))
                        .font(.system(size: 12.5))
                        .foregroundColor(ManisTheme.inkSecondary)
                    Spacer()
                    Text(store.snapshot.status.coreVersion ?? "—")
                        .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
                        .foregroundColor(ManisTheme.inkPrimary)
                }

                HStack {
                    Spacer()
                    Button {
                        store.checkCoreUpdate()
                    } label: {
                        Label(ManisFormat.tr(store.zh, "检查内核更新", "Check Core Update"), systemImage: "arrow.down.circle")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
        }
    }

    // MARK: - Helpers

    private func hydrateFields() {
        if let ts = store.snapshot.config.tailscale {
            tsEnabled = ts.enabled
            tsHostname = ts.hostname
            tsControlUrl = ts.controlUrl ?? ""
            tsExitNode = ts.exitNode ?? ""
            tsSubnetsText = ts.subnetCidrs.joined(separator: "\n")
        }
    }

    private func exportConfigFile() {
        let content = store.exportPortableConfig()
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "config.jsonc"
        panel.canCreateDirectories = true
        if panel.runModal() == .OK, let url = panel.url {
            try? content.write(to: url, atomically: true, encoding: .utf8)
        }
    }

    private func importConfigFile() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.allowedContentTypes = [.json, .plainText]
        if panel.runModal() == .OK, let url = panel.url,
           let content = try? String(contentsOf: url, encoding: .utf8) {
            switch store.validatePortableConfig(content) {
            case .success(let summary):
                importErrorText = nil
                pendingImportText = content
                pendingImportSummary = summary
                showImportConfirmAlert = true
            case .failure(let err):
                importErrorText = err.message
            }
        }
    }
}

private struct CollapsibleSettingsSection<Content: View>: View {
    let icon: String
    let title: String
    let summary: String
    @Binding var isExpanded: Bool
    @ViewBuilder let content: () -> Content

    var body: some View {
        ManisCard(padding: 12) {
            VStack(alignment: .leading, spacing: 10) {
                Button {
                    withAnimation(.easeInOut(duration: 0.16)) {
                        isExpanded.toggle()
                    }
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: icon)
                            .font(.system(size: 12.5, weight: .semibold))
                            .foregroundColor(ManisTheme.accent)
                            .frame(width: 18)
                        Text(title)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundColor(ManisTheme.inkPrimary)
                        Spacer()
                        if !summary.isEmpty {
                            ManisPill(summary, foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                        }
                        Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                            .font(.system(size: 10.5, weight: .semibold))
                            .foregroundColor(ManisTheme.inkMuted)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                if isExpanded {
                    Divider().opacity(0.45)
                    content()
                }
            }
        }
    }
}

private struct PortableConfigEditorSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss
    @State private var text: String = ""
    @State private var statusText: String = ""
    @State private var statusIsError: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(ManisFormat.tr(store.zh, "便携配置 config.jsonc (manis-config-v2)", "Portable config.jsonc (manis-config-v2)"))
                    .font(.system(size: 15, weight: .bold))
                Spacer()
                Button(ManisFormat.tr(store.zh, "关闭", "Close")) { dismiss() }
                    .controlSize(.small)
            }

            TextEditor(text: $text)
                .font(.system(size: 11.5, design: .monospaced))
                .overlay(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .strokeBorder(ManisTheme.hairline, lineWidth: 1)
                )

            if !statusText.isEmpty {
                Text(statusText)
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundColor(statusIsError ? ManisTheme.danger : ManisTheme.success)
            }

            HStack {
                Button(ManisFormat.tr(store.zh, "预演校验", "Dry-Run Validate")) {
                    switch store.validatePortableConfig(text) {
                    case .success(let summary):
                        statusIsError = false
                        statusText = "OK · \(summary.subscriptions) subs · \(summary.singleNodes) nodes · \(summary.policyGroups) groups · \(summary.localRuleGroups) local · \(summary.ruleSources) remote · \(summary.manualRules) manual"
                    case .failure(let err):
                        statusIsError = true
                        statusText = err.message
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                Spacer()

                Button(ManisFormat.tr(store.zh, "应用并保存", "Import & Apply")) {
                    switch store.importPortableConfig(text) {
                    case .success:
                        dismiss()
                    case .failure(let err):
                        statusIsError = true
                        statusText = err.message
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
        .padding(18)
        .frame(width: 680, height: 540)
        .onAppear {
            text = store.exportPortableConfig()
        }
    }
}
