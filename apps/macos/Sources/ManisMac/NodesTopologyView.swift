import ManisKit
import SwiftUI
import UniformTypeIdentifiers

// MARK: - Shared Coordinate PreferenceKey for SwiftUI Cubic Bézier Topology

struct TopoRectMapKey: PreferenceKey {
    static var defaultValue: [String: CGRect] = [:]
    static func reduce(value: inout [String: CGRect], nextValue: () -> [String: CGRect]) {
        value.merge(nextValue(), uniquingKeysWith: { _, new in new })
    }
}

struct TopoBezierWire: Identifiable {
    let id: String
    let fromKey: String
    let toKey: String
    let fromCol: String
    let toCol: String
    let color: Color
    let opacity: Double
    let width: CGFloat
    let dashed: Bool
    let layer: Int
}

struct TopoPortDot: Identifiable {
    let id: String
    let key: String
    let col: String
    let isLeft: Bool
    let color: Color
    let filled: Bool
    let emphasized: Bool
    let dimmed: Bool
}

struct TopoBezierCanvasOverlay: View {
    let rects: [String: CGRect]
    let wires: [TopoBezierWire]
    let dots: [TopoPortDot]

    var body: some View {
        Canvas { context, _ in
            let sorted = wires.sorted { $0.layer < $1.layer }
            for wire in sorted {
                guard let from = rects[wire.fromKey],
                      let to = rects[wire.toKey] else { continue }
                let p1 = CGPoint(x: from.maxX, y: from.midY)
                let p2 = CGPoint(x: to.minX, y: to.midY)
                let v1 = viewportVisibility(y: p1.y, vp: rects[wire.fromCol])
                let v2 = viewportVisibility(y: p2.y, vp: rects[wire.toCol])
                let vis = min(v1, v2)
                if vis <= 0.01 { continue }

                let dx = max((p2.x - p1.x) * 0.48, 28)
                var path = Path()
                path.move(to: p1)
                path.addCurve(
                    to: p2,
                    control1: CGPoint(x: p1.x + dx, y: p1.y),
                    control2: CGPoint(x: p2.x - dx, y: p2.y)
                )
                let style = wire.dashed
                    ? StrokeStyle(lineWidth: wire.width, lineCap: .round, dash: [5, 4])
                    : StrokeStyle(lineWidth: wire.width, lineCap: .round)
                context.stroke(path, with: .color(wire.color.opacity(wire.opacity * vis)), style: style)
            }

            for dot in dots {
                guard let rect = rects[dot.key] else { continue }
                let cx = dot.isLeft ? rect.minX : rect.maxX
                let cy = rect.midY
                let vis = viewportVisibility(y: cy, vp: rects[dot.col])
                if vis <= 0.05 { continue }
                let r: CGFloat = dot.emphasized ? 4.3 : 3.4
                let circle = Path(ellipseIn: CGRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2))
                let alpha = (dot.dimmed ? 0.28 : 1.0) * vis
                context.fill(circle, with: .color((dot.filled ? dot.color : ManisTheme.surface).opacity(alpha)))
                context.stroke(circle, with: .color(dot.color.opacity(alpha)), lineWidth: 1.5)
            }
        }
        .allowsHitTesting(false)
    }

    private func viewportVisibility(y: CGFloat, vp: CGRect?) -> Double {
        guard let vp else { return 1.0 }
        if y <= vp.minY || y >= vp.maxY { return 0.0 }
        let dist = min(y - vp.minY, vp.maxY - y)
        return min(max(Double(dist / 12.0), 0.0), 1.0)
    }
}

func trackTopoRect(key: String, space: String) -> some View {
    GeometryReader { geo in
        Color.clear.preference(key: TopoRectMapKey.self, value: [key: geo.frame(in: .named(space))])
    }
}

// MARK: - Nodes DAG Topology View

private enum NodesTopoFocus: Equatable {
    case policy(String)
    case node(String)
}

private struct PendingMemberEdit: Equatable {
    let parentPolicyId: String
    let parentPolicyName: String
    let targetKey: String
    let targetLabel: String
    let sourceId: String
    let nodeName: String
    let isAdd: Bool
}

private struct TopoPolicyModel: Identifiable {
    let id: String
    let managedId: String?
    let name: String
    let strategy: String
    let allowsManual: Bool
    let currentExit: String?
    let latencyMs: UInt64?
    let latencyMeasuredAtUnixSecs: UInt64?
    let members: [String]
}

private struct TopoNodeModel: Identifiable {
    var id: String { name }
    let name: String
    let region: String
    let protocolName: String
    let latencyMs: UInt64?
    let latencyMeasuredAtUnixSecs: UInt64?
    let exitIp: String?
    let sourceId: String
    let runtimeProvider: String?
    let memberSourceId: String?
    let activeAnywhere: Bool
}

struct NodesTopologyView: View {
    @EnvironmentObject private var store: ManisStore
    let searchFilter: String
    let onAddPolicyGroup: () -> Void

    @State private var sourceFilter: String? = nil
    @State private var hovered: NodesTopoFocus? = nil
    @State private var pinned: NodesTopoFocus? = nil
    @State private var pendingEdit: PendingMemberEdit? = nil
    @State private var rects: [String: CGRect] = [:]
    @State private var draggingPolicyId: String? = nil

    private let spaceName = "nodes-topo-space"

    private var activeFocus: NodesTopoFocus? { pinned ?? hovered }
    private var pinnedPolicyId: String? {
        if case .policy(let id) = pinned { return id }
        return nil
    }

    var body: some View {
        let model = buildModel()
        let eval = evaluateGraph(model: model)

        VStack(alignment: .leading, spacing: 10) {
            inspectorBar(model: model, eval: eval)

            if model.policies.isEmpty && model.allNodes.isEmpty {
                ManisCard(padding: 20) {
                    Text(ManisFormat.tr(store.zh, "尚未配置策略组与节点来源。", "No policy groups or node sources configured yet."))
                        .font(.system(size: 12.5))
                        .foregroundColor(ManisTheme.inkMuted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            } else {
                ZStack {
                    columnsContent(model: model, eval: eval)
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
                    if pendingEdit != nil {
                        pendingEdit = nil
                    } else if pinned != nil {
                        pinned = nil
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    // MARK: - Inspector Bar

    private func inspectorBar(model: BuiltNodesModel, eval: EvalNodesGraph) -> some View {
        ManisCard(padding: 10) {
            HStack(spacing: 8) {
                inspectorBreadcrumb(model: model)
                Spacer()
                legendSwatch(color: ManisTheme.success, label: ManisFormat.tr(store.zh, "当前激活出口", "Active exit"))
                legendSwatch(color: ManisTheme.accent, label: ManisFormat.tr(store.zh, "策略组成员", "Group member"))
                if pinned != nil {
                    Button(ManisFormat.tr(store.zh, "解除锁定", "Unpin")) {
                        pinned = nil
                        pendingEdit = nil
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
                Button(ManisFormat.tr(store.zh, "+ 新建策略组", "+ Policy Group")) {
                    onAddPolicyGroup()
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)
                .controlSize(.small)
            }
        }
    }

    @ViewBuilder
    private func inspectorBreadcrumb(model: BuiltNodesModel) -> some View {
        switch activeFocus {
        case nil:
            Text(ManisFormat.tr(store.zh, "悬停查看链路 · 单击策略组锁定以切换出口或 + / − 调整成员 · 双击测速", "Hover to trace · Click policy to pin & switch or + / − edit members · Double-click to benchmark"))
                .font(.system(size: 11.5))
                .foregroundColor(ManisTheme.inkSecondary)
                .lineLimit(1)
        case .policy(let pid):
            if let policy = model.policies.first(where: { $0.id == pid }) {
                HStack(spacing: 6) {
                    ManisPill(policy.name, foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                    ManisPill("\(ManisFormat.strategyBadge(policy.strategy, zh: store.zh)) · \(policy.members.count)", foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                    let hops = resolveChain(policies: model.policies, startId: policy.id)
                    ForEach(Array(hops.enumerated()), id: \.offset) { _, hop in
                        Text("→").font(.system(size: 10.5)).foregroundColor(ManisTheme.inkMuted)
                        ManisPill(
                            hop.0,
                            foreground: hop.1 ? ManisTheme.accent : ManisTheme.success,
                            background: hop.1 ? ManisTheme.accentSoft : ManisTheme.successSoft
                        )
                    }
                    if let pending = pendingEdit, pinnedPolicyId == policy.id {
                        ManisPill(
                            pending.isAdd
                                ? ManisFormat.tr(store.zh, "确认添加「\(pending.targetLabel)」", "Confirm add \(pending.targetLabel)")
                                : ManisFormat.tr(store.zh, "确认移除「\(pending.targetLabel)」", "Confirm remove \(pending.targetLabel)"),
                            foreground: pending.isAdd ? ManisTheme.success : ManisTheme.danger,
                            background: pending.isAdd ? ManisTheme.successSoft : ManisTheme.dangerSoft
                        )
                    } else if pinnedPolicyId == policy.id {
                        ManisPill(
                            policy.managedId != nil
                                ? ManisFormat.tr(store.zh, "已锁定 · 右侧可切换出口或 + / − 成员", "Pinned · Click to switch or + / − edit")
                                : ManisFormat.tr(store.zh, "已锁定", "Pinned"),
                            foreground: ManisTheme.routeTrace,
                            background: ManisTheme.routeTraceSoft
                        )
                    }
                }
            }
        case .node(let nodeName):
            let belongCount = model.policies.filter { $0.members.contains(nodeName) }.count
            let activeCount = model.policies.filter { $0.currentExit == nodeName }.count
            HStack(spacing: 6) {
                ManisPill(nodeName, foreground: ManisTheme.inkPrimary, background: ManisTheme.surfaceSubtle)
                ManisPill(ManisFormat.tr(store.zh, "属于 \(belongCount) 个策略组", "In \(belongCount) groups"), foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                if activeCount > 0 {
                    ManisPill(ManisFormat.tr(store.zh, "其中 \(activeCount) 组激活", "Active in \(activeCount)"), foreground: ManisTheme.success, background: ManisTheme.successSoft)
                }
            }
        }
    }

    // MARK: - Columns Layout

    @ViewBuilder
    private func columnsContent(model: BuiltNodesModel, eval: EvalNodesGraph) -> some View {
        let totalCols = max(model.layers.count, 1) + 1
        let content = HStack(alignment: .top, spacing: 0) {
            ForEach(Array(model.layers.enumerated()), id: \.offset) { layerIdx, indices in
                if layerIdx > 0 {
                    Spacer().frame(width: totalCols >= 3 ? 38 : 46)
                }
                let colKey = "vp:p:\(layerIdx)"
                let colTitle: String = {
                    let n = layerIdx + 1
                    if model.layers.count > 1 && layerIdx + 1 < model.layers.count {
                        return ManisFormat.tr(store.zh, String(format: "%02d · 复合策略组（%d）", n, indices.count), String(format: "%02d · COMPOSITE (%d)", n, indices.count))
                    }
                    return ManisFormat.tr(store.zh, String(format: "%02d · 策略组（%d）", n, indices.count), String(format: "%02d · POLICY GROUPS (%d)", n, indices.count))
                }()
                let isComposite = model.layers.count > 1 && layerIdx + 1 < model.layers.count

                VStack(alignment: .leading, spacing: 8) {
                    ManisPill(
                        colTitle,
                        foreground: isComposite ? ManisTheme.routeTrace : ManisTheme.accent,
                        background: isComposite ? ManisTheme.routeTraceSoft : ManisTheme.accentSoft
                    )
                    Divider().opacity(0.45)
                    ScrollView(.vertical, showsIndicators: false) {
                        let managedOrder = store.snapshot.managedPolicies.map(\.id)
                        LazyVStack(spacing: 6) {
                            ForEach(indices, id: \.self) { pIdx in
                                let item = model.policies[pIdx]
                                if let mid = item.managedId {
                                    policyCard(item, model: model, eval: eval)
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
                                    policyCard(item, model: model, eval: eval)
                                }
                            }
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 4)
                    }
                    .background(trackTopoRect(key: colKey, space: spaceName))
                }
                .frame(minWidth: totalCols >= 4 ? 220 : 180, maxWidth: .infinity, maxHeight: .infinity)
            }

            Spacer().frame(width: totalCols >= 3 ? 38 : 46)

            // Rightmost column: All Physical Nodes + Source Filter Chips
            VStack(alignment: .leading, spacing: 8) {
                let colNum = max(model.layers.count, 1) + 1
                ManisPill(
                    ManisFormat.tr(store.zh, String(format: "%02d · 全部节点（%d）", colNum, model.visibleNodes.count), String(format: "%02d · ALL NODES (%d)", colNum, model.visibleNodes.count)),
                    foreground: ManisTheme.success,
                    background: ManisTheme.successSoft
                )
                if model.sourceChips.count > 1 {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 5) {
                            sourceFilterChip(title: ManisFormat.tr(store.zh, "全部 (\(model.allNodes.count))", "All (\(model.allNodes.count))"), active: sourceFilter == nil) {
                                sourceFilter = nil
                            }
                            ForEach(model.sourceChips, id: \.0) { chip in
                                sourceFilterChip(title: "\(chip.1) (\(chip.2))", active: sourceFilter == chip.0) {
                                    sourceFilter = chip.0
                                }
                            }
                        }
                    }
                }
                Divider().opacity(0.45)
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(spacing: 6) {
                        ForEach(model.visibleNodes) { node in
                            nodeCard(node, model: model, eval: eval)
                        }
                    }
                    .padding(.horizontal, 6)
                    .padding(.vertical, 4)
                }
                .background(trackTopoRect(key: "vp:nodes", space: spaceName))
            }
            .frame(minWidth: totalCols >= 4 ? 230 : 200, maxWidth: .infinity, maxHeight: .infinity)
        }

        if totalCols >= 4 {
            ScrollView(.horizontal, showsIndicators: true) {
                content.frame(minWidth: CGFloat(totalCols) * 240 + CGFloat(totalCols - 1) * 40)
            }
        } else {
            content
        }
    }

    private func sourceFilterChip(title: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 10.5, weight: active ? .semibold : .medium))
                .foregroundColor(active ? ManisTheme.accent : ManisTheme.inkSecondary)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(active ? ManisTheme.accentSoft : ManisTheme.surfaceSubtle)
                .clipShape(Capsule())
                .overlay(Capsule().strokeBorder(active ? ManisTheme.accent.opacity(0.6) : ManisTheme.hairline, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    // MARK: - Cards

    private func policyCard(_ policy: TopoPolicyModel, model: BuiltNodesModel, eval: EvalNodesGraph) -> some View {
        let key = "p:\(policy.id)"
        let isPinned = pinnedPolicyId == policy.id
        let isHighlighted = eval.highlightedPolicies.contains(policy.id)
        let isActiveChild = eval.activeChainPolicies.contains(policy.id)
        let isParent = eval.parentPolicies.contains(policy.id)
        let memberEdit = eval.memberEdits[key]
        let isArmed = pendingEdit?.targetKey == key
        let dimmed = activeFocus != nil && !isHighlighted && !isArmed

        let (bg, border): (Color, Color) = {
            if let arm = pendingEdit, isArmed {
                return arm.isAdd ? (ManisTheme.successSoft, ManisTheme.success) : (ManisTheme.dangerSoft, ManisTheme.danger)
            }
            if isActiveChild { return (ManisTheme.successSoft, ManisTheme.success) }
            if isParent { return (ManisTheme.routeTraceSoft, ManisTheme.routeTrace) }
            if isHighlighted { return (ManisTheme.accentSoft, ManisTheme.accent) }
            return (ManisTheme.surfaceSubtle, ManisTheme.hairline)
        }()

        return VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                Text(policy.name)
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                if isPinned {
                    ManisPill(ManisFormat.tr(store.zh, "已锁定", "Pinned"), foreground: .white, background: ManisTheme.accent)
                } else if isActiveChild {
                    ManisPill(ManisFormat.tr(store.zh, "当前出口", "Active"), foreground: ManisTheme.success, background: ManisTheme.successSoft)
                } else if eval.pinnedSwitches[key] != nil {
                    ManisPill(ManisFormat.tr(store.zh, "点击切换", "Switch"), foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                } else if isParent {
                    ManisPill(ManisFormat.tr(store.zh, "上级组", "Parent"), foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft)
                }
                if let edit = memberEdit {
                    memberEditControl(edit)
                }
            }
            HStack(spacing: 6) {
                ManisPill(ManisFormat.strategyBadge(policy.strategy, zh: store.zh), foreground: ManisTheme.inkSecondary, background: ManisTheme.surface)
                Spacer()
                Text("\(policy.members.count)")
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundColor(ManisTheme.inkMuted)
            }
            HStack(spacing: 6) {
                Circle()
                    .fill(policy.currentExit != nil ? ManisTheme.success : ManisTheme.inkMuted)
                    .frame(width: 6, height: 6)
                Text(policy.currentExit ?? "—")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                ManisLatencyView(
                    latencyMs: policy.latencyMs,
                    measuredAt: policy.latencyMeasuredAtUnixSecs,
                    zh: store.zh,
                    compact: true
                )
            }
            .padding(.horizontal, 7)
            .padding(.vertical, 4)
            .background(ManisTheme.surface)
            .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 7)
        .background(bg)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(border, lineWidth: 1))
        .opacity(dimmed ? 0.28 : 1.0)
        .background(trackTopoRect(key: key, space: spaceName))
        .onHover { isOver in
            if isOver {
                hovered = .policy(policy.id)
            } else if hovered == .policy(policy.id) {
                hovered = nil
            }
        }
        .onTapGesture(count: 2) {
            store.testPolicyGroupLatency(groupName: policy.name, candidates: policy.members)
        }
        .onTapGesture {
            if pendingEdit != nil {
                pendingEdit = nil
                return
            }
            if let sw = eval.pinnedSwitches[key] {
                store.selectPolicy(group: sw.0, node: sw.1)
                return
            }
            pinned = (pinned == .policy(policy.id)) ? nil : .policy(policy.id)
        }
    }

    private func nodeCard(_ node: TopoNodeModel, model: BuiltNodesModel, eval: EvalNodesGraph) -> some View {
        let key = "n:\(node.name)"
        let isActiveExit = eval.activeChainNodes.contains(node.name)
        let isMember = eval.memberNodes.contains(node.name)
        let isFocusedNode = activeFocus == .node(node.name)
        let memberEdit = eval.memberEdits[key]
        let isArmed = pendingEdit?.targetKey == key
        let highlighted = isActiveExit || isMember || isFocusedNode || isArmed
        let dimmed = activeFocus != nil && !highlighted

        let (bg, border): (Color, Color) = {
            if let arm = pendingEdit, isArmed {
                return arm.isAdd ? (ManisTheme.successSoft, ManisTheme.success) : (ManisTheme.dangerSoft, ManisTheme.danger)
            }
            if isActiveExit || (isFocusedNode && node.activeAnywhere) { return (ManisTheme.successSoft, ManisTheme.success) }
            if isMember || isFocusedNode { return (ManisTheme.accentSoft, ManisTheme.accent) }
            return (ManisTheme.surfaceSubtle, ManisTheme.hairline)
        }()

        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                ManisPill(node.region, foreground: ManisTheme.inkSecondary, background: ManisTheme.surface, monospaced: true)
                Text(node.name)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                Spacer()
                if isActiveExit {
                    ManisPill(ManisFormat.tr(store.zh, "当前出口", "Active"), foreground: ManisTheme.success, background: ManisTheme.successSoft)
                } else if eval.pinnedSwitches[key] != nil {
                    ManisPill(ManisFormat.tr(store.zh, "点击切换", "Switch"), foreground: ManisTheme.accent, background: ManisTheme.accentSoft)
                }
                if let edit = memberEdit {
                    memberEditControl(edit)
                }
                Circle()
                    .fill(node.activeAnywhere ? ManisTheme.success : ManisTheme.inkMuted.opacity(0.4))
                    .frame(width: 6, height: 6)
            }
            HStack(spacing: 6) {
                Text(node.protocolName)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundColor(ManisTheme.inkMuted)
                Text(node.exitIp.map { "IP \($0)" } ?? (node.name == "DIRECT" ? ManisFormat.tr(store.zh, "本地直连", "Direct") : node.name == "REJECT" ? ManisFormat.tr(store.zh, "拒绝连接", "Reject") : "IP —"))
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundColor(ManisTheme.inkSecondary)
                    .lineLimit(1)
                Spacer()
                ManisLatencyView(
                    latencyMs: node.latencyMs,
                    measuredAt: node.latencyMeasuredAtUnixSecs,
                    zh: store.zh,
                    compact: true
                )
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 6)
        .background(bg)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(border, lineWidth: 1))
        .opacity(dimmed ? 0.28 : 1.0)
        .background(trackTopoRect(key: key, space: spaceName))
        .onHover { isOver in
            if isOver {
                hovered = .node(node.name)
            } else if hovered == .node(node.name) {
                hovered = nil
            }
        }
        .onTapGesture(count: 2) {
            if node.name != "DIRECT" && node.name != "REJECT",
               let srcNode = store.snapshot.nodeSources.flatMap(\.nodes).first(where: { $0.name == node.name }) {
                store.testSourceLatency(nodes: [srcNode])
            }
        }
        .onTapGesture {
            if pendingEdit != nil {
                pendingEdit = nil
                return
            }
            if let sw = eval.pinnedSwitches[key] {
                store.selectPolicy(group: sw.0, node: sw.1)
                return
            }
            if let sid = node.memberSourceId, sid != "builtin" {
                store.selectGlobalNode(sourceId: sid, nodeName: node.name)
            } else {
                pinned = (pinned == .node(node.name)) ? nil : .node(node.name)
            }
        }
    }

    @ViewBuilder
    private func memberEditControl(_ edit: PendingMemberEdit) -> some View {
        if pendingEdit == edit {
            HStack(spacing: 4) {
                Button(edit.isAdd ? ManisFormat.tr(store.zh, "✓ 添加", "✓ Add") : ManisFormat.tr(store.zh, "✓ 移除", "✓ Remove")) {
                    store.editPolicyGroupMember(
                        policyId: edit.parentPolicyId,
                        action: edit.isAdd ? "add" : "remove",
                        sourceId: edit.sourceId,
                        nodeName: edit.nodeName
                    )
                    pendingEdit = nil
                }
                .buttonStyle(.borderedProminent)
                .tint(edit.isAdd ? ManisTheme.success : ManisTheme.danger)
                .controlSize(.mini)
                Button("×") { pendingEdit = nil }
                    .buttonStyle(.bordered)
                    .controlSize(.mini)
            }
        } else {
            Button(edit.isAdd ? "+" : "−") {
                pendingEdit = edit
            }
            .buttonStyle(.borderedProminent)
            .tint(edit.isAdd ? ManisTheme.success : ManisTheme.danger)
            .controlSize(.mini)
        }
    }

    private func legendSwatch(color: Color, label: String) -> some View {
        HStack(spacing: 5) {
            RoundedRectangle(cornerRadius: 2).fill(color).frame(width: 14, height: 2.5)
            Text(label).font(.system(size: 11)).foregroundColor(ManisTheme.inkSecondary)
        }
    }

    // MARK: - DAG Graph Construction & Highlighting

    private struct BuiltNodesModel {
        let policies: [TopoPolicyModel]
        let layers: [[Int]]
        let layerOf: [Int]
        let policyEdges: [(Int, Int)]
        let hasIncomingPolicy: [Bool]
        let ancestorsOf: [Set<Int>]
        let allNodes: [TopoNodeModel]
        let visibleNodes: [TopoNodeModel]
        let sourceChips: [(String, String, Int)]
    }

    private struct EvalNodesGraph {
        var highlightedPolicies: Set<String> = []
        var activeChainPolicies: Set<String> = []
        var parentPolicies: Set<String> = []
        var activeChainNodes: Set<String> = []
        var memberNodes: Set<String> = []
        var pinnedSwitches: [String: (String, String)] = [:]
        var memberEdits: [String: PendingMemberEdit] = [:]
        var wires: [TopoBezierWire] = []
        var dots: [TopoPortDot] = []
    }

    private func buildModel() -> BuiltNodesModel {
        let managedByName = Dictionary(uniqueKeysWithValues: store.snapshot.managedPolicies.map { ($0.name, $0.id) })
        let policies: [TopoPolicyModel] = store.snapshot.policies.groups
            .filter { $0.name != "Manis Global" }
            .map { g in
                let mid = managedByName[g.name]
                return TopoPolicyModel(
                    id: mid ?? g.name,
                    managedId: mid,
                    name: g.name,
                    strategy: g.strategy,
                    allowsManual: g.allowsManualSelection,
                    currentExit: g.current ?? g.savedTarget,
                    latencyMs: g.latencyMs,
                    latencyMeasuredAtUnixSecs: g.latencyMeasuredAtUnixSecs,
                    members: g.candidates.map(\.name)
                )
            }

        let n = policies.count
        var nameToIdx: [String: Int] = [:]
        for (i, p) in policies.enumerated() { nameToIdx[p.name] = i }

        var children = Array(repeating: [Int](), count: n)
        var parents = Array(repeating: [Int](), count: n)
        var policyEdges: [(Int, Int)] = []
        var hasIncoming = Array(repeating: false, count: n)

        func canReach(_ start: Int, _ target: Int) -> Bool {
            var stack = [start]
            var seen = Set<Int>()
            while let cur = stack.popLast() {
                if cur == target { return true }
                if !seen.insert(cur).inserted { continue }
                stack.append(contentsOf: children[cur])
            }
            return false
        }

        for (fromIdx, p) in policies.enumerated() {
            var seenChild = Set<Int>()
            for m in p.members {
                if let toIdx = nameToIdx[m], toIdx != fromIdx, seenChild.insert(toIdx).inserted, !canReach(toIdx, fromIdx) {
                    children[fromIdx].append(toIdx)
                    parents[toIdx].append(fromIdx)
                    policyEdges.append((fromIdx, toIdx))
                    hasIncoming[toIdx] = true
                }
            }
        }

        var memo: [Int?] = Array(repeating: nil, count: n)
        func height(_ idx: Int) -> Int {
            if let cached = memo[idx] { return cached }
            let h = children[idx].map { height($0) + 1 }.max() ?? 0
            memo[idx] = h
            return h
        }
        let heights = (0..<n).map { height($0) }
        let maxH = heights.max() ?? 0
        var rawLayers = Array(repeating: [Int](), count: maxH + 1)
        for i in 0..<n { rawLayers[maxH - heights[i]].append(i) }
        let layers = rawLayers.filter { !$0.isEmpty }
        var layerOf = Array(repeating: 0, count: n)
        for (lIdx, group) in layers.enumerated() {
            for idx in group { layerOf[idx] = lIdx }
        }

        let ancestorsOf: [Set<Int>] = (0..<n).map { idx in
            var anc = Set<Int>()
            var stack = parents[idx]
            while let p = stack.popLast() {
                if anc.insert(p).inserted { stack.append(contentsOf: parents[p]) }
            }
            return anc
        }

        let activeExits = Set(policies.compactMap(\.currentExit))
        var allNodes: [TopoNodeModel] = []
        var seenNodes = Set<String>()
        var chips: [(String, String, Int)] = []

        for src in store.snapshot.nodeSources {
            var count = 0
            for node in src.nodes where seenNodes.insert(node.name).inserted {
                count += 1
                allNodes.append(TopoNodeModel(
                    name: node.name,
                    region: node.region,
                    protocolName: node.protocolName,
                    latencyMs: node.latencyMs,
                    latencyMeasuredAtUnixSecs: node.latencyMeasuredAtUnixSecs,
                    exitIp: node.exitIp,
                    sourceId: src.id,
                    runtimeProvider: node.runtimeProviderName,
                    memberSourceId: node.sourceId.isEmpty ? nil : node.sourceId,
                    activeAnywhere: activeExits.contains(node.name)
                ))
            }
            if count > 0 {
                let label = src.id == "saved" ? ManisFormat.tr(store.zh, "单节点", "Saved") : src.name
                chips.append((src.id, label, count))
            }
        }

        for p in policies {
            for m in p.members where nameToIdx[m] == nil && seenNodes.insert(m).inserted {
                let isBuiltin = (m == "DIRECT" || m == "REJECT")
                allNodes.append(TopoNodeModel(
                    name: m,
                    region: m == "DIRECT" ? "CN" : (m == "REJECT" ? "NO" : "--"),
                    protocolName: isBuiltin ? m : "Proxy",
                    latencyMs: nil,
                    latencyMeasuredAtUnixSecs: nil,
                    exitIp: nil,
                    sourceId: "runtime",
                    runtimeProvider: nil,
                    memberSourceId: isBuiltin ? "builtin" : nil,
                    activeAnywhere: activeExits.contains(m)
                ))
            }
        }

        let q = searchFilter.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let visibleNodes = allNodes.filter { node in
            if let sf = sourceFilter, node.sourceId != sf { return false }
            if q.isEmpty { return true }
            return node.name.lowercased().contains(q) || node.region.lowercased().contains(q) || node.protocolName.lowercased().contains(q)
        }

        return BuiltNodesModel(
            policies: policies,
            layers: layers,
            layerOf: layerOf,
            policyEdges: policyEdges,
            hasIncomingPolicy: hasIncoming,
            ancestorsOf: ancestorsOf,
            allNodes: allNodes,
            visibleNodes: visibleNodes,
            sourceChips: chips
        )
    }

    private func evaluateGraph(model: BuiltNodesModel) -> EvalNodesGraph {
        var ev = EvalNodesGraph()
        let nameToIdx = Dictionary(uniqueKeysWithValues: model.policies.enumerated().map { ($0.element.name, $0.offset) })
        var activePolicyEdges = Set<String>()
        var highlightedPolicyEdges = Set<String>()

        if case .policy(let fid) = activeFocus,
           let fIdx = model.policies.firstIndex(where: { $0.id == fid }) {
            let focused = model.policies[fIdx]
            ev.highlightedPolicies.insert(focused.id)
            for (fromIdx, toIdx) in model.policyEdges {
                let ek = "\(fromIdx)->\(toIdx)"
                if fromIdx == fIdx {
                    let child = model.policies[toIdx]
                    highlightedPolicyEdges.insert(ek)
                    ev.highlightedPolicies.insert(child.id)
                    if focused.currentExit == child.name {
                        ev.activeChainPolicies.insert(child.id)
                        activePolicyEdges.insert(ek)
                    }
                } else if toIdx == fIdx {
                    let parent = model.policies[fromIdx]
                    highlightedPolicyEdges.insert(ek)
                    ev.highlightedPolicies.insert(parent.id)
                    ev.parentPolicies.insert(parent.id)
                }
            }
            // Transitive active chain
            var visited = Set([fIdx])
            var curr = fIdx
            while let exit = model.policies[curr].currentExit {
                if let nextIdx = nameToIdx[exit] {
                    activePolicyEdges.insert("\(curr)->\(nextIdx)")
                    highlightedPolicyEdges.insert("\(curr)->\(nextIdx)")
                    if !visited.insert(nextIdx).inserted { break }
                    ev.highlightedPolicies.insert(model.policies[nextIdx].id)
                    ev.activeChainPolicies.insert(model.policies[nextIdx].id)
                    curr = nextIdx
                } else {
                    ev.activeChainNodes.insert(exit)
                    break
                }
            }
            for m in focused.members where nameToIdx[m] == nil {
                ev.memberNodes.insert(m)
            }
        } else if case .node(let fname) = activeFocus {
            var queue: [Int] = []
            var activeOwners = Set<Int>()
            var visited = Set<Int>()
            for (idx, p) in model.policies.enumerated() where p.members.contains(fname) {
                ev.highlightedPolicies.insert(p.id)
                if p.currentExit == fname {
                    ev.activeChainPolicies.insert(p.id)
                    activeOwners.insert(idx)
                }
                visited.insert(idx)
                queue.append(idx)
            }
            var head = 0
            while head < queue.count {
                let cIdx = queue[head]; head += 1
                let cName = model.policies[cIdx].name
                let cActive = activeOwners.contains(cIdx)
                for (pIdx, tIdx) in model.policyEdges where tIdx == cIdx {
                    let ek = "\(pIdx)->\(cIdx)"
                    highlightedPolicyEdges.insert(ek)
                    ev.highlightedPolicies.insert(model.policies[pIdx].id)
                    if cActive && model.policies[pIdx].currentExit == cName {
                        activePolicyEdges.insert(ek)
                        activeOwners.insert(pIdx)
                        ev.activeChainPolicies.insert(model.policies[pIdx].id)
                    } else {
                        ev.parentPolicies.insert(model.policies[pIdx].id)
                    }
                    if visited.insert(pIdx).inserted { queue.append(pIdx) }
                }
            }
        }

        // Pinned switches & +/- member edits
        if let pid = pinnedPolicyId,
           let parentIdx = model.policies.firstIndex(where: { $0.id == pid }) {
            let parent = model.policies[parentIdx]
            if parent.allowsManual {
                for p in model.policies where p.id != parent.id && parent.members.contains(p.name) {
                    ev.pinnedSwitches["p:\(p.id)"] = (parent.name, p.name)
                }
                for node in model.visibleNodes where parent.members.contains(node.name) {
                    ev.pinnedSwitches["n:\(node.name)"] = (parent.name, node.name)
                }
            }
            if let parentManagedId = parent.managedId {
                let parentLayer = model.layerOf[parentIdx]
                for (idx, p) in model.policies.enumerated() {
                    guard model.layerOf[idx] > parentLayer,
                          !model.ancestorsOf[parentIdx].contains(idx),
                          let targetManagedId = p.managedId else { continue }
                    let isDirect = parent.members.contains(p.name)
                    if isDirect && parent.members.count <= 1 { continue }
                    let key = "p:\(p.id)"
                    ev.memberEdits[key] = PendingMemberEdit(
                        parentPolicyId: parentManagedId,
                        parentPolicyName: parent.name,
                        targetKey: key,
                        targetLabel: p.name,
                        sourceId: "policy:\(targetManagedId)",
                        nodeName: p.name,
                        isAdd: !isDirect
                    )
                }
                for node in model.visibleNodes {
                    guard let msid = node.memberSourceId else { continue }
                    let isDirect = parent.members.contains(node.name)
                    if isDirect && parent.members.count <= 1 { continue }
                    let key = "n:\(node.name)"
                    ev.memberEdits[key] = PendingMemberEdit(
                        parentPolicyId: parentManagedId,
                        parentPolicyName: parent.name,
                        targetKey: key,
                        targetLabel: node.name,
                        sourceId: msid,
                        nodeName: node.name,
                        isAdd: !isDirect
                    )
                }
            }
        }

        // Build Bézier wires
        let visibleNames = Set(model.visibleNodes.map(\.name))
        let dense = model.visibleNodes.count > 10
        let hasFocus = activeFocus != nil

        for (fromIdx, toIdx) in model.policyEdges {
            let fromP = model.policies[fromIdx]
            let toP = model.policies[toIdx]
            let ek = "\(fromIdx)->\(toIdx)"
            let onChain = activePolicyEdges.contains(ek)
            let hl = highlightedPolicyEdges.contains(ek)
            let isActive = fromP.currentExit == toP.name

            let (color, opacity, width, dashed, layer): (Color, Double, CGFloat, Bool, Int) = {
                if onChain { return (ManisTheme.success, 1.0, 2.75, false, 3) }
                if hl {
                    let isParent = ev.parentPolicies.contains(fromP.id)
                    return isParent ? (ManisTheme.routeTrace, 0.85, 2.0, true, 2) : (ManisTheme.accent, 0.90, 2.0, false, 2)
                }
                if hasFocus { return (ManisTheme.inkMuted, 0.08, 1.0, false, 0) }
                if isActive { return (ManisTheme.success, 0.62, 1.8, false, 2) }
                return (ManisTheme.accent, 0.24, 1.2, false, 1)
            }()
            ev.wires.append(TopoBezierWire(
                id: "pp:\(ek)",
                fromKey: "p:\(fromP.id)",
                toKey: "p:\(toP.id)",
                fromCol: "vp:p:\(model.layerOf[fromIdx])",
                toCol: "vp:p:\(model.layerOf[toIdx])",
                color: color,
                opacity: opacity,
                width: width,
                dashed: dashed,
                layer: layer
            ))
        }

        for (pIdx, p) in model.policies.enumerated() {
            let visCount = p.members.filter { nameToIdx[$0] == nil && visibleNames.contains($0) }.count
            for m in p.members where nameToIdx[m] == nil && visibleNames.contains(m) {
                let isActive = p.currentExit == m
                let onChain = ev.activeChainNodes.contains(m) && (ev.activeChainPolicies.contains(p.id) || activeFocus == .policy(p.id))
                let hl = (activeFocus == .policy(p.id)) || (activeFocus == .node(m))
                if hl || onChain {
                    let (color, opacity, width, layer): (Color, Double, CGFloat, Int) = {
                        if isActive || onChain { return (ManisTheme.success, 1.0, 2.75, 3) }
                        if visCount > 16 { return (ManisTheme.accent, 0.42, 1.35, 1) }
                        if visCount > 8 { return (ManisTheme.accent, 0.68, 1.7, 1) }
                        return (ManisTheme.accent, 0.92, 2.0, 1)
                    }()
                    ev.wires.append(TopoBezierWire(
                        id: "pn:\(p.id):\(m)",
                        fromKey: "p:\(p.id)",
                        toKey: "n:\(m)",
                        fromCol: "vp:p:\(model.layerOf[pIdx])",
                        toCol: "vp:nodes",
                        color: color,
                        opacity: opacity,
                        width: width,
                        dashed: !hl,
                        layer: layer
                    ))
                } else if hasFocus {
                    if !dense || isActive {
                        ev.wires.append(TopoBezierWire(
                            id: "pn:\(p.id):\(m)",
                            fromKey: "p:\(p.id)",
                            toKey: "n:\(m)",
                            fromCol: "vp:p:\(model.layerOf[pIdx])",
                            toCol: "vp:nodes",
                            color: ManisTheme.inkMuted,
                            opacity: 0.06,
                            width: 1.0,
                            dashed: false,
                            layer: 0
                        ))
                    }
                } else if isActive {
                    ev.wires.append(TopoBezierWire(
                        id: "pn:\(p.id):\(m)",
                        fromKey: "p:\(p.id)",
                        toKey: "n:\(m)",
                        fromCol: "vp:p:\(model.layerOf[pIdx])",
                        toCol: "vp:nodes",
                        color: ManisTheme.success,
                        opacity: dense ? 0.44 : 0.36,
                        width: 1.6,
                        dashed: false,
                        layer: 1
                    ))
                } else if !dense {
                    ev.wires.append(TopoBezierWire(
                        id: "pn:\(p.id):\(m)",
                        fromKey: "p:\(p.id)",
                        toKey: "n:\(m)",
                        fromCol: "vp:p:\(model.layerOf[pIdx])",
                        toCol: "vp:nodes",
                        color: ManisTheme.inkMuted,
                        opacity: 0.14,
                        width: 1.0,
                        dashed: false,
                        layer: 0
                    ))
                }
            }
        }

        if let arm = pendingEdit, let pIdx = model.policies.firstIndex(where: { $0.id == arm.parentPolicyId }) {
            let toCol: String = {
                if arm.targetKey.hasPrefix("n:") { return "vp:nodes" }
                let tid = String(arm.targetKey.dropFirst(2))
                if let tIdx = model.policies.firstIndex(where: { $0.id == tid }) {
                    return "vp:p:\(model.layerOf[tIdx])"
                }
                return "vp:nodes"
            }()
            ev.wires.append(TopoBezierWire(
                id: "arm:\(arm.targetKey)",
                fromKey: "p:\(arm.parentPolicyId)",
                toKey: arm.targetKey,
                fromCol: "vp:p:\(model.layerOf[pIdx])",
                toCol: toCol,
                color: arm.isAdd ? ManisTheme.success : ManisTheme.danger,
                opacity: 0.96,
                width: 2.4,
                dashed: true,
                layer: 4
            ))
        }

        // Port dots
        for (idx, p) in model.policies.enumerated() {
            let col = "vp:p:\(model.layerOf[idx])"
            let hl = ev.highlightedPolicies.contains(p.id)
            let dimmed = hasFocus && !hl
            let color = ev.activeChainPolicies.contains(p.id) ? ManisTheme.success : (hl ? ManisTheme.accent : ManisTheme.inkMuted)
            if model.hasIncomingPolicy[idx] {
                ev.dots.append(TopoPortDot(id: "dl:\(p.id)", key: "p:\(p.id)", col: col, isLeft: true, color: color, filled: hl, emphasized: hl, dimmed: dimmed))
            }
            if !p.members.isEmpty {
                ev.dots.append(TopoPortDot(id: "dr:\(p.id)", key: "p:\(p.id)", col: col, isLeft: false, color: color, filled: hl, emphasized: hl, dimmed: dimmed))
            }
        }
        for node in model.visibleNodes {
            let hl = ev.activeChainNodes.contains(node.name) || ev.memberNodes.contains(node.name) || activeFocus == .node(node.name)
            let dimmed = hasFocus && !hl
            let color = ev.activeChainNodes.contains(node.name) ? ManisTheme.success : (hl ? ManisTheme.accent : ManisTheme.inkMuted)
            ev.dots.append(TopoPortDot(id: "dn:\(node.name)", key: "n:\(node.name)", col: "vp:nodes", isLeft: true, color: color, filled: hl, emphasized: hl, dimmed: dimmed))
        }

        return ev
    }

    private func resolveChain(policies: [TopoPolicyModel], startId: String) -> [(String, Bool)] {
        guard var curr = policies.first(where: { $0.id == startId }) else { return [] }
        var visited: Set<String> = [curr.id]
        var hops: [(String, Bool)] = []
        while let exit = curr.currentExit {
            if let next = policies.first(where: { $0.name == exit }) {
                hops.append((next.name, true))
                if !visited.insert(next.id).inserted { break }
                curr = next
            } else {
                hops.append((exit, false))
                break
            }
        }
        return hops
    }
}
