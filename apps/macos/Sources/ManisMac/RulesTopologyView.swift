import ManisKit
import SwiftUI
import UniformTypeIdentifiers

private enum RulesTopoFocus: Equatable {
    case rule(String)
    case policy(String)
    case exit(String)
}

private enum RulesTopoRetarget: Equatable {
    case manualRule(Int)
    case ruleBlock(String)
    case finalFallback
}

private struct RulesTopoItem: Identifiable {
    let id: String
    let order: String
    let title: String
    let subtitle: String
    let samples: [String]
    let targetPolicy: String
    let enabled: Bool
    let isManualChild: Bool
    let isFinal: Bool
    let manualIndex: Int?
    let blockId: String?
    let retarget: RulesTopoRetarget
}

private struct RulesTopoPolicySlot: Identifiable {
    var id: String { name }
    let name: String
    let strategy: String
    let exitName: String
    let latencyMs: UInt64?
    let latencyMeasuredAtUnixSecs: UInt64?
    let isDirect: Bool
    let isReject: Bool
}

private struct RulesTopoExitSlot: Identifiable {
    var id: String { name }
    let name: String
    let region: String
    let protocolName: String
    let latencyMs: UInt64?
    let latencyMeasuredAtUnixSecs: UInt64?
    let exitIp: String?
    let servingCount: Int
    let isDirect: Bool
    let isReject: Bool
}

struct RulesTopologyView: View {
    @EnvironmentObject private var store: ManisStore
    let availableTargets: [String]

    @State private var manualExpanded: Bool = false
    @State private var hovered: RulesTopoFocus? = nil
    @State private var pinned: RulesTopoFocus? = nil
    @State private var draggingBlockId: String? = nil
    @State private var draggingPolicyId: String? = nil
    @State private var rects: [String: CGRect] = [:]

    private let spaceName = "rules-topo-space"

    private var activeFocus: RulesTopoFocus? { pinned ?? hovered }
    private var pinnedRuleId: String? {
        if case .rule(let id) = pinned { return id }
        return nil
    }
    private var hoveredPolicyName: String? {
        if case .policy(let name) = hovered { return name }
        return nil
    }

    var body: some View {
        let model = buildModel()
        let eval = evaluate(model: model)

        VStack(alignment: .leading, spacing: 10) {
            inspectorBar(model: model)

            ZStack {
                HStack(alignment: .top, spacing: 0) {
                    rulesColumn(model: model, eval: eval)
                    Spacer().frame(width: 44)
                    policiesColumn(model: model, eval: eval)
                    Spacer().frame(width: 44)
                    exitsColumn(model: model, eval: eval)
                }
                TopoBezierCanvasOverlay(rects: rects, wires: eval.wires, dots: eval.dots)
            }
            .coordinateSpace(name: spaceName)
            .onPreferenceChange(TopoRectMapKey.self) { next in
                rects = next
            }
            .padding(12)
            .background(ManisTheme.surface)
            .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusCard, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ManisTheme.radiusCard, style: .continuous)
                    .strokeBorder(ManisTheme.hairline, lineWidth: 1)
            )
            .contentShape(Rectangle())
            .onTapGesture {
                if pinned != nil { pinned = nil }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    // MARK: - Inspector Bar

    private func inspectorBar(model: BuiltRulesModel) -> some View {
        ManisCard(padding: 10) {
            HStack(spacing: 8) {
                inspectorSummary(model: model)
                Spacer()
                HStack(spacing: 5) {
                    RoundedRectangle(cornerRadius: 2).fill(ManisTheme.routeTrace).frame(width: 14, height: 2.5)
                    Text(ManisFormat.tr(store.zh, "规则命中", "Rule match")).font(.system(size: 11)).foregroundColor(ManisTheme.inkSecondary)
                }
                HStack(spacing: 5) {
                    RoundedRectangle(cornerRadius: 2).fill(ManisTheme.success).frame(width: 14, height: 2.5)
                    Text(ManisFormat.tr(store.zh, "激活出口", "Active exit")).font(.system(size: 11)).foregroundColor(ManisTheme.inkSecondary)
                }
                if pinned != nil {
                    Button(ManisFormat.tr(store.zh, "解除锁定", "Unpin")) { pinned = nil }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
            }
        }
    }

    @ViewBuilder
    private func inspectorSummary(model: BuiltRulesModel) -> some View {
        switch activeFocus {
        case nil:
            if manualExpanded {
                ManisPill(ManisFormat.tr(store.zh, "手动规则已展开 · 仅展示本组连线", "Manual rules expanded · showing manual wires only"), foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
            } else {
                Text(ManisFormat.tr(store.zh, "悬停追踪路由链 · 单击规则锁定后点击中列策略组可直接切换目标 · 拖拽调整规则优先级", "Hover to trace · Pin a rule then click a policy to retarget · Drag rule blocks to reorder"))
                    .font(.system(size: 11.5))
                    .foregroundColor(ManisTheme.inkSecondary)
                    .lineLimit(1)
            }
        case .rule(let rid):
            if let item = model.activeRules.first(where: { $0.id == rid }) {
                let slot = model.policySlots.first(where: { $0.name == item.targetPolicy })
                let exitName = slot?.exitName ?? "DIRECT"
                HStack(spacing: 6) {
                    ManisPill(item.title, foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
                    Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                    ManisPill(item.targetPolicy, foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                    Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                    ManisPill(exitName, foreground: ManisTheme.success, background: ManisTheme.successSoft)
                    if pinnedRuleId == item.id {
                        ManisPill(ManisFormat.tr(store.zh, "已锁定 · 点击右侧策略组切换目标", "Pinned · Click any policy to retarget"), foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
                    }
                }
            }
        case .policy(let pname):
            let upstream = model.activeRules.filter { $0.enabled && $0.targetPolicy == pname }.count
            let exitName = model.policySlots.first(where: { $0.name == pname })?.exitName ?? "DIRECT"
            HStack(spacing: 6) {
                ManisPill(ManisFormat.tr(store.zh, "\(upstream) 条上游规则", "\(upstream) upstream rules"), foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
                Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                ManisPill(pname, foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                ManisPill(exitName, foreground: ManisTheme.success, background: ManisTheme.successSoft)
            }
        case .exit(let ename):
            let usingPolicies = Set(model.policySlots.filter { $0.exitName == ename }.map(\.name))
            let ruleCount = model.activeRules.filter { $0.enabled && usingPolicies.contains($0.targetPolicy) }.count
            HStack(spacing: 6) {
                ManisPill(ename, foreground: ManisTheme.success, background: ManisTheme.successSoft)
                Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                ManisPill(ManisFormat.tr(store.zh, "承接 \(usingPolicies.count) 个策略组", "Serves \(usingPolicies.count) groups"), foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                ManisPill(ManisFormat.tr(store.zh, "影响 \(ruleCount) 条规则", "\(ruleCount) active rules"), foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
            }
        }
    }

    // MARK: - Column 1: Routing Rules

    private func rulesColumn(model: BuiltRulesModel, eval: EvalRulesGraph) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ManisPill(
                ManisFormat.tr(store.zh, "01 · 分流规则（\(model.topCount)）", "01 · ROUTING RULES (\(model.topCount))"),
                foreground: ManisTheme.routeTrace,
                background: ManisTheme.routeTraceSoft
            )
            Divider().opacity(0.45)
            ScrollView(.vertical, showsIndicators: false) {
                LazyVStack(spacing: 6) {
                    ForEach(Array(model.blockOrder.enumerated()), id: \.element) { idx, blockId in
                        let step = String(format: "%02d", idx + 1)
                        if blockId == "manual", !model.manualChildren.isEmpty {
                            manualGroupCard(order: step, children: model.manualChildren, eval: eval)
                                .onDrag {
                                    draggingBlockId = "manual"
                                    return NSItemProvider(object: "manual" as NSString)
                                }
                                .onDrop(of: [UTType.text], delegate: TopoRuleDropDelegate(targetId: "manual", order: model.blockOrder, dragging: $draggingBlockId) { store.reorderRulePipeline($0) })
                        } else if let item = model.topSingleByBlock[blockId] {
                            singleRuleCard(item, eval: eval)
                                .onDrag {
                                    draggingBlockId = blockId
                                    return NSItemProvider(object: blockId as NSString)
                                }
                                .onDrop(of: [UTType.text], delegate: TopoRuleDropDelegate(targetId: blockId, order: model.blockOrder, dragging: $draggingBlockId) { store.reorderRulePipeline($0) })
                        }
                    }
                    if let finalItem = model.finalItem {
                        singleRuleCard(finalItem, eval: eval)
                    }
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 4)
            }
            .background(trackTopoRect(key: "vp:rules", space: spaceName))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func manualGroupCard(order: String, children: [RulesTopoItem], eval: EvalRulesGraph) -> some View {
        let enabledCount = children.filter(\.enabled).count
        let dimmed = !manualExpanded && activeFocus != nil

        return VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                ManisPill(order, foreground: ManisTheme.accent, background: ManisTheme.accentSoft, monospaced: true)
                Text(ManisFormat.tr(store.zh, "手动规则", "Manual rules"))
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                Spacer()
                ManisPill(
                    manualExpanded ? ManisFormat.tr(store.zh, "收起 ▾", "Collapse ▾") : ManisFormat.tr(store.zh, "展开 ▸", "Expand ▸"),
                    foreground: manualExpanded ? .white : ManisTheme.inkSecondary,
                    background: manualExpanded ? ManisTheme.accent : ManisTheme.surface
                )
            }
            .contentShape(Rectangle())
            .onTapGesture {
                manualExpanded.toggle()
                hovered = nil
                if case .rule(let id) = pinned, id.hasPrefix("manual:") != manualExpanded {
                    pinned = nil
                }
            }

            HStack(spacing: 6) {
                ManisPill(ManisFormat.tr(store.zh, "独立分流组", "Per-rule"), foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                Text(manualExpanded
                     ? ManisFormat.tr(store.zh, "\(children.count) 条独立规则 · 仅展示本组连线", "\(children.count) rules · manual wires only")
                     : ManisFormat.tr(store.zh, "\(children.count) 条（\(enabledCount) 生效）· 折叠不连线", "\(children.count) (\(enabledCount) active) · wires hidden"))
                    .font(.system(size: 10.5))
                    .foregroundColor(ManisTheme.inkMuted)
                    .lineLimit(1)
            }

            if manualExpanded {
                VStack(spacing: 5) {
                    ForEach(children) { child in
                        manualChildCard(child, eval: eval)
                    }
                }
                .padding(.leading, 8)
                .overlay(
                    Rectangle().fill(ManisTheme.accent.opacity(0.45)).frame(width: 2),
                    alignment: .leading
                )
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 7)
        .background(ManisTheme.surfaceSubtle)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .strokeBorder(manualExpanded ? ManisTheme.accent.opacity(0.55) : ManisTheme.hairlineStrong, lineWidth: 1)
        )
        .opacity(dimmed ? 0.35 : 1.0)
    }

    private func manualChildCard(_ item: RulesTopoItem, eval: EvalRulesGraph) -> some View {
        let highlighted = eval.hlRules.contains(item.id)
        let isPinned = pinnedRuleId == item.id
        let dimmed = activeFocus != nil && !highlighted

        return VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                ManisPill(item.order, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface, monospaced: true)
                Text(item.title)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                if isPinned {
                    ManisPill(ManisFormat.tr(store.zh, "已锁定", "Pinned"), foreground: .white, background: ManisTheme.routeTrace)
                }
                if let idx = item.manualIndex {
                    Toggle("", isOn: Binding(
                        get: { item.enabled },
                        set: { store.toggleManualRule(index: idx, enabled: $0) }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .labelsHidden()
                }
            }
            Text("→ \(item.targetPolicy)")
                .font(.system(size: 10.5))
                .foregroundColor(ManisTheme.inkMuted)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .background(highlighted ? ManisTheme.routeTraceSoft : ManisTheme.surface)
        .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(highlighted ? ManisTheme.routeTrace : ManisTheme.hairline, lineWidth: 1))
        .opacity(dimmed ? 0.28 : (item.enabled ? 1.0 : 0.55))
        .background(trackTopoRect(key: "r:\(item.id)", space: spaceName))
        .onHover { isOver in
            if isOver { hovered = .rule(item.id) }
            else if hovered == .rule(item.id) { hovered = nil }
        }
        .onTapGesture {
            pinned = (pinned == .rule(item.id)) ? nil : .rule(item.id)
        }
    }

    private func singleRuleCard(_ item: RulesTopoItem, eval: EvalRulesGraph) -> some View {
        let suppressed = manualExpanded
        let highlighted = !suppressed && eval.hlRules.contains(item.id)
        let isPinned = !suppressed && pinnedRuleId == item.id
        let dimmed = suppressed || (activeFocus != nil && !highlighted)

        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                ManisPill(item.order, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface, monospaced: true)
                Text(item.title)
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                if isPinned {
                    ManisPill(ManisFormat.tr(store.zh, "已锁定", "Pinned"), foreground: .white, background: ManisTheme.routeTrace)
                }
                if let bid = item.blockId {
                    Toggle("", isOn: Binding(
                        get: { item.enabled },
                        set: { store.toggleRuleBlock(blockId: bid, enabled: $0) }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .labelsHidden()
                } else if item.isFinal {
                    Picker("", selection: Binding(
                        get: { store.snapshot.rules.finalTarget },
                        set: { store.setFallbackPolicy($0) }
                    )) {
                        ForEach(availableTargets, id: \.self) { t in Text(t).tag(t) }
                    }
                    .labelsHidden()
                    .controlSize(.mini)
                    .frame(width: 110)
                }
            }

            HStack(spacing: 5) {
                Text(item.subtitle)
                    .font(.system(size: 10.5))
                    .foregroundColor(ManisTheme.inkMuted)
                    .lineLimit(1)
                ForEach(item.samples, id: \.self) { sample in
                    Text(sample)
                        .font(.system(size: 9.5, design: .monospaced))
                        .foregroundColor(ManisTheme.inkSecondary)
                        .lineLimit(1)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(ManisTheme.surface)
                        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                }
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 7)
        .background(highlighted ? ManisTheme.routeTraceSoft : ManisTheme.surfaceSubtle)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(highlighted ? ManisTheme.routeTrace : ManisTheme.hairline, lineWidth: 1))
        .opacity(dimmed ? 0.30 : (item.enabled ? 1.0 : 0.56))
        .background(trackTopoRect(key: "r:\(item.id)", space: spaceName))
        .onHover { isOver in
            guard !manualExpanded else { return }
            if isOver { hovered = .rule(item.id) }
            else if hovered == .rule(item.id) { hovered = nil }
        }
        .onTapGesture {
            if manualExpanded {
                manualExpanded = false
                pinned = .rule(item.id)
                return
            }
            pinned = (pinned == .rule(item.id)) ? nil : .rule(item.id)
        }
    }

    // MARK: - Column 2: Policy Groups

    private func policiesColumn(model: BuiltRulesModel, eval: EvalRulesGraph) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ManisPill(
                ManisFormat.tr(store.zh, "02 · 策略组（\(model.policySlots.count)）", "02 · POLICY GROUPS (\(model.policySlots.count))"),
                foreground: ManisTheme.accent,
                background: ManisTheme.accentSoft
            )
            Divider().opacity(0.45)
            ScrollView(.vertical, showsIndicators: false) {
                let managedByName = Dictionary(uniqueKeysWithValues: store.snapshot.managedPolicies.map { ($0.name, $0.id) })
                let managedOrder = store.snapshot.managedPolicies.map(\.id)
                LazyVStack(spacing: 6) {
                    ForEach(model.policySlots) { slot in
                        if !slot.isDirect && !slot.isReject, let mid = managedByName[slot.name] {
                            policySlotCard(slot, eval: eval)
                                .onDrag {
                                    draggingPolicyId = mid
                                    return NSItemProvider(object: mid as NSString)
                                }
                                .onDrop(
                                    of: [UTType.text],
                                    delegate: PolicyGroupDropDelegate(
                                        targetPolicyId: mid,
                                        currentOrder: managedOrder,
                                        draggingPolicyId: $draggingPolicyId,
                                        onReorder: { store.reorderPolicyGroups($0) }
                                    )
                                )
                        } else {
                            policySlotCard(slot, eval: eval)
                        }
                    }
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 4)
            }
            .background(trackTopoRect(key: "vp:policies", space: spaceName))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func policySlotCard(_ slot: RulesTopoPolicySlot, eval: EvalRulesGraph) -> some View {
        let highlighted = eval.hlPolicies.contains(slot.name)
        let retarget = eval.retargetCandidates[slot.name]
        let isHoveredSwitch = retarget != nil && hoveredPolicyName == slot.name
        let isCurrentTarget = eval.currentPinnedTarget == slot.name
        let isBuiltin = slot.isDirect || slot.isReject
        let dimmed = activeFocus != nil && !highlighted && !isHoveredSwitch

        let (bg, border): (Color, Color) = {
            if isHoveredSwitch { return (ManisTheme.routeTraceSoft, ManisTheme.routeTrace) }
            if highlighted {
                return isBuiltin ? (ManisTheme.surfaceElevated, ManisTheme.hairlineStrong) : (ManisTheme.accentSoft, ManisTheme.accent)
            }
            return (ManisTheme.surfaceSubtle, ManisTheme.hairline)
        }()

        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(slot.name)
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                if isCurrentTarget {
                    ManisPill(ManisFormat.tr(store.zh, "当前目标", "Current"), foreground: ManisTheme.success, background: ManisTheme.successSoft)
                } else if isHoveredSwitch {
                    ManisPill(ManisFormat.tr(store.zh, "点击切换", "Switch"), foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
                } else {
                    ManisPill(
                        isBuiltin ? ManisFormat.tr(store.zh, "内置策略", "Built-in") : ManisFormat.strategyBadge(slot.strategy, zh: store.zh),
                        foreground: ManisTheme.inkSecondary,
                        background: ManisTheme.surface
                    )
                }
            }
            HStack(spacing: 6) {
                Text(slot.isDirect ? ManisFormat.tr(store.zh, "跳过代理直连本地网络", "Bypass proxy directly")
                     : slot.isReject ? ManisFormat.tr(store.zh, "拒绝命中连接", "Drop matching traffic")
                     : ManisFormat.tr(store.zh, "激活：\(slot.exitName)", "Active: \(slot.exitName)"))
                    .font(.system(size: 10.5))
                    .foregroundColor(ManisTheme.inkMuted)
                    .lineLimit(1)
                Spacer()
                if slot.isDirect {
                    Text("0 ms").font(.system(size: 10.5, design: .monospaced)).foregroundColor(ManisTheme.inkMuted)
                } else if !slot.isReject {
                    ManisLatencyView(
                        latencyMs: slot.latencyMs,
                        measuredAt: slot.latencyMeasuredAtUnixSecs,
                        zh: store.zh,
                        compact: true
                    )
                }
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 7)
        .background(bg)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(border, lineWidth: 1))
        .opacity(dimmed ? 0.28 : 1.0)
        .background(trackTopoRect(key: "rp:\(slot.name)", space: spaceName))
        .onHover { isOver in
            if isOver { hovered = .policy(slot.name) }
            else if hovered == .policy(slot.name) { hovered = nil }
        }
        .onTapGesture(count: 2) {
            if !isBuiltin, let grp = store.snapshot.policies.groups.first(where: { $0.name == slot.name }) {
                store.testPolicyGroupLatency(groupName: grp.name, candidates: grp.candidates.map(\.name))
            }
        }
        .onTapGesture {
            if let action = retarget {
                switch action {
                case .manualRule(let idx):
                    store.retargetManualRule(index: idx, targetPolicy: slot.name)
                case .ruleBlock(let bid):
                    store.retargetRuleBlock(blockId: bid, targetPolicy: slot.name)
                case .finalFallback:
                    store.setFallbackPolicy(slot.name)
                }
                return
            }
            pinned = (pinned == .policy(slot.name)) ? nil : .policy(slot.name)
        }
    }

    // MARK: - Column 3: Active Exits

    private func exitsColumn(model: BuiltRulesModel, eval: EvalRulesGraph) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ManisPill(
                ManisFormat.tr(store.zh, "03 · 当前激活出口（\(model.exitSlots.count)）", "03 · ACTIVE EXITS (\(model.exitSlots.count))"),
                foreground: ManisTheme.success,
                background: ManisTheme.successSoft
            )
            Divider().opacity(0.45)
            ScrollView(.vertical, showsIndicators: false) {
                LazyVStack(spacing: 6) {
                    ForEach(model.exitSlots) { exit in
                        exitSlotCard(exit, eval: eval)
                    }
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 4)
            }
            .background(trackTopoRect(key: "vp:exits", space: spaceName))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func exitSlotCard(_ exit: RulesTopoExitSlot, eval: EvalRulesGraph) -> some View {
        let highlighted = eval.hlExits.contains(exit.name) || eval.previewExitName == exit.name
        let isBuiltin = exit.isDirect || exit.isReject
        let dimmed = activeFocus != nil && !highlighted
        let (bg, border): (Color, Color) = highlighted
            ? (isBuiltin ? (ManisTheme.surfaceElevated, ManisTheme.hairlineStrong) : (ManisTheme.successSoft, ManisTheme.success))
            : (ManisTheme.surfaceSubtle, ManisTheme.hairline)

        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                ManisPill(exit.region, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface, monospaced: true)
                Text(exit.isDirect ? ManisFormat.tr(store.zh, "本地直连出口", "Direct exit")
                     : exit.isReject ? ManisFormat.tr(store.zh, "拒绝出口", "Reject exit")
                     : exit.name)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                if isBuiltin {
                    ManisPill(exit.protocolName, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface)
                } else {
                    ManisLatencyView(
                        latencyMs: exit.latencyMs,
                        measuredAt: exit.latencyMeasuredAtUnixSecs,
                        zh: store.zh,
                        compact: true
                    )
                }
            }
            HStack(spacing: 6) {
                Text(exit.protocolName).font(.system(size: 10, design: .monospaced)).foregroundColor(ManisTheme.inkMuted)
                Spacer()
                Text(ManisFormat.tr(store.zh, "承接 \(exit.servingCount) 个策略组", "Serves \(exit.servingCount) groups"))
                    .font(.system(size: 10.5))
                    .foregroundColor(ManisTheme.inkMuted)
            }
            if !isBuiltin {
                Text(exit.exitIp.map { "IP \($0)" } ?? "IP —")
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundColor(ManisTheme.inkSecondary)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 6)
        .background(bg)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(border, lineWidth: 1))
        .opacity(dimmed ? 0.28 : 1.0)
        .background(trackTopoRect(key: "re:\(exit.name)", space: spaceName))
        .onHover { isOver in
            if isOver { hovered = .exit(exit.name) }
            else if hovered == .exit(exit.name) { hovered = nil }
        }
        .onTapGesture(count: 2) {
            if !isBuiltin,
               let srcNode = store.snapshot.nodeSources.flatMap(\.nodes).first(where: { $0.name == exit.name }) {
                store.testSourceLatency(nodes: [srcNode])
            }
        }
        .onTapGesture {
            pinned = (pinned == .exit(exit.name)) ? nil : .exit(exit.name)
        }
    }

    // MARK: - Model & Evaluation

    private struct BuiltRulesModel {
        let blockOrder: [String]
        let manualChildren: [RulesTopoItem]
        let topSingleByBlock: [String: RulesTopoItem]
        let finalItem: RulesTopoItem?
        let activeRules: [RulesTopoItem]
        let policySlots: [RulesTopoPolicySlot]
        let exitSlots: [RulesTopoExitSlot]
        let policyNames: Set<String>
        var topCount: Int {
            (manualChildren.isEmpty ? 0 : 1) + topSingleByBlock.count + (finalItem == nil ? 0 : 1)
        }
    }

    private struct EvalRulesGraph {
        var hlRules: Set<String> = []
        var hlPolicies: Set<String> = []
        var hlExits: Set<String> = []
        var currentPinnedTarget: String? = nil
        var retargetCandidates: [String: RulesTopoRetarget] = [:]
        var previewExitName: String? = nil
        var wires: [TopoBezierWire] = []
        var dots: [TopoPortDot] = []
    }

    private func buildModel() -> BuiltRulesModel {
        let localMap = Dictionary(uniqueKeysWithValues: store.snapshot.rules.localGroups.map { ($0.id, $0) })
        let remoteMap = Dictionary(uniqueKeysWithValues: store.snapshot.rules.remoteSources.map { ($0.id, $0) })

        var order: [String] = []
        for id in store.snapshot.rules.groupOrder {
            if (id == "manual" || localMap[id] != nil || remoteMap[id] != nil) && !order.contains(id) {
                order.append(id)
            }
        }
        for g in store.snapshot.rules.localGroups where !order.contains(g.id) { order.append(g.id) }
        for r in store.snapshot.rules.remoteSources where !order.contains(r.id) { order.append(r.id) }

        let manualChildren: [RulesTopoItem] = store.snapshot.rules.manualRules
            .filter { !$0.isFinal }
            .enumerated()
            .map { idx, rule in
                RulesTopoItem(
                    id: "manual:\(rule.index)",
                    order: "#\(idx + 1)",
                    title: rule.matchExpression,
                    subtitle: "→ \(rule.targetPolicy)",
                    samples: [],
                    targetPolicy: rule.targetPolicy,
                    enabled: rule.enabled,
                    isManualChild: true,
                    isFinal: false,
                    manualIndex: rule.index,
                    blockId: nil,
                    retarget: .manualRule(rule.index)
                )
            }

        var topSingles: [String: RulesTopoItem] = [:]
        var orderedTopSingles: [RulesTopoItem] = []
        for (idx, bid) in order.enumerated() {
            let step = String(format: "%02d", idx + 1)
            if let local = localMap[bid] {
                let item = RulesTopoItem(
                    id: "local:\(local.id)",
                    order: step,
                    title: local.name,
                    subtitle: ManisFormat.tr(store.zh, "本地规则组 · \(local.ruleCount) 条", "Local · \(local.ruleCount) rules"),
                    samples: Array(local.rules.prefix(2).map(\.matchExpression)),
                    targetPolicy: local.targetPolicy,
                    enabled: local.enabled,
                    isManualChild: false,
                    isFinal: false,
                    manualIndex: nil,
                    blockId: local.id,
                    retarget: .ruleBlock(local.id)
                )
                topSingles[bid] = item
                orderedTopSingles.append(item)
            } else if let remote = remoteMap[bid] {
                let item = RulesTopoItem(
                    id: "remote:\(remote.id)",
                    order: step,
                    title: remote.name,
                    subtitle: ManisFormat.tr(store.zh, "远程规则源 · \(remote.ruleCount) 条", "Remote · \(remote.ruleCount) rules"),
                    samples: Array(remote.previewRules.prefix(2)),
                    targetPolicy: remote.targetPolicy,
                    enabled: remote.enabled,
                    isManualChild: false,
                    isFinal: false,
                    manualIndex: nil,
                    blockId: remote.id,
                    retarget: .ruleBlock(remote.id)
                )
                topSingles[bid] = item
                orderedTopSingles.append(item)
            }
        }

        let finalItem = RulesTopoItem(
            id: "final",
            order: "END",
            title: ManisFormat.tr(store.zh, "FINAL · 默认兜底", "FINAL · Default fallback"),
            subtitle: ManisFormat.tr(store.zh, "未命中以上规则的其余流量", "Traffic matching no rule above"),
            samples: ["MATCH"],
            targetPolicy: store.snapshot.rules.finalTarget,
            enabled: true,
            isManualChild: false,
            isFinal: true,
            manualIndex: nil,
            blockId: nil,
            retarget: .finalFallback
        )
        orderedTopSingles.append(finalItem)

        let activeRules = manualExpanded ? manualChildren : orderedTopSingles

        // Resolve policy exits transitively
        var rawExit: [String: (String, UInt64?, UInt64?)] = [:]
        for g in store.snapshot.policies.groups {
            rawExit[g.name] = (g.current ?? g.savedTarget ?? "DIRECT", g.latencyMs, g.latencyMeasuredAtUnixSecs)
        }
        func resolveFinalExit(_ name: String) -> (String, UInt64?, UInt64?) {
            var seen: Set<String> = [name]
            var curr = name
            var lat: UInt64? = nil
            var measuredAt: UInt64? = nil
            while let (next, ms, ts) = rawExit[curr] {
                lat = ms ?? lat
                measuredAt = ts ?? measuredAt
                if rawExit[next] != nil && seen.insert(next).inserted { curr = next }
                else { return (next, lat, measuredAt) }
            }
            return ("DIRECT", lat, measuredAt)
        }

        var policySlots: [RulesTopoPolicySlot] = []
        var seenPolicies = Set<String>()
        var policyNames = Set<String>()
        for g in store.snapshot.policies.groups where g.name != "Manis Global" {
            policyNames.insert(g.name)
            seenPolicies.insert(g.name)
            let (exitName, lat, measuredAt) = resolveFinalExit(g.name)
            policySlots.append(RulesTopoPolicySlot(name: g.name, strategy: g.strategy, exitName: exitName, latencyMs: lat, latencyMeasuredAtUnixSecs: measuredAt, isDirect: false, isReject: false))
        }

        var extraTargets = activeRules.map(\.targetPolicy)
        if pinnedRuleId != nil {
            extraTargets.append("DIRECT")
            extraTargets.append("REJECT")
        }
        for t in extraTargets where !t.isEmpty && seenPolicies.insert(t).inserted {
            let isD = t == "DIRECT"
            let isR = t == "REJECT"
            policySlots.append(RulesTopoPolicySlot(
                name: t,
                strategy: (isD || isR) ? "builtin" : "global",
                exitName: isD ? "DIRECT" : (isR ? "REJECT" : (store.snapshot.policies.globalTarget ?? "DIRECT")),
                latencyMs: nil,
                latencyMeasuredAtUnixSecs: nil,
                isDirect: isD,
                isReject: isR
            ))
        }

        var nodeMeta: [String: SourceNodeData] = [:]
        for n in store.snapshot.nodeSources.flatMap(\.nodes) where nodeMeta[n.name] == nil {
            nodeMeta[n.name] = n
        }

        var exitCounts: [String: Int] = [:]
        var exitOrder: [String] = []
        for s in policySlots {
            if exitCounts[s.exitName] == nil { exitOrder.append(s.exitName) }
            exitCounts[s.exitName, default: 0] += 1
        }
        let exitSlots: [RulesTopoExitSlot] = exitOrder.map { ename in
            let isD = ename == "DIRECT"
            let isR = ename == "REJECT"
            let meta = nodeMeta[ename]
            let fallbackSlot = policySlots.first(where: { $0.exitName == ename })
            return RulesTopoExitSlot(
                name: ename,
                region: isD ? "CN" : (isR ? "NO" : (meta?.region ?? "--")),
                protocolName: isD ? "DIRECT" : (isR ? "REJECT" : (meta?.protocolName ?? "Proxy")),
                latencyMs: (isD || isR) ? nil : (meta?.latencyMs ?? fallbackSlot?.latencyMs),
                latencyMeasuredAtUnixSecs: (isD || isR) ? nil : (meta?.latencyMeasuredAtUnixSecs ?? fallbackSlot?.latencyMeasuredAtUnixSecs),
                exitIp: (isD || isR) ? nil : meta?.exitIp,
                servingCount: exitCounts[ename] ?? 0,
                isDirect: isD,
                isReject: isR
            )
        }

        return BuiltRulesModel(
            blockOrder: order,
            manualChildren: manualChildren,
            topSingleByBlock: topSingles,
            finalItem: finalItem,
            activeRules: activeRules,
            policySlots: policySlots,
            exitSlots: exitSlots,
            policyNames: policyNames
        )
    }

    private func evaluate(model: BuiltRulesModel) -> EvalRulesGraph {
        var ev = EvalRulesGraph()
        let hasFocus = activeFocus != nil

        switch activeFocus {
        case nil: break
        case .rule(let rid):
            if let item = model.activeRules.first(where: { $0.id == rid }) {
                ev.hlRules.insert(item.id)
                if let slot = model.policySlots.first(where: { $0.name == item.targetPolicy }) {
                    ev.hlPolicies.insert(slot.name)
                    ev.hlExits.insert(slot.exitName)
                }
            }
        case .policy(let pname):
            if let slot = model.policySlots.first(where: { $0.name == pname }) {
                ev.hlPolicies.insert(slot.name)
                ev.hlExits.insert(slot.exitName)
                for r in model.activeRules where r.enabled && r.targetPolicy == slot.name {
                    ev.hlRules.insert(r.id)
                }
            }
        case .exit(let ename):
            for slot in model.policySlots where slot.exitName == ename {
                ev.hlExits.insert(slot.exitName)
                ev.hlPolicies.insert(slot.name)
            }
            for r in model.activeRules where r.enabled && ev.hlPolicies.contains(r.targetPolicy) {
                ev.hlRules.insert(r.id)
            }
        }

        var previewSwitch: (String, String)? = nil
        if let prid = pinnedRuleId, let pinnedRule = model.activeRules.first(where: { $0.id == prid }) {
            ev.currentPinnedTarget = pinnedRule.targetPolicy
            for slot in model.policySlots where slot.name != pinnedRule.targetPolicy {
                let allowed: Bool = {
                    switch pinnedRule.retarget {
                    case .ruleBlock(let bid) where bid.hasPrefix("qx-rule-"):
                        return slot.name == "DIRECT" || model.policyNames.contains(slot.name)
                    default:
                        return slot.name == "DIRECT" || slot.name == "REJECT" || model.policyNames.contains(slot.name)
                    }
                }()
                if allowed {
                    ev.retargetCandidates[slot.name] = pinnedRule.retarget
                }
            }
            if let hp = hoveredPolicyName, ev.retargetCandidates[hp] != nil {
                previewSwitch = (pinnedRule.id, hp)
                ev.previewExitName = model.policySlots.first(where: { $0.name == hp })?.exitName
            }
        }

        let referenced = Set(model.activeRules.map(\.targetPolicy))

        // Stage 1 -> 2 wires
        for item in model.activeRules {
            let hl = ev.hlRules.contains(item.id) && ev.hlPolicies.contains(item.targetPolicy)
            let (color, opacity, width, dashed, layer): (Color, Double, CGFloat, Bool, Int) = {
                if hl { return (ManisTheme.routeTrace, 1.0, 2.5, !item.enabled, 2) }
                if !item.enabled { return (ManisTheme.inkMuted, 0.16, 1.1, true, 0) }
                if hasFocus { return (ManisTheme.inkMuted, 0.06, 1.0, false, 0) }
                return (ManisTheme.routeTrace, 0.32, 1.45, false, 1)
            }()
            ev.wires.append(TopoBezierWire(
                id: "rp:\(item.id)",
                fromKey: "r:\(item.id)",
                toKey: "rp:\(item.targetPolicy)",
                fromCol: "vp:rules",
                toCol: "vp:policies",
                color: color,
                opacity: opacity,
                width: width,
                dashed: dashed,
                layer: layer
            ))
        }

        if let (rid, target) = previewSwitch {
            ev.wires.append(TopoBezierWire(
                id: "preview:\(rid):\(target)",
                fromKey: "r:\(rid)",
                toKey: "rp:\(target)",
                fromCol: "vp:rules",
                toCol: "vp:policies",
                color: ManisTheme.routeTrace,
                opacity: 0.90,
                width: 2.2,
                dashed: true,
                layer: 3
            ))
        }

        // Stage 2 -> 3 wires
        for slot in model.policySlots {
            let isPrev = previewSwitch?.1 == slot.name
            if manualExpanded && !referenced.contains(slot.name) && !ev.hlPolicies.contains(slot.name) && !isPrev {
                continue
            }
            let hl = isPrev || (ev.hlPolicies.contains(slot.name) && ev.hlExits.contains(slot.exitName))
            let isBuiltin = slot.isDirect || slot.isReject
            let (color, opacity, width, dashed, layer): (Color, Double, CGFloat, Bool, Int) = {
                if isPrev { return (ManisTheme.success, 0.88, 2.2, true, 3) }
                if hl { return (isBuiltin ? ManisTheme.inkPrimary : ManisTheme.success, 1.0, 2.5, false, 2) }
                if hasFocus { return (ManisTheme.inkMuted, 0.06, 1.0, false, 0) }
                return (ManisTheme.success, 0.34, 1.5, false, 1)
            }()
            ev.wires.append(TopoBezierWire(
                id: "pe:\(slot.name)",
                fromKey: "rp:\(slot.name)",
                toKey: "re:\(slot.exitName)",
                fromCol: "vp:policies",
                toCol: "vp:exits",
                color: color,
                opacity: opacity,
                width: width,
                dashed: dashed,
                layer: layer
            ))
        }

        // Port dots
        for item in model.activeRules {
            let hl = ev.hlRules.contains(item.id)
            ev.dots.append(TopoPortDot(id: "dr:\(item.id)", key: "r:\(item.id)", col: "vp:rules", isLeft: false, color: hl ? ManisTheme.routeTrace : ManisTheme.inkMuted, filled: hl, emphasized: hl, dimmed: hasFocus && !hl))
        }
        for slot in model.policySlots {
            let hl = ev.hlPolicies.contains(slot.name) || previewSwitch?.1 == slot.name
            let dimmed = hasFocus && !hl
            ev.dots.append(TopoPortDot(id: "dpl:\(slot.name)", key: "rp:\(slot.name)", col: "vp:policies", isLeft: true, color: hl ? ManisTheme.routeTrace : ManisTheme.inkMuted, filled: hl, emphasized: hl, dimmed: dimmed))
            ev.dots.append(TopoPortDot(id: "dpr:\(slot.name)", key: "rp:\(slot.name)", col: "vp:policies", isLeft: false, color: hl ? ((slot.isDirect || slot.isReject) ? ManisTheme.inkPrimary : ManisTheme.success) : ManisTheme.inkMuted, filled: hl, emphasized: hl, dimmed: dimmed))
        }
        for exit in model.exitSlots {
            let hl = ev.hlExits.contains(exit.name) || ev.previewExitName == exit.name
            ev.dots.append(TopoPortDot(id: "de:\(exit.name)", key: "re:\(exit.name)", col: "vp:exits", isLeft: true, color: hl ? ((exit.isDirect || exit.isReject) ? ManisTheme.inkPrimary : ManisTheme.success) : ManisTheme.inkMuted, filled: hl, emphasized: hl, dimmed: hasFocus && !hl))
        }

        return ev
    }
}

private struct TopoRuleDropDelegate: DropDelegate {
    let targetId: String
    let order: [String]
    @Binding var dragging: String?
    let onReorder: ([String]) -> Void

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: .move)
    }

    func performDrop(info: DropInfo) -> Bool {
        defer { dragging = nil }
        guard let src = dragging,
              src != targetId,
              let fromIdx = order.firstIndex(of: src),
              let toIdx = order.firstIndex(of: targetId) else {
            return false
        }
        var next = order
        let moved = next.remove(at: fromIdx)
        next.insert(moved, at: toIdx)
        onReorder(next)
        return true
    }
}
