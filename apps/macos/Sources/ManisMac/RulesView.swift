import ManisKit
import SwiftUI
import UniformTypeIdentifiers

struct RulesView: View {
    @EnvironmentObject private var store: ManisStore

    @State private var viewMode: RuleViewMode = .pipeline
    // Strictly collapsed by default on launch (aligned 1:1 with Linux & Android v3).
    @State private var expandedBlocks: Set<String> = []
    @State private var draggingBlockId: String? = nil

    @State private var showAddManualRuleSheet = false
    @State private var showLocalGroupSheet = false
    @State private var editingLocalGroup: LocalRuleGroupData? = nil
    @State private var showRemoteSourceSheet = false

    enum RuleViewMode: String, CaseIterable, Identifiable {
        case pipeline
        case flowLens
        var id: String { rawValue }
    }

    private var availableTargets: [String] {
        var targets = store.snapshot.policies.groups.map(\.name)
        for builtin in ["DIRECT", "REJECT"] where !targets.contains(builtin) {
            targets.append(builtin)
        }
        return targets
    }

    private var normalizedOrder: [String] {
        let localIds = Set(store.snapshot.rules.localGroups.map(\.id))
        let remoteIds = Set(store.snapshot.rules.remoteSources.map(\.id))
        var out: [String] = []
        for id in store.snapshot.rules.groupOrder {
            if (id == "manual" || localIds.contains(id) || remoteIds.contains(id)) && !out.contains(id) {
                out.append(id)
            }
        }
        if !out.contains("manual") { out.append("manual") }
        for g in store.snapshot.rules.localGroups where !out.contains(g.id) { out.append(g.id) }
        for r in store.snapshot.rules.remoteSources where !out.contains(r.id) { out.append(r.id) }
        return out
    }

    private var nonFinalManualRules: [ManualRuleData] {
        store.snapshot.rules.manualRules.filter { !$0.isFinal }
    }

    var body: some View {
        Group {
            if viewMode == .flowLens {
                VStack(alignment: .leading, spacing: 12) {
                    headerRow
                    RulesTopologyView(availableTargets: availableTargets)
                }
                .padding(16)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        headerRow
                        pipelineContent
                        compactFallbackBar
                    }
                    .padding(20)
                }
            }
        }
        .sheet(isPresented: $showAddManualRuleSheet) {
            ManualRuleBuilderSheet(availableTargets: availableTargets)
                .environmentObject(store)
        }
        .sheet(isPresented: $showLocalGroupSheet) {
            LocalRuleGroupSheet(existing: editingLocalGroup, availableTargets: availableTargets)
                .environmentObject(store)
        }
        .sheet(isPresented: $showRemoteSourceSheet) {
            RemoteRuleSourceSheet(availableTargets: availableTargets)
                .environmentObject(store)
        }
    }

    private var headerRow: some View {
        HStack(alignment: .center, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(ManisFormat.tr(store.zh, "分流规则", "Routing Rules"))
                    .font(.system(size: 18, weight: .bold))
                    .foregroundColor(ManisTheme.inkPrimary)
                Text(ManisFormat.tr(store.zh, "拖拽卡片调整匹配优先级，点击分组原地展开明细", "Drag blocks to reorder priority; click any block to expand rules in place"))
                    .font(.system(size: 11.5))
                    .foregroundColor(ManisTheme.inkSecondary)
            }

            Spacer()

            Picker("", selection: $viewMode) {
                Text(ManisFormat.tr(store.zh, "优先级管道", "Pipeline")).tag(RuleViewMode.pipeline)
                Text(ManisFormat.tr(store.zh, "流向拓扑", "Flow Lens")).tag(RuleViewMode.flowLens)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.small)
            .frame(width: 168)

            Button {
                store.refreshRemoteRuleSources()
            } label: {
                Image(systemName: "arrow.triangle.2.circlepath")
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(store.isBusy)
            .help(ManisFormat.tr(store.zh, "刷新远程规则源", "Refresh Remote Sources"))

            Button(ManisFormat.tr(store.zh, "+ 远程源", "+ Remote")) {
                showRemoteSourceSheet = true
            }
            .buttonStyle(.bordered)
            .controlSize(.small)

            Button(ManisFormat.tr(store.zh, "+ 本地组", "+ Local")) {
                editingLocalGroup = nil
                showLocalGroupSheet = true
            }
            .buttonStyle(.bordered)
            .controlSize(.small)

            Button(ManisFormat.tr(store.zh, "+ 手动规则", "+ Rule")) {
                showAddManualRuleSheet = true
            }
            .buttonStyle(.borderedProminent)
            .tint(ManisTheme.accent)
            .controlSize(.small)
        }
    }

    private var pipelineContent: some View {
        VStack(alignment: .leading, spacing: 8) {
            let order = normalizedOrder
            ForEach(Array(order.enumerated()), id: \.element) { idx, blockId in
                pipelineBlockCard(index: idx, blockId: blockId, currentOrder: order)
                    .onDrag {
                        draggingBlockId = blockId
                        return NSItemProvider(object: blockId as NSString)
                    }
                    .onDrop(
                        of: [UTType.text],
                        delegate: RuleBlockDropDelegate(
                            targetBlockId: blockId,
                            currentOrder: order,
                            draggingBlockId: $draggingBlockId,
                            onReorder: { newOrder in
                                store.reorderRulePipeline(newOrder)
                            }
                        )
                    )
            }
        }
    }

    @ViewBuilder
    private func pipelineBlockCard(index: Int, blockId: String, currentOrder: [String]) -> some View {
        let isExpanded = expandedBlocks.contains(blockId)
        let isDragging = draggingBlockId == blockId

        if blockId == "manual" {
            ManisCard(padding: 12) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        dragBadge(index: index)
                        Button {
                            toggleBlock(blockId)
                        } label: {
                            HStack(spacing: 8) {
                                Text(ManisFormat.tr(store.zh, "手动规则", "Manual Rules"))
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundColor(ManisTheme.inkPrimary)
                                ManisPill("\(nonFinalManualRules.count)", foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle, monospaced: true)
                                Spacer()
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        Button(ManisFormat.tr(store.zh, "+ 添加", "+ Add")) {
                            showAddManualRuleSheet = true
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }

                    if isExpanded {
                        Divider().opacity(0.45)
                        if nonFinalManualRules.isEmpty {
                            Text(ManisFormat.tr(store.zh, "暂无手动规则，点击「+ 添加」创建单条或复合 AND 规则。", "No manual rules yet; click + Add to create one."))
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkMuted)
                        } else {
                            VStack(spacing: 6) {
                                ForEach(nonFinalManualRules) { rule in
                                    HStack(spacing: 8) {
                                        Text(rule.matchExpression)
                                            .font(.system(size: 11.5, design: .monospaced))
                                            .foregroundColor(rule.enabled ? ManisTheme.inkPrimary : ManisTheme.inkMuted)
                                            .lineLimit(1)
                                        Spacer()
                                        ManisPill(rule.targetPolicy, foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft, monospaced: true)
                                        Toggle("", isOn: Binding(
                                            get: { rule.enabled },
                                            set: { store.toggleManualRule(index: rule.index, enabled: $0) }
                                        ))
                                        .toggleStyle(.switch)
                                        .controlSize(.small)
                                        .labelsHidden()
                                        Button(role: .destructive) {
                                            store.removeManualRule(index: rule.index)
                                        } label: {
                                            Image(systemName: "trash")
                                                .font(.system(size: 11))
                                        }
                                        .buttonStyle(.borderless)
                                    }
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 5)
                                    .background(ManisTheme.surfaceSubtle)
                                    .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusControl, style: .continuous))
                                }
                            }
                        }
                    }
                }
            }
            .opacity(isDragging ? 0.65 : 1.0)
        } else if let local = store.snapshot.rules.localGroups.first(where: { $0.id == blockId }) {
            ManisCard(padding: 12) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        dragBadge(index: index)
                        Button {
                            toggleBlock(blockId)
                        } label: {
                            HStack(spacing: 8) {
                                Text(local.name)
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundColor(local.enabled ? ManisTheme.inkPrimary : ManisTheme.inkMuted)
                                ManisPill(ManisFormat.tr(store.zh, "本地 · \(local.ruleCount)", "Local · \(local.ruleCount)"), foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                                Spacer()
                                ManisPill("→ \(local.targetPolicy)", foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft, monospaced: true)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        Toggle("", isOn: Binding(
                            get: { local.enabled },
                            set: { store.toggleRuleBlock(blockId: local.id, enabled: $0) }
                        ))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .labelsHidden()
                    }

                    if isExpanded {
                        Divider().opacity(0.45)
                        if local.rules.isEmpty {
                            Text(ManisFormat.tr(store.zh, "该本地规则组还没有条目。", "No rules in this group yet."))
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkMuted)
                        } else {
                            VStack(alignment: .leading, spacing: 4) {
                                ForEach(local.rules.prefix(32)) { rule in
                                    Text(rule.matchExpression)
                                        .font(.system(size: 11.5, design: .monospaced))
                                        .foregroundColor(ManisTheme.inkSecondary)
                                        .lineLimit(1)
                                }
                            }
                        }
                        HStack {
                            Spacer()
                            Button(ManisFormat.tr(store.zh, "编辑规则组", "Edit Group")) {
                                editingLocalGroup = local
                                showLocalGroupSheet = true
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            Button(role: .destructive) {
                                store.removeLocalRuleGroup(id: local.id)
                            } label: {
                                Text(ManisFormat.tr(store.zh, "删除", "Delete"))
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                }
            }
            .opacity(isDragging ? 0.65 : 1.0)
        } else if let remote = store.snapshot.rules.remoteSources.first(where: { $0.id == blockId }) {
            ManisCard(padding: 12) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        dragBadge(index: index)
                        Button {
                            toggleBlock(blockId)
                        } label: {
                            HStack(spacing: 8) {
                                Text(remote.name)
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundColor(remote.enabled ? ManisTheme.inkPrimary : ManisTheme.inkMuted)
                                ManisPill(ManisFormat.tr(store.zh, "远程 · \(remote.ruleCount)", "Remote · \(remote.ruleCount)"), foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                                Spacer()
                                ManisPill("→ \(remote.targetPolicy)", foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft, monospaced: true)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        Toggle("", isOn: Binding(
                            get: { remote.enabled },
                            set: { store.toggleRuleBlock(blockId: remote.id, enabled: $0) }
                        ))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .labelsHidden()
                    }

                    if isExpanded {
                        Divider().opacity(0.45)
                        if remote.previewRules.isEmpty {
                            Text(ManisFormat.tr(store.zh, "暂无缓存预览，点击顶部刷新按钮同步。", "No cached preview; click refresh to sync."))
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkMuted)
                        } else {
                            VStack(alignment: .leading, spacing: 3) {
                                ForEach(remote.previewRules.prefix(24), id: \.self) { line in
                                    Text(line)
                                        .font(.system(size: 11, design: .monospaced))
                                        .foregroundColor(ManisTheme.inkSecondary)
                                        .lineLimit(1)
                                }
                            }
                        }
                        HStack(spacing: 8) {
                            Spacer()
                            Picker(ManisFormat.tr(store.zh, "目标策略", "Target"), selection: Binding(
                                get: { remote.targetPolicy },
                                set: { store.retargetRuleBlock(blockId: remote.id, targetPolicy: $0) }
                            )) {
                                ForEach(availableTargets, id: \.self) { t in
                                    Text(t).tag(t)
                                }
                            }
                            .labelsHidden()
                            .controlSize(.small)
                            .frame(width: 150)

                            Button(role: .destructive) {
                                store.removeRemoteRuleSource(id: remote.id)
                            } label: {
                                Text(ManisFormat.tr(store.zh, "删除", "Delete"))
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                }
            }
            .opacity(isDragging ? 0.65 : 1.0)
        }
    }

    private func dragBadge(index: Int) -> some View {
        HStack(spacing: 5) {
            Image(systemName: "line.3.horizontal")
                .font(.system(size: 11))
                .foregroundColor(ManisTheme.inkMuted)
            Text(String(format: "%02d", index + 1))
                .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                .foregroundColor(ManisTheme.inkSecondary)
                .padding(.horizontal, 5)
                .padding(.vertical, 2)
                .background(ManisTheme.surfaceSubtle)
                .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
        }
    }

    private var compactFallbackBar: some View {
        ManisCard(padding: 12) {
            HStack(spacing: 10) {
                ManisPill("FINAL", foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle, monospaced: true)
                Text(ManisFormat.tr(store.zh, "未命中任何规则时的默认兜底策略", "Fallback policy for unmatched traffic"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundColor(ManisTheme.inkPrimary)
                Spacer()
                Picker("", selection: Binding(
                    get: { store.snapshot.rules.finalTarget },
                    set: { store.setFallbackPolicy($0) }
                )) {
                    ForEach(availableTargets, id: \.self) { target in
                        Text(target).tag(target)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(width: 170)
            }
        }
    }

    private func toggleBlock(_ id: String) {
        if expandedBlocks.contains(id) {
            expandedBlocks.remove(id)
        } else {
            expandedBlocks.insert(id)
        }
    }
}

private struct RuleBlockDropDelegate: DropDelegate {
    let targetBlockId: String
    let currentOrder: [String]
    @Binding var draggingBlockId: String?
    let onReorder: ([String]) -> Void

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: .move)
    }

    func performDrop(info: DropInfo) -> Bool {
        defer { draggingBlockId = nil }
        guard let dragged = draggingBlockId,
              dragged != targetBlockId,
              let fromIndex = currentOrder.firstIndex(of: dragged),
              let toIndex = currentOrder.firstIndex(of: targetBlockId) else {
            return false
        }
        var next = currentOrder
        let item = next.remove(at: fromIndex)
        next.insert(item, at: toIndex)
        onReorder(next)
        return true
    }
}

private struct ManualRuleBuilderSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss

    let availableTargets: [String]
    @State private var conditions: [ManualConditionDraft] = [ManualConditionDraft()]
    @State private var targetPolicy: String = "DIRECT"

    private let conditionKinds = [
        "host-suffix",
        "host",
        "host-keyword",
        "ip-cidr",
        "process-name",
        "dst-port",
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(ManisFormat.tr(store.zh, "添加手动规则", "Add Manual Rule"))
                    .font(.system(size: 15, weight: .bold))
                Spacer()
                Button(ManisFormat.tr(store.zh, "取消", "Cancel")) { dismiss() }
                    .controlSize(.small)
            }

            Text(ManisFormat.tr(store.zh, "支持单条条件或 2–4 条 AND 复合条件，所有条件同时满足时命中。", "Supports single condition or 2–4 logical AND conditions."))
                .font(.system(size: 11.5))
                .foregroundColor(ManisTheme.inkSecondary)

            ForEach($conditions) { $cond in
                HStack(spacing: 8) {
                    Picker("", selection: $cond.kind) {
                        ForEach(conditionKinds, id: \.self) { kind in
                            Text(kind).tag(kind)
                        }
                    }
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(width: 130)

                    TextField(ManisFormat.tr(store.zh, "匹配值，例如 openai.com", "Value, e.g. openai.com"), text: $cond.parameter)
                        .textFieldStyle(.roundedBorder)

                    if conditions.count > 1 {
                        Button(role: .destructive) {
                            conditions.removeAll(where: { $0.id == cond.id })
                        } label: {
                            Image(systemName: "minus.circle")
                        }
                        .buttonStyle(.borderless)
                    }
                }
            }

            if conditions.count < 4 {
                Button {
                    conditions.append(ManualConditionDraft(kind: "process-name", parameter: ""))
                } label: {
                    Label(ManisFormat.tr(store.zh, "添加 AND 条件", "Add AND Condition"), systemImage: "plus.circle")
                }
                .buttonStyle(.borderless)
                .controlSize(.small)
            }

            HStack {
                Text(ManisFormat.tr(store.zh, "目标策略", "Target Policy"))
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                Picker("", selection: $targetPolicy) {
                    ForEach(availableTargets, id: \.self) { target in
                        Text(target).tag(target)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(width: 200)
            }

            Spacer()

            HStack {
                Spacer()
                Button(ManisFormat.tr(store.zh, "保存规则", "Save Rule")) {
                    let valid = conditions.filter { !$0.parameter.trimmingCharacters(in: .whitespaces).isEmpty }
                    guard !valid.isEmpty else { return }
                    store.upsertManualRule(conditions: valid, target: targetPolicy)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
        .padding(18)
        .frame(width: 500, height: 340)
        .onAppear {
            if let first = availableTargets.first {
                targetPolicy = first
            }
        }
    }
}

private struct LocalRuleGroupSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss

    let existing: LocalRuleGroupData?
    let availableTargets: [String]
    @State private var name = ""
    @State private var targetPolicy = "DIRECT"
    @State private var rawLines = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(existing == nil
                ? ManisFormat.tr(store.zh, "新建本地规则组", "New Local Rule Group")
                : ManisFormat.tr(store.zh, "编辑本地规则组", "Edit Local Rule Group"))
                .font(.system(size: 15, weight: .bold))

            TextField(ManisFormat.tr(store.zh, "规则组名称，例如 公司内网直连", "Group name"), text: $name)
                .textFieldStyle(.roundedBorder)

            HStack {
                Text(ManisFormat.tr(store.zh, "目标策略", "Target Policy"))
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                Picker("", selection: $targetPolicy) {
                    ForEach(availableTargets, id: \.self) { t in
                        Text(t).tag(t)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(width: 200)
            }

            Text(ManisFormat.tr(store.zh, "每行一条规则（域名后缀如 github.com，或 DOMAIN,foo.com / IP-CIDR,10.0.0.0/8）：", "One rule per line (bare domain suffix or DOMAIN,foo.com / IP-CIDR,10.0.0.0/8):"))
                .font(.system(size: 11))
                .foregroundColor(ManisTheme.inkSecondary)

            TextEditor(text: $rawLines)
                .font(.system(size: 11.5, design: .monospaced))
                .frame(height: 160)
                .overlay(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .strokeBorder(ManisTheme.hairline, lineWidth: 1)
                )

            HStack {
                Spacer()
                Button(ManisFormat.tr(store.zh, "取消", "Cancel")) { dismiss() }
                    .controlSize(.small)
                Button(ManisFormat.tr(store.zh, "保存", "Save")) {
                    guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
                    store.upsertLocalRuleGroup(
                        id: existing?.id,
                        name: name,
                        targetPolicy: targetPolicy,
                        enabled: existing?.enabled ?? true,
                        rawLines: rawLines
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
                targetPolicy = existing.targetPolicy
                rawLines = existing.rules.map(\.matchExpression).joined(separator: "\n")
            } else if let first = availableTargets.first {
                targetPolicy = first
            }
        }
    }
}

struct RemoteRuleSourceSheet: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.dismiss) private var dismiss

    let availableTargets: [String]
    @State private var name = ""
    @State private var url = ""
    @State private var targetPolicy = "DIRECT"

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(ManisFormat.tr(store.zh, "添加远程规则源", "Add Remote Rule Source"))
                .font(.system(size: 15, weight: .bold))
            TextField(ManisFormat.tr(store.zh, "规则集名称，例如 AI 服务", "Name, e.g. AI Services"), text: $name)
                .textFieldStyle(.roundedBorder)
            TextField("https://raw.githubusercontent.com/.../rules.list", text: $url)
                .textFieldStyle(.roundedBorder)
            HStack {
                Text(ManisFormat.tr(store.zh, "目标策略", "Target Policy"))
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                Picker("", selection: $targetPolicy) {
                    ForEach(availableTargets, id: \.self) { t in
                        Text(t).tag(t)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(width: 200)
            }
            HStack {
                Spacer()
                Button(ManisFormat.tr(store.zh, "取消", "Cancel")) { dismiss() }
                    .controlSize(.small)
                Button(ManisFormat.tr(store.zh, "保存并下载", "Save & Sync")) {
                    guard !name.trimmingCharacters(in: .whitespaces).isEmpty,
                          !url.trimmingCharacters(in: .whitespaces).isEmpty else { return }
                    store.upsertRemoteRuleSource(id: nil, name: name, url: url, targetPolicy: targetPolicy)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
        .padding(18)
        .frame(width: 460)
        .onAppear {
            if let first = availableTargets.first {
                targetPolicy = first
            }
        }
    }
}
