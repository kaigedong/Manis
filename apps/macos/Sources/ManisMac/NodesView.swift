import ManisKit
import SwiftUI
import UniformTypeIdentifiers

struct NodesView: View {
    @EnvironmentObject private var store: ManisStore

    @State private var viewMode: NodesViewMode = .list
    @State private var searchQuery: String = ""
    // Strictly collapsed by default on launch (aligned 1:1 with Linux & Android v3).
    @State private var expandedGroups: Set<String> = []
    @State private var expandedSources: Set<String> = []
    @State private var groupFilters: [String: String] = [:]

    @State private var showPolicyGroupSheet = false
    @State private var editingPolicyGroup: ManagedPolicySummaryData? = nil
    @State private var showSubscriptionSheet = false
    @State private var editingSubscription: RedactedSubscriptionData? = nil
    @State private var showSingleNodeSheet = false
    @State private var draggingPolicyId: String? = nil

    enum NodesViewMode: String, CaseIterable, Identifiable {
        case list
        case topology
        var id: String { rawValue }
    }

    private var managedByName: [String: ManagedPolicySummaryData] {
        Dictionary(uniqueKeysWithValues: store.snapshot.managedPolicies.map { ($0.name, $0) })
    }

    private var subsById: [String: RedactedSubscriptionData] {
        Dictionary(uniqueKeysWithValues: store.snapshot.config.subscriptions.map { ($0.id, $0) })
    }

    private var dnsBySubId: [String: SubscriptionDnsInfoData] {
        Dictionary(uniqueKeysWithValues: store.snapshot.subscriptionDns.map { ($0.id, $0) })
    }

    private var filteredGroups: [PolicyGroupData] {
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return store.snapshot.policies.groups }
        return store.snapshot.policies.groups.filter { group in
            group.name.lowercased().contains(q)
                || (group.current?.lowercased().contains(q) ?? false)
                || group.candidates.contains(where: { $0.name.lowercased().contains(q) })
        }
    }

    var body: some View {
        Group {
            if viewMode == .topology {
                VStack(alignment: .leading, spacing: 12) {
                    commandBarCard
                    NodesTopologyView(searchFilter: searchQuery) {
                        editingPolicyGroup = nil
                        showPolicyGroupSheet = true
                    }
                }
                .padding(16)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        commandBarCard
                        policyGroupsSection
                        nodeSourcesSection
                    }
                    .padding(20)
                }
            }
        }
        .sheet(isPresented: $showPolicyGroupSheet) {
            PolicyGroupEditorSheet(existing: editingPolicyGroup)
                .environmentObject(store)
        }
        .sheet(isPresented: $showSubscriptionSheet) {
            SubscriptionEditorSheet(
                existing: editingSubscription,
                dnsInfo: editingSubscription.flatMap { dnsBySubId[$0.id] }
            )
            .environmentObject(store)
        }
        .sheet(isPresented: $showSingleNodeSheet) {
            SingleNodeEditorSheet(existing: nil)
                .environmentObject(store)
        }
    }

    private var commandBarCard: some View {
        ManisCard(padding: 14) {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .center, spacing: 10) {
                    Picker("", selection: Binding(
                        get: { store.snapshot.status.proxyMode },
                        set: { store.setProxyMode($0) }
                    )) {
                        Text(ManisFormat.tr(store.zh, "关闭", "Off")).tag("off")
                        Text(ManisFormat.tr(store.zh, "系统代理", "System")).tag("system")
                        Text("TUN").tag("tun")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(width: 210)
                    .disabled(store.isBusy)

                    Picker("", selection: Binding(
                        get: { store.snapshot.status.routingMode },
                        set: { store.setRoutingMode($0) }
                    )) {
                        Text(ManisFormat.tr(store.zh, "规则", "Rule")).tag("rule")
                        Text(ManisFormat.tr(store.zh, "全局", "Global")).tag("global")
                        Text(ManisFormat.tr(store.zh, "直连", "Direct")).tag("direct")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(width: 170)

                    Spacer()

                    Picker("", selection: $viewMode) {
                        Text(ManisFormat.tr(store.zh, "列表", "List")).tag(NodesViewMode.list)
                        Text(ManisFormat.tr(store.zh, "拓扑", "Topology")).tag(NodesViewMode.topology)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(width: 116)

                    Button {
                        store.refreshSnapshot()
                    } label: {
                        Image(systemName: "arrow.clockwise")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .help(ManisFormat.tr(store.zh, "刷新状态", "Refresh"))
                }

                HStack(spacing: 14) {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(store.snapshot.status.proxyMode == "off" ? ManisTheme.inkMuted : ManisTheme.success)
                            .frame(width: 7, height: 7)
                        Text(proxyStatusLabel)
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundColor(ManisTheme.inkPrimary)
                        if let globalExit = store.snapshot.policies.globalTarget, !globalExit.isEmpty {
                            Text("· \(globalExit)")
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkSecondary)
                                .lineLimit(1)
                        }
                    }

                    Spacer()

                    HStack(spacing: 14) {
                        Label(ManisFormat.rate(store.downloadBps), systemImage: "arrow.down")
                            .font(.system(size: 11, weight: .medium, design: .monospaced))
                            .monospacedDigit()
                            .foregroundColor(ManisTheme.accent)
                        Label(ManisFormat.rate(store.uploadBps), systemImage: "arrow.up")
                            .font(.system(size: 11, weight: .medium, design: .monospaced))
                            .monospacedDigit()
                            .foregroundColor(ManisTheme.success)
                        Text("\(store.snapshot.status.activeConnections) \(ManisFormat.tr(store.zh, "连接", "conn"))")
                            .font(.system(size: 11, design: .monospaced))
                            .monospacedDigit()
                            .foregroundColor(ManisTheme.inkMuted)
                    }
                }
            }
        }
    }

    private var proxyStatusLabel: String {
        switch store.snapshot.status.proxyMode {
        case "system": return ManisFormat.tr(store.zh, "系统代理已连接", "System Proxy")
        case "tun": return ManisFormat.tr(store.zh, "TUN 虚拟网卡接管", "TUN Active")
        default: return ManisFormat.tr(store.zh, "未连接", "Offline")
        }
    }

    // MARK: - Zone 1: Policy Groups

    private var policyGroupsSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Text(ManisFormat.tr(store.zh, "策略组", "Policy Groups"))
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                ManisPill("\(filteredGroups.count)", foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle, monospaced: true)
                Spacer()
                HStack(spacing: 5) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 11))
                        .foregroundColor(ManisTheme.inkMuted)
                    TextField(ManisFormat.tr(store.zh, "筛选策略组或节点", "Filter groups"), text: $searchQuery)
                        .textFieldStyle(.plain)
                        .font(.system(size: 12))
                        .frame(width: 160)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(ManisTheme.surface)
                .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous)
                        .strokeBorder(ManisTheme.hairline, lineWidth: 1)
                )

                Button {
                    editingPolicyGroup = nil
                    showPolicyGroupSheet = true
                } label: {
                    Label(ManisFormat.tr(store.zh, "新建策略组", "New Group"), systemImage: "plus")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }

            if filteredGroups.isEmpty {
                ManisCard(padding: 14) {
                    Text(ManisFormat.tr(store.zh, "暂无策略组，点击右上角「新建策略组」或直接展开下方节点来源。", "No policy groups yet. Click New Group or expand a node source below."))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkSecondary)
                }
            } else {
                VStack(spacing: 8) {
                    let managedOrder = store.snapshot.managedPolicies.map(\.id)
                    ForEach(filteredGroups) { group in
                        if let managed = managedByName[group.name] {
                            policyGroupRowCard(group)
                                .opacity(draggingPolicyId == managed.id ? 0.52 : 1.0)
                                .onDrag {
                                    draggingPolicyId = managed.id
                                    return NSItemProvider(object: managed.id as NSString)
                                }
                                .onDrop(
                                    of: [UTType.text],
                                    delegate: PolicyGroupDropDelegate(
                                        targetPolicyId: managed.id,
                                        currentOrder: managedOrder,
                                        draggingPolicyId: $draggingPolicyId,
                                        onReorder: { store.reorderPolicyGroups($0) }
                                    )
                                )
                        } else {
                            policyGroupRowCard(group)
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func policyGroupRowCard(_ group: PolicyGroupData) -> some View {
        let isExpanded = expandedGroups.contains(group.name)
        let managed = managedByName[group.name]
        let activeExit = group.current ?? group.savedTarget
        let activeCand = activeExit.flatMap { target in
            group.candidates.first(where: { $0.name == target })
        }
        let exitLatency = group.latencyMs ?? activeCand?.latencyMs
        let exitMeasuredAt = group.latencyMeasuredAtUnixSecs ?? activeCand?.latencyMeasuredAtUnixSecs
        let filterText = groupFilters[group.name] ?? ""
        let candidates = filteredCandidates(for: group, query: filterText)

        ManisCard(padding: 12) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    if managed != nil {
                        Image(systemName: "line.3.horizontal")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundColor(ManisTheme.inkMuted)
                            .help(ManisFormat.tr(store.zh, "上下拖动调整策略组位置", "Drag to reorder policy group"))
                    }
                    Button {
                        toggle(&expandedGroups, key: group.name)
                    } label: {
                        HStack(spacing: 8) {
                            Text(group.name)
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundColor(ManisTheme.inkPrimary)
                                .lineLimit(1)
                            ManisPill(
                                ManisFormat.strategyBadge(group.strategy, zh: store.zh),
                                foreground: ManisTheme.inkSecondary,
                                background: ManisTheme.surfaceSubtle
                            )
                            Text("\(group.candidates.count)")
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundColor(ManisTheme.inkMuted)
                            Spacer()
                            HStack(spacing: 6) {
                                Circle()
                                    .fill(activeExit == nil ? ManisTheme.inkMuted : ManisTheme.success)
                                    .frame(width: 6, height: 6)
                                Text(activeExit ?? ManisFormat.tr(store.zh, "未选择", "None"))
                                    .font(.system(size: 12, weight: .medium))
                                    .foregroundColor(ManisTheme.inkPrimary)
                                    .lineLimit(1)
                                ManisLatencyView(
                                    latencyMs: exitLatency,
                                    measuredAt: exitMeasuredAt,
                                    zh: store.zh
                                )
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)

                    Button(ManisFormat.tr(store.zh, "测速", "Ping")) {
                        store.testPolicyGroupLatency(
                            groupName: group.name,
                            candidates: group.candidates.map(\.name)
                        )
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(store.isBusy || store.snapshot.status.proxyMode == "off")

                    if let managed {
                        Button {
                            editingPolicyGroup = managed
                            showPolicyGroupSheet = true
                        } label: {
                            Image(systemName: "gearshape")
                                .font(.system(size: 12))
                        }
                        .buttonStyle(.borderless)
                        .help(ManisFormat.tr(store.zh, "编辑策略组", "Edit Group"))
                    }
                }

                if isExpanded {
                    Divider().opacity(0.45)

                    if group.candidates.count > 12 {
                        TextField(
                            ManisFormat.tr(store.zh, "搜索候选节点…", "Search candidates…"),
                            text: Binding(
                                get: { groupFilters[group.name] ?? "" },
                                set: { groupFilters[group.name] = $0 }
                            )
                        )
                        .textFieldStyle(.roundedBorder)
                        .controlSize(.small)
                    }

                    VStack(spacing: 4) {
                        ForEach(candidates) { cand in
                            let selected = activeExit == cand.name
                            let region = (cand.kind == "policy_group" || cand.kind == "builtin")
                                ? "--"
                                : ManisFormat.regionCode(for: cand.name)
                            let protoText: String = {
                                if let proto = cand.protocolName, !proto.isEmpty {
                                    return proto
                                }
                                if cand.kind == "policy_group" {
                                    return ManisFormat.tr(store.zh, "策略组", "Group")
                                }
                                if cand.kind == "builtin" {
                                    return ManisFormat.tr(store.zh, "内置", "Built-in")
                                }
                                return "Proxy"
                            }()
                            let rowBody = HStack(spacing: 8) {
                                Circle()
                                    .fill(selected ? ManisTheme.success : ManisTheme.inkMuted.opacity(0.45))
                                    .frame(width: 6, height: 6)
                                if region != "--" {
                                    ManisPill(region, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface, monospaced: true)
                                }
                                Text(cand.name)
                                    .font(.system(size: 12, weight: selected ? .semibold : .regular))
                                    .foregroundColor(selected ? ManisTheme.accent : ManisTheme.inkPrimary)
                                    .lineLimit(1)
                                if selected {
                                    ManisPill(ManisFormat.tr(store.zh, "当前", "Active"), foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                                }
                                if cand.kind == "policy_group" {
                                    ManisPill(ManisFormat.tr(store.zh, "策略组", "Group"), foreground: ManisTheme.inkSecondary, background: ManisTheme.surface)
                                }
                                Spacer(minLength: 8)
                                Text(protoText)
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .foregroundColor(ManisTheme.inkMuted)
                                    .frame(width: 72, alignment: .leading)
                                    .lineLimit(1)
                                Text(cand.exitIp ?? "—")
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .foregroundColor(ManisTheme.inkSecondary)
                                    .frame(width: 110, alignment: .leading)
                                    .lineLimit(1)
                                ManisLatencyView(
                                    latencyMs: cand.latencyMs,
                                    measuredAt: cand.latencyMeasuredAtUnixSecs,
                                    zh: store.zh
                                )
                                .frame(minWidth: 92, alignment: .trailing)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(selected ? ManisTheme.accentSoft : ManisTheme.surfaceSubtle)
                            .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                            .overlay(
                                RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous)
                                    .strokeBorder(selected ? ManisTheme.accent.opacity(0.55) : ManisTheme.hairline, lineWidth: 1)
                            )

                            if group.allowsManualSelection {
                                Button {
                                    store.selectPolicy(group: group.name, node: cand.name)
                                } label: {
                                    rowBody
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                            } else {
                                rowBody
                                    .help(ManisFormat.tr(store.zh, "自动测速策略组会自动选择最优节点", "Automatic group selects the fastest node automatically"))
                            }
                        }
                    }
                }
            }
        }
    }

    // MARK: - Zone 2: Node Sources

    private var nodeSourcesSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text(ManisFormat.tr(store.zh, "节点来源", "Node Sources"))
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                ManisPill("\(store.snapshot.nodeSources.count)", foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle, monospaced: true)
                Spacer()
                Button {
                    showSingleNodeSheet = true
                } label: {
                    Label(ManisFormat.tr(store.zh, "添加单节点", "Add Node"), systemImage: "link.badge.plus")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                Button {
                    editingSubscription = nil
                    showSubscriptionSheet = true
                } label: {
                    Label(ManisFormat.tr(store.zh, "添加订阅", "Add Subscription"), systemImage: "plus")
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }

            if store.snapshot.nodeSources.isEmpty {
                ManisCard(padding: 14) {
                    Text(ManisFormat.tr(store.zh, "暂无节点来源，点击「添加订阅」或「添加单节点」，或在设置中导入 config.jsonc。", "No node sources yet. Add a subscription, single node, or import config.jsonc in Settings."))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkSecondary)
                }
            } else {
                VStack(spacing: 8) {
                    ForEach(store.snapshot.nodeSources) { source in
                        nodeSourceCard(source)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func nodeSourceCard(_ source: NodeSourceGroupData) -> some View {
        let isExpanded = expandedSources.contains(source.id)
        let sub = source.subscriptionId.flatMap { subsById[$0] }
        let dohTag: String? = {
            guard let sub else { return nil }
            if sub.customProxyDns {
                return ManisFormat.tr(store.zh, "DoH 自定义", "Custom DoH")
            }
            if sub.proxyDnsCount > 0 {
                return ManisFormat.tr(store.zh, "DoH 订阅 \(sub.proxyDnsCount)", "Sub DoH \(sub.proxyDnsCount)")
            }
            return nil
        }()

        ManisCard(padding: 12) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button {
                        toggle(&expandedSources, key: source.id)
                    } label: {
                        HStack(spacing: 8) {
                            Text(source.name)
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundColor(ManisTheme.inkPrimary)
                                .lineLimit(1)
                            ManisPill("\(source.nodes.count) \(ManisFormat.tr(store.zh, "节点", "nodes"))", foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle, monospaced: true)
                            ManisPill(source.vehicle, foreground: ManisTheme.inkMuted, background: ManisTheme.surfaceSubtle, monospaced: true)
                            if let dohTag {
                                ManisPill(dohTag, foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
                            }
                            Spacer()
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)

                    if let subId = source.subscriptionId {
                        Button {
                            store.refreshSubscription(id: subId)
                        } label: {
                            Image(systemName: "arrow.triangle.2.circlepath")
                                .font(.system(size: 11.5))
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .disabled(store.isBusy)
                        .help(ManisFormat.tr(store.zh, "刷新订阅节点", "Refresh Subscription"))
                    }

                    if !source.nodes.isEmpty {
                        Button(ManisFormat.tr(store.zh, "测速", "Ping")) {
                            store.testSourceLatency(nodes: source.nodes)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .disabled(store.isBusy || store.snapshot.status.proxyMode == "off")
                    }

                    if let sub {
                        Button {
                            editingSubscription = sub
                            showSubscriptionSheet = true
                        } label: {
                            Image(systemName: "gearshape")
                                .font(.system(size: 12))
                        }
                        .buttonStyle(.borderless)
                        .help(ManisFormat.tr(store.zh, "编辑订阅与节点 DoH", "Edit Subscription & DoH"))
                    }
                }

                if isExpanded {
                    Divider().opacity(0.45)
                    if source.nodes.isEmpty {
                        Text(ManisFormat.tr(store.zh, "尚未拉取缓存节点，点击右侧刷新按钮下载。", "No cached nodes yet; click Refresh to fetch."))
                            .font(.system(size: 12))
                            .foregroundColor(ManisTheme.inkMuted)
                    } else {
                        let cols = [GridItem(.adaptive(minimum: 220, maximum: 340), spacing: 8)]
                        LazyVGrid(columns: cols, spacing: 8) {
                            ForEach(source.nodes) { node in
                                Button {
                                    store.selectGlobalNode(sourceId: node.sourceId, nodeName: node.name)
                                } label: {
                                    HStack(spacing: 7) {
                                        ManisPill(node.region, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface, monospaced: true)
                                        VStack(alignment: .leading, spacing: 1) {
                                            Text(node.name)
                                                .font(.system(size: 12, weight: node.selectedGlobal ? .semibold : .regular))
                                                .foregroundColor(node.selectedGlobal ? ManisTheme.accent : ManisTheme.inkPrimary)
                                                .lineLimit(1)
                                            Text("\(node.protocolName) · \(node.exitIp ?? "—")")
                                                .font(.system(size: 10, design: .monospaced))
                                                .foregroundColor(ManisTheme.inkMuted)
                                                .lineLimit(1)
                                        }
                                        Spacer()
                                        ManisLatencyView(
                                            latencyMs: node.latencyMs,
                                            measuredAt: node.latencyMeasuredAtUnixSecs,
                                            zh: store.zh,
                                            compact: true
                                        )
                                    }
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 6)
                                    .background(node.selectedGlobal ? ManisTheme.accentSoft : ManisTheme.surfaceSubtle)
                                    .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous)
                                            .strokeBorder(node.selectedGlobal ? ManisTheme.accent.opacity(0.55) : ManisTheme.hairline, lineWidth: 1)
                                    )
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                }
            }
        }
    }

    private func filteredCandidates(for group: PolicyGroupData, query: String) -> [PolicyCandidateData] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return group.candidates }
        return group.candidates.filter { $0.name.lowercased().contains(q) }
    }

    private func toggle(_ set: inout Set<String>, key: String) {
        if set.contains(key) {
            set.remove(key)
        } else {
            set.insert(key)
        }
    }
}

// MARK: - Shared Subscription + Per-Subscription DoH Editor Sheet

struct SubscriptionEditorSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss

    let existing: RedactedSubscriptionData?
    let dnsInfo: SubscriptionDnsInfoData?

    @State private var name: String = ""
    @State private var url: String = ""
    @State private var dnsMode: String = "auto"
    @State private var dnsText: String = ""
    @State private var errorText: String = ""

    private let domesticPresets: [(String, String)] = [
        ("阿里 DoH 223.5.5.5", "https://223.5.5.5/dns-query"),
        ("腾讯 DoH 1.12.12.12", "https://1.12.12.12/dns-query"),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(existing == nil
                ? ManisFormat.tr(store.zh, "添加订阅来源", "Add Subscription Source")
                : ManisFormat.tr(store.zh, "编辑订阅与节点 DoH", "Edit Subscription & Node DoH"))
                .font(.system(size: 15, weight: .bold))

            TextField(ManisFormat.tr(store.zh, "订阅名称，例如 主力机场", "Name, e.g. Primary"), text: $name)
                .textFieldStyle(.roundedBorder)

            TextField(urlPlaceholder, text: $url)
                .textFieldStyle(.roundedBorder)

            Divider()

            Text(ManisFormat.tr(store.zh, "节点域名解析 (DoH)", "Node Hostname DoH"))
                .font(.system(size: 12.5, weight: .semibold))

            Picker("", selection: $dnsMode) {
                Text(ManisFormat.tr(store.zh, "跟随订阅（自动）", "Follow Sub (Auto)")).tag("auto")
                Text(ManisFormat.tr(store.zh, "手动指定", "Manual Override")).tag("custom")
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.small)

            if dnsMode == "auto" {
                let hosts = existing?.proxyDnsHosts ?? []
                Text(hosts.isEmpty
                    ? ManisFormat.tr(store.zh, "默认自动提取订阅内置的 proxy-server-nameserver；未提供时回退阿里 223.5.5.5 / 腾讯 1.12.12.12 国内直连 DoH。", "Auto-extracts subscription proxy-server-nameserver; falls back to Ali/Tencent domestic DoH.")
                    : ManisFormat.tr(store.zh, "当前自动提取：\(hosts.joined(separator: "、"))", "Auto-extracted: \(hosts.joined(separator: ", "))"))
                    .font(.system(size: 11))
                    .foregroundColor(ManisTheme.inkSecondary)
            } else {
                Text(ManisFormat.tr(store.zh, "仅填写国内直连可达的 HTTPS DoH（切勿填海外 DoH，避免直连解析超时）。", "Use domestic-direct HTTPS DoH only (avoid overseas DoH that fails over DIRECT)."))
                    .font(.system(size: 11))
                    .foregroundColor(ManisTheme.inkSecondary)

                HStack(spacing: 8) {
                    ForEach(domesticPresets, id: \.1) { preset in
                        Button("+ \(preset.0)") {
                            appendPreset(preset.1)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }

                TextEditor(text: $dnsText)
                    .font(.system(size: 11.5, design: .monospaced))
                    .frame(height: 76)
                    .overlay(
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .strokeBorder(ManisTheme.hairline, lineWidth: 1)
                    )
            }

            if !errorText.isEmpty {
                Text(errorText)
                    .font(.system(size: 11.5))
                    .foregroundColor(ManisTheme.danger)
            }

            HStack {
                Spacer()
                Button(ManisFormat.tr(store.zh, "取消", "Cancel")) { dismiss() }
                    .controlSize(.small)
                Button(ManisFormat.tr(store.zh, "保存", "Save")) {
                    submit()
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
        .padding(18)
        .frame(width: 480)
        .onAppear {
            name = existing?.name ?? ""
            url = ""
            let isCustom = (dnsInfo?.custom == true) || (existing?.customProxyDns == true)
            dnsMode = isCustom ? "custom" : "auto"
            dnsText = isCustom ? (dnsInfo?.urls.joined(separator: "\n") ?? "") : ""
        }
    }

    private var urlPlaceholder: String {
        if let existing {
            let host = existing.urlHost ?? "https"
            return ManisFormat.tr(store.zh, "已配置 (\(host))，留空保持原链接不变", "Configured (\(host)) — leave blank to keep URL")
        }
        return "https://example.com/subscribe?token=..."
    }

    private func appendPreset(_ presetUrl: String) {
        var lines = dnsText
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        if !lines.contains(presetUrl) {
            lines.append(presetUrl)
            dnsText = lines.joined(separator: "\n")
        }
        errorText = ""
    }

    private func submit() {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedUrl = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            errorText = ManisFormat.tr(store.zh, "请输入订阅名称", "Name is required")
            return
        }
        if existing == nil && trimmedUrl.isEmpty {
            errorText = ManisFormat.tr(store.zh, "请输入订阅链接", "Subscription URL is required")
            return
        }
        let urls = dnsMode == "custom"
            ? dnsText.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            : []
        if dnsMode == "custom" && urls.isEmpty {
            errorText = ManisFormat.tr(store.zh, "请至少填写一个 https:// DoH 地址", "Enter at least one https:// DoH URL")
            return
        }
        store.upsertSubscription(
            id: existing?.id,
            name: trimmedName,
            url: trimmedUrl,
            enabled: existing?.enabled ?? true,
            proxyDnsMode: dnsMode,
            proxyDnsUrls: urls
        )
        dismiss()
    }
}

struct SingleNodeEditorSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss

    let existing: RedactedSingleNodeData?
    @State private var name = ""
    @State private var link = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(existing == nil
                ? ManisFormat.tr(store.zh, "添加 VLESS 单节点", "Add VLESS Single Node")
                : ManisFormat.tr(store.zh, "编辑 VLESS 单节点", "Edit VLESS Single Node"))
                .font(.system(size: 15, weight: .bold))
            TextField(ManisFormat.tr(store.zh, "节点名称", "Node Name"), text: $name)
                .textFieldStyle(.roundedBorder)
            TextField("vless://...", text: $link)
                .textFieldStyle(.roundedBorder)
            HStack {
                Spacer()
                Button(ManisFormat.tr(store.zh, "取消", "Cancel")) { dismiss() }
                    .controlSize(.small)
                Button(ManisFormat.tr(store.zh, "保存", "Save")) {
                    guard !name.trimmingCharacters(in: .whitespaces).isEmpty,
                          !link.trimmingCharacters(in: .whitespaces).isEmpty else { return }
                    store.upsertSingleNode(id: existing?.id, name: name, link: link, enabled: existing?.enabled ?? true)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
        .padding(18)
        .frame(width: 440)
        .onAppear {
            name = existing?.name ?? ""
        }
    }
}

private struct PolicyGroupEditorSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss

    let existing: ManagedPolicySummaryData?
    @State private var name: String = ""
    @State private var strategy: String = "manual"
    @State private var icon: String = "none"
    @State private var matcherKind: String = "all"
    @State private var nameFilter: String = ""
    @State private var selectedMembers: [PolicyMemberData] = []
    @State private var memberSearch: String = ""
    @State private var validationError: String? = nil

    private static func normalizeSourceId(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed == "builtin" || trimmed == "saved" {
            return trimmed
        }
        if trimmed.hasPrefix("policy:") || trimmed.hasPrefix("subscription:") {
            return trimmed
        }
        if trimmed.hasPrefix("saved-") {
            return "saved"
        }
        return "subscription:\(trimmed)"
    }

    private func isSelected(_ member: PolicyMemberData) -> Bool {
        selectedMembers.contains(member)
    }

    private func toggleMember(_ member: PolicyMemberData) {
        validationError = nil
        if let idx = selectedMembers.firstIndex(of: member) {
            selectedMembers.remove(at: idx)
        } else {
            selectedMembers.append(member)
        }
    }

    private func matchesSearch(_ text: String) -> Bool {
        let q = memberSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        return q.isEmpty || text.localizedCaseInsensitiveContains(q)
    }

    private func memberLabel(_ member: PolicyMemberData) -> String {
        if member.sourceId == "builtin" && member.nodeName == "PROXY" {
            return ManisFormat.tr(store.zh, "PROXY · 全局所选节点", "PROXY · Global Node")
        }
        return member.nodeName
    }

    private var builtinMembers: [PolicyMemberData] {
        [
            PolicyMemberData(sourceId: "builtin", nodeName: "DIRECT"),
            PolicyMemberData(sourceId: "builtin", nodeName: "REJECT"),
            PolicyMemberData(sourceId: "builtin", nodeName: "PROXY"),
        ]
    }

    private var subPolicyMembers: [PolicyMemberData] {
        store.snapshot.managedPolicies
            .filter { $0.id != existing?.id }
            .map { PolicyMemberData(sourceId: "policy:\($0.id)", nodeName: $0.name) }
    }

    private var editableSources: [NodeSourceGroupData] {
        store.snapshot.nodeSources.filter { !$0.id.hasPrefix("mihomo:") }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(existing == nil
                ? ManisFormat.tr(store.zh, "新建策略组", "New Policy Group")
                : ManisFormat.tr(store.zh, "编辑策略组", "Edit Policy Group"))
                .font(.system(size: 15, weight: .bold))

            TextField(ManisFormat.tr(store.zh, "策略组名称（如 AI 平台 / 日本专线）", "Group name"), text: $name)
                .textFieldStyle(.roundedBorder)

            Picker(ManisFormat.tr(store.zh, "策略", "Strategy"), selection: $strategy) {
                Text(ManisFormat.tr(store.zh, "手动选择", "Manual")).tag("manual")
                Text(ManisFormat.tr(store.zh, "自动最低延迟", "Auto Latency")).tag("latency")
            }
            .pickerStyle(.segmented)
            .controlSize(.small)

            Picker(ManisFormat.tr(store.zh, "节点范围", "Candidates"), selection: $matcherKind) {
                Text(ManisFormat.tr(store.zh, "指定成员", "Explicit")).tag("explicit")
                Text(ManisFormat.tr(store.zh, "全部节点", "All Nodes")).tag("all")
                Text(ManisFormat.tr(store.zh, "按关键字", "Keyword")).tag("name_contains")
            }
            .pickerStyle(.segmented)
            .controlSize(.small)

            if matcherKind == "name_contains" {
                TextField(ManisFormat.tr(store.zh, "关键字（例如 香港 / 日本 / SG）", "Keyword (e.g. HK / JP / US)"), text: $nameFilter)
                    .textFieldStyle(.roundedBorder)
            } else if matcherKind == "explicit" {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        Text(ManisFormat.tr(store.zh, "已选 \(selectedMembers.count) 项", "\(selectedMembers.count) selected"))
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(ManisTheme.inkSecondary)
                        TextField(ManisFormat.tr(store.zh, "搜索节点或策略组…", "Filter nodes or groups…"), text: $memberSearch)
                            .textFieldStyle(.roundedBorder)
                            .controlSize(.small)
                        if !selectedMembers.isEmpty {
                            Button(ManisFormat.tr(store.zh, "清空", "Clear")) {
                                selectedMembers.removeAll()
                            }
                            .controlSize(.small)
                        }
                    }

                    ScrollView {
                        VStack(alignment: .leading, spacing: 10) {
                            let filteredBuiltins = builtinMembers.filter { matchesSearch(memberLabel($0)) }
                            if !filteredBuiltins.isEmpty {
                                Text(ManisFormat.tr(store.zh, "内置出口", "Built-in Exits"))
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(ManisTheme.inkSecondary)
                                ForEach(filteredBuiltins, id: \.self) { member in
                                    explicitMemberRow(member, badge: ManisFormat.tr(store.zh, "内置", "Built-in"))
                                }
                            }

                            let filteredPolicies = subPolicyMembers.filter { matchesSearch($0.nodeName) }
                            if !filteredPolicies.isEmpty {
                                Text(ManisFormat.tr(store.zh, "子策略组（嵌套路由）", "Sub-Policy Groups"))
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(ManisTheme.inkSecondary)
                                ForEach(filteredPolicies, id: \.self) { member in
                                    explicitMemberRow(member, badge: ManisFormat.tr(store.zh, "策略组", "Group"))
                                }
                            }

                            ForEach(editableSources) { src in
                                let canonicalSourceId = Self.normalizeSourceId(src.id)
                                let matchingNodes = src.nodes.filter { matchesSearch($0.name) || matchesSearch(src.name) }
                                if !matchingNodes.isEmpty {
                                    Text(src.name)
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundStyle(ManisTheme.inkSecondary)
                                    ForEach(matchingNodes) { node in
                                        let member = PolicyMemberData(sourceId: canonicalSourceId, nodeName: node.name)
                                        explicitMemberRow(member, badge: node.region == "--" ? node.protocolName : node.region)
                                    }
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(8)
                    }
                    .frame(maxHeight: 240)
                    .background(ManisTheme.surfaceElevated.opacity(0.6))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }
            }

            if let validationError {
                Text(validationError)
                    .font(.system(size: 11))
                    .foregroundStyle(ManisTheme.danger)
            }

            HStack {
                if let existing {
                    Button(role: .destructive) {
                        store.removePolicyGroup(id: existing.id)
                        dismiss()
                    } label: {
                        Text(ManisFormat.tr(store.zh, "删除策略组", "Delete"))
                    }
                    .controlSize(.small)
                }
                Spacer()
                Button(ManisFormat.tr(store.zh, "取消", "Cancel")) { dismiss() }
                    .controlSize(.small)
                Button(ManisFormat.tr(store.zh, "保存", "Save")) {
                    let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmedName.isEmpty else {
                        validationError = ManisFormat.tr(store.zh, "请填写策略组名称", "Group name is required")
                        return
                    }
                    if matcherKind == "name_contains", nameFilter.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        validationError = ManisFormat.tr(store.zh, "请填写节点名称关键字", "Enter a node name keyword")
                        return
                    }
                    if matcherKind == "explicit", selectedMembers.isEmpty {
                        validationError = ManisFormat.tr(store.zh, "请至少选择一个成员", "Select at least one member")
                        return
                    }
                    store.upsertPolicyGroup(
                        id: existing?.id,
                        name: trimmedName,
                        strategy: strategy,
                        icon: icon,
                        matcherKind: matcherKind,
                        nameFilter: matcherKind == "name_contains" ? nameFilter : nil,
                        members: matcherKind == "explicit" ? selectedMembers : []
                    )
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
        .padding(18)
        .frame(width: 480)
        .onAppear {
            if let existing {
                name = existing.name
                strategy = existing.strategy
                icon = existing.icon
                matcherKind = existing.matcherKind
                nameFilter = existing.nameFilter ?? ""
                selectedMembers = existing.members.map {
                    PolicyMemberData(sourceId: Self.normalizeSourceId($0.sourceId), nodeName: $0.nodeName)
                }
            }
        }
    }

    @ViewBuilder
    private func explicitMemberRow(_ member: PolicyMemberData, badge: String) -> some View {
        let checked = isSelected(member)
        Button {
            toggleMember(member)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: checked ? "checkmark.square.fill" : "square")
                    .foregroundStyle(checked ? ManisTheme.accent : ManisTheme.inkSecondary)
                Text(memberLabel(member))
                    .font(.system(size: 12))
                    .foregroundStyle(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                Text(badge)
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(ManisTheme.inkSecondary)
            }
            .contentShape(Rectangle())
            .padding(.vertical, 2)
        }
        .buttonStyle(.plain)
    }
}

struct PolicyGroupDropDelegate: DropDelegate {
    let targetPolicyId: String
    let currentOrder: [String]
    @Binding var draggingPolicyId: String?
    let onReorder: ([String]) -> Void

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: .move)
    }

    func performDrop(info: DropInfo) -> Bool {
        defer { draggingPolicyId = nil }
        guard let dragged = draggingPolicyId,
              dragged != targetPolicyId,
              let fromIndex = currentOrder.firstIndex(of: dragged),
              let toIndex = currentOrder.firstIndex(of: targetPolicyId) else {
            return false
        }
        var next = currentOrder
        let item = next.remove(at: fromIndex)
        next.insert(item, at: toIndex)
        onReorder(next)
        return true
    }
}
