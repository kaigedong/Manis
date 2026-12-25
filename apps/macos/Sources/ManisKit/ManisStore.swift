import AppKit
import CManisFFI
import Combine
import Foundation
import SwiftUI

/// Observable application store bridging SwiftUI views to the Rust `ManisDesktopHandle` C-ABI.
/// Compatible with macOS 13.0+ (`ObservableObject` + `@Published`).
@MainActor
public final class ManisStore: ObservableObject {
    @Published public var selectedWorkspace: ManisWorkspace = .nodes
    @Published public var snapshot: ServiceWorkspaceSnapshot = .empty
    @Published public var connections: [ConnectionData] = []
    @Published public var traffic: TrafficData?
    @Published public var explainResult: ExplainData?
    @Published public var dnsResult: DnsQueryData?
    @Published public var auditResult: AuditRoutesData?
    @Published public var logs: [LogEntryData] = []
    @Published public var sparkline: [ThroughputSample] = []
    @Published public var downloadBps: UInt64 = 0
    @Published public var uploadBps: UInt64 = 0
    @Published public var toastMessage: String?
    @Published public var toastIsError: Bool = false
    @Published public var isBusy: Bool = false
    @Published public var appearance: ManisAppearanceMode = .system {
        didSet {
            UserDefaults.standard.set(appearance.rawValue, forKey: "manis.appearance")
        }
    }

    private var handle: OpaquePointer?
    private var telemetryTimer: Timer?
    private var activationTimer: Timer?
    private var prevDownloadTotal: UInt64 = 0
    private var prevUploadTotal: UInt64 = 0
    private var toastDismissTask: Task<Void, Never>?

    public var isSecondaryInstance: Bool = false
    public var startupError: String?

    public var zh: Bool {
        ManisFormat.isChinese(snapshot.language)
    }

    public var preferredColorScheme: ColorScheme? {
        switch appearance {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }

    public init(storeDir: String? = nil) {
        if let saved = UserDefaults.standard.string(forKey: "manis.appearance"),
           let parsed = ManisAppearanceMode(rawValue: saved) {
            self.appearance = parsed
        }

        var outError: UnsafeMutablePointer<CChar>?
        let opened: OpaquePointer?
        if let storeDir, !storeDir.isEmpty {
            opened = storeDir.withCString { manis_desktop_open($0, &outError) }
        } else {
            opened = manis_desktop_open(nil, &outError)
        }

        if let outError {
            let errText = String(cString: outError)
            manis_string_free(outError)
            if errText == "secondary_instance" {
                self.isSecondaryInstance = true
                return
            }
            self.startupError = errText
        }

        self.handle = opened
        refreshSnapshot()
        startTimers()
    }

    deinit {
        telemetryTimer?.invalidate()
        activationTimer?.invalidate()
        if let handle {
            manis_desktop_close(handle)
        }
    }

    public func shutdown() {
        telemetryTimer?.invalidate()
        telemetryTimer = nil
        activationTimer?.invalidate()
        activationTimer = nil
        if let handle {
            manis_desktop_close(handle)
            self.handle = nil
        }
    }

    // MARK: - Timers & Activation

    private func startTimers() {
        activationTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, let handle = self.handle else { return }
                if manis_desktop_take_activation(handle) {
                    NSApp.activate(ignoringOtherApps: true)
                    if let window = NSApp.windows.first(where: { $0.canBecomeKey }) {
                        window.makeKeyAndOrderFront(nil)
                    }
                }
            }
        }

        telemetryTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.pollLiveTick()
            }
        }
    }

    private func pollLiveTick() {
        guard handle != nil else { return }
        if snapshot.status.proxyMode == "off" {
            downloadBps = 0
            uploadBps = 0
            return
        }
        let _: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw(["command": "sync_live_runtime", "params": [:]])
        refreshSnapshot()

        let downTotal = snapshot.status.downloadTotalBytes
        let upTotal = snapshot.status.uploadTotalBytes
        let downDelta = prevDownloadTotal > 0 ? (downTotal >= prevDownloadTotal ? downTotal - prevDownloadTotal : 0) : 0
        let upDelta = prevUploadTotal > 0 ? (upTotal >= prevUploadTotal ? upTotal - prevUploadTotal : 0) : 0
        prevDownloadTotal = downTotal
        prevUploadTotal = upTotal

        downloadBps = downDelta / 2
        uploadBps = upDelta / 2
        if sparkline.count >= 30 {
            sparkline.removeFirst()
        }
        sparkline.append(ThroughputSample(downloadBps: downloadBps, uploadBps: uploadBps))

        if selectedWorkspace == .activity {
            refreshConnections()
        }
    }

    // MARK: - Generic FFI Dispatch

    private func dispatchRaw<T: Codable>(_ payload: [String: Any]) -> ControlEnvelope<T>? {
        guard let handle else { return nil }
        return Self.dispatchOnHandle(handle, payload: payload)
    }

    nonisolated private static func dispatchOnHandle<T: Codable>(
        _ handle: OpaquePointer,
        payload: [String: Any]
    ) -> ControlEnvelope<T>? {
        guard let data = try? JSONSerialization.data(withJSONObject: payload),
              let jsonStr = String(data: data, encoding: .utf8) else {
            return nil
        }
        guard let rawPtr = jsonStr.withCString({ manis_desktop_dispatch(handle, $0) }) else {
            return nil
        }
        defer { manis_string_free(rawPtr) }
        let responseText = String(cString: rawPtr)
        guard let responseData = responseText.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(ControlEnvelope<T>.self, from: responseData)
    }

    private func runAsyncDispatch<T: Codable>(
        _ payload: [String: Any],
        onComplete: @escaping @MainActor (ControlEnvelope<T>?) -> Void
    ) {
        guard let handle else { return }
        guard let data = try? JSONSerialization.data(withJSONObject: payload),
              let jsonStr = String(data: data, encoding: .utf8) else {
            return
        }
        let box = SendableOpaqueHandle(ptr: handle)
        isBusy = true
        DispatchQueue.global(qos: .userInitiated).async {
            let response: ControlEnvelope<T>? = jsonStr.withCString { cStr in
                guard let rawPtr = manis_desktop_dispatch(box.ptr, cStr) else { return nil }
                defer { manis_string_free(rawPtr) }
                let text = String(cString: rawPtr)
                guard let respData = text.data(using: .utf8) else { return nil }
                return try? JSONDecoder().decode(ControlEnvelope<T>.self, from: respData)
            }
            DispatchQueue.main.async { [weak self] in
                Task { @MainActor [weak self] in
                    self?.isBusy = false
                    onComplete(response)
                    self?.refreshSnapshot()
                }
            }
        }
    }

    private func showToast(_ message: String, isError: Bool = false) {
        toastDismissTask?.cancel()
        toastMessage = message
        toastIsError = isError
        toastDismissTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 2_000_000_000)
            guard !Task.isCancelled else { return }
            self?.toastMessage = nil
        }
    }

    // MARK: - Snapshot & Control Commands

    public func refreshSnapshot() {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw(["command": "get_snapshot"])
        if let snap = env?.data {
            self.snapshot = snap
        }
    }

    public func setProxyMode(_ mode: String) {
        guard let handle else { return }
        isBusy = true
        defer { isBusy = false }
        guard let rawPtr = mode.withCString({ manis_desktop_set_proxy_mode(handle, $0) }) else {
            showToast(ManisFormat.tr(zh, "代理模式切换失败", "Failed to switch proxy mode"), isError: true)
            return
        }
        defer { manis_string_free(rawPtr) }
        let text = String(cString: rawPtr)
        if let data = text.data(using: .utf8),
           let env = try? JSONDecoder().decode(ControlEnvelope<ProxyModeResultData>.self, from: data) {
            if env.ok, let res = env.data {
                if mode == "off" {
                    prevDownloadTotal = 0
                    prevUploadTotal = 0
                    downloadBps = 0
                    uploadBps = 0
                    sparkline.removeAll()
                }
                showToast(res.message)
            } else if let err = env.error {
                showToast(err.message, isError: true)
            }
        }
        refreshSnapshot()
    }

    public func setRoutingMode(_ mode: String) {
        let env: ControlEnvelope<[String: AnyCodable]>? = dispatchRaw([
            "command": "control",
            "params": [
                "method": "set_routing_mode",
                "params": ["mode": mode],
            ],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已切换路由模式: \(mode.uppercased())", "Routing mode: \(mode.uppercased())"))
        }
        refreshSnapshot()
    }

    public func selectPolicy(group: String, node: String) {
        let env: ControlEnvelope<[String: AnyCodable]>? = dispatchRaw([
            "command": "control",
            "params": [
                "method": "select_policy",
                "params": ["group": group, "node": node],
            ],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "\(group) -> \(node)", "\(group) -> \(node)"))
        }
        refreshSnapshot()
    }

    public func toggleRuleBlock(blockId: String, enabled: Bool) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "toggle_rule_block",
            "params": ["block_id": blockId, "enabled": enabled],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func reorderRulePipeline(_ order: [String]) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "reorder_rule_pipeline",
            "params": ["order": order],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func reorderPolicyGroups(_ order: [String]) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "reorder_policy_groups",
            "params": ["order": order],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func upsertManualRule(conditions: [ManualConditionDraft], target: String, enabled: Bool = true) {
        let encodedConditions = conditions.map { ["kind": $0.kind, "parameter": $0.parameter] }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "upsert_manual_rule",
            "params": [
                "conditions": encodedConditions,
                "target": target,
                "enabled": enabled,
            ],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已保存手动规则", "Manual rule saved"))
        }
        refreshSnapshot()
    }

    public func removeManualRule(index: Int) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "remove_manual_rule",
            "params": ["index": index],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func setFallbackPolicy(_ target: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "set_fallback_policy",
            "params": ["target": target],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "兜底策略已更新为 \(target)", "Fallback updated to \(target)"))
        }
        refreshSnapshot()
    }

    public func refreshRemoteRuleSources() {
        runAsyncDispatch(["command": "refresh_remote_rule_sources"]) { [weak self] (env: ControlEnvelope<RemoteRefreshSummaryData>?) in
            guard let self else { return }
            if let summary = env?.data {
                self.showToast(ManisFormat.tr(self.zh, "已刷新 \(summary.refreshed) 个远程规则源", "Refreshed \(summary.refreshed) remote rule sources"))
            } else if let err = env?.error {
                self.showToast(err.message, isError: true)
            }
        }
    }

    public func toggleManualRule(index: Int, enabled: Bool) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "toggle_manual_rule",
            "params": ["index": index, "enabled": enabled],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func upsertLocalRuleGroup(
        id: String?,
        name: String,
        targetPolicy: String,
        enabled: Bool = true,
        rawLines: String
    ) {
        let parsedRules = Self.parseLocalRuleLines(rawLines)
        var params: [String: Any] = [
            "name": name.trimmingCharacters(in: .whitespacesAndNewlines),
            "target_policy": targetPolicy,
            "enabled": enabled,
            "rules": parsedRules,
        ]
        if let id, !id.isEmpty {
            params["id"] = id
        }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "upsert_local_rule_group",
            "params": params,
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已保存本地规则组", "Local rule group saved"))
        }
        refreshSnapshot()
    }

    public func removeLocalRuleGroup(id: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "remove_local_rule_group",
            "params": ["id": id],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已删除本地规则组", "Local rule group removed"))
        }
        refreshSnapshot()
    }

    public func upsertRemoteRuleSource(
        id: String?,
        name: String,
        url: String,
        targetPolicy: String,
        enabled: Bool = true
    ) {
        var params: [String: Any] = [
            "name": name.trimmingCharacters(in: .whitespacesAndNewlines),
            "url": url.trimmingCharacters(in: .whitespacesAndNewlines),
            "target_policy": targetPolicy,
            "enabled": enabled,
        ]
        if let id, !id.isEmpty {
            params["id"] = id
        }
        runAsyncDispatch(["command": "upsert_remote_rule_source", "params": params]) { [weak self] (env: ControlEnvelope<ServiceWorkspaceSnapshot>?) in
            guard let self else { return }
            if let err = env?.error {
                self.showToast(err.message, isError: true)
            } else {
                self.showToast(ManisFormat.tr(self.zh, "远程规则源已保存", "Remote rule source saved"))
            }
        }
    }

    public func removeRemoteRuleSource(id: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "remove_remote_rule_source",
            "params": ["id": id],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已删除远程规则源", "Remote rule source removed"))
        }
        refreshSnapshot()
    }

    public func retargetRuleBlock(blockId: String, targetPolicy: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "retarget_rule_block",
            "params": ["block_id": blockId, "target_policy": targetPolicy],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func retargetManualRule(index: Int, targetPolicy: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "retarget_manual_rule",
            "params": ["index": index, "target_policy": targetPolicy],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已切换规则目标为 \(targetPolicy)", "Retargeted rule to \(targetPolicy)"))
        }
        refreshSnapshot()
    }

    public func editPolicyGroupMember(policyId: String, action: String, sourceId: String, nodeName: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "edit_policy_group_member",
            "params": [
                "policy_id": policyId,
                "action": action,
                "source_id": sourceId,
                "node_name": nodeName,
            ],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            let msg = action == "add"
                ? ManisFormat.tr(zh, "已添加成员：\(nodeName)", "Added member: \(nodeName)")
                : ManisFormat.tr(zh, "已移除成员：\(nodeName)", "Removed member: \(nodeName)")
            showToast(msg)
        }
        refreshSnapshot()
    }

    public func selectGlobalNode(sourceId: String, nodeName: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "select_global_node",
            "params": ["source_id": sourceId, "node_name": nodeName],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "全局出口：\(nodeName)", "Global exit: \(nodeName)"))
        }
        refreshSnapshot()
    }

    public func upsertPolicyGroup(
        id: String?,
        name: String,
        strategy: String,
        icon: String = "none",
        matcherKind: String,
        nameFilter: String? = nil,
        members: [PolicyMemberData] = []
    ) {
        var params: [String: Any] = [
            "name": name.trimmingCharacters(in: .whitespacesAndNewlines),
            "strategy": strategy,
            "icon": icon,
            "matcher_kind": matcherKind,
        ]
        if let id, !id.isEmpty {
            params["id"] = id
        }
        if let nameFilter, !nameFilter.trimmingCharacters(in: .whitespaces).isEmpty {
            params["name_filter"] = nameFilter.trimmingCharacters(in: .whitespaces)
        }
        if !members.isEmpty {
            params["members"] = members.map { ["sourceId": $0.sourceId, "nodeName": $0.nodeName] }
        }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "upsert_policy_group",
            "params": params,
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "策略组已保存", "Policy group saved"))
        }
        refreshSnapshot()
    }

    public func removePolicyGroup(id: String) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "remove_policy_group",
            "params": ["id": id],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "策略组已删除", "Policy group removed"))
        }
        refreshSnapshot()
    }

    public func testPolicyGroupLatency(groupName: String, candidates: [String]) {
        runAsyncDispatch([
            "command": "desktop_test_group_latency",
            "params": ["group_name": groupName, "candidates": candidates],
        ]) { [weak self] (env: ControlEnvelope<DesktopBenchmarkResultData>?) in
            guard let self else { return }
            if let data = env?.data {
                self.showToast(ManisFormat.tr(self.zh, "\(groupName) 测速完成（\(data.tested) 节点）", "\(groupName): tested \(data.tested) nodes"))
            } else if let err = env?.error {
                self.showToast(err.message, isError: true)
            }
        }
    }

    public func testSourceLatency(nodes: [SourceNodeData]) {
        let targets: [[String: Any]] = nodes.map { node in
            var item: [String: Any] = ["name": node.name]
            if let provider = node.runtimeProviderName, !provider.isEmpty {
                item["provider"] = provider
            }
            return item
        }
        runAsyncDispatch([
            "command": "desktop_test_source_latency",
            "params": ["targets": targets],
        ]) { [weak self] (env: ControlEnvelope<DesktopBenchmarkResultData>?) in
            guard let self else { return }
            if let data = env?.data {
                self.showToast(ManisFormat.tr(self.zh, "来源测速完成（\(data.tested) 节点）", "Source benchmark: \(data.tested) nodes"))
            } else if let err = env?.error {
                self.showToast(err.message, isError: true)
            }
        }
    }

    private static func parseLocalRuleLines(_ raw: String) -> [[String: Any]] {
        var out: [[String: Any]] = []
        for rawLine in raw.components(separatedBy: .newlines) {
            let line = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            if line.isEmpty || line.hasPrefix("#") || line.hasPrefix("//") { continue }
            if let comma = line.firstIndex(of: ",") {
                let rawKind = String(line[..<comma]).trimmingCharacters(in: .whitespaces).uppercased()
                let rest = String(line[line.index(after: comma)...]).trimmingCharacters(in: .whitespaces)
                let param = rest.components(separatedBy: ",").first?.trimmingCharacters(in: .whitespaces) ?? ""
                let kind: String?
                switch rawKind {
                case "DOMAIN", "HOST": kind = "host"
                case "DOMAIN-SUFFIX", "HOST-SUFFIX": kind = "host-suffix"
                case "DOMAIN-KEYWORD", "HOST-KEYWORD": kind = "host-keyword"
                case "DOMAIN-WILDCARD", "HOST-WILDCARD": kind = "host-wildcard"
                case "IP-CIDR": kind = "ip-cidr"
                case "IP6-CIDR": kind = "ip6-cidr"
                case "GEOIP": kind = "geoip"
                case "IP-ASN": kind = "ip-asn"
                case "DST-PORT": kind = "dst-port"
                case "PROCESS-NAME": kind = "process-name"
                default: kind = nil
                }
                if let kind, !param.isEmpty {
                    out.append(["conditions": [["kind": kind, "parameter": param]], "enabled": true])
                }
            } else {
                let suffix = line.hasPrefix("+.") ? String(line.dropFirst(2)) : line
                out.append(["conditions": [["kind": "host-suffix", "parameter": suffix]], "enabled": true])
            }
        }
        return out
    }

    // MARK: - Activity & Diagnostics

    public func refreshConnections(host: String = "", process: String = "") {
        var filter: [String: Any] = ["limit": 120]
        if !host.trimmingCharacters(in: .whitespaces).isEmpty {
            filter["host"] = host.trimmingCharacters(in: .whitespaces)
        }
        if !process.trimmingCharacters(in: .whitespaces).isEmpty {
            filter["process"] = process.trimmingCharacters(in: .whitespaces)
        }
        let env: ControlEnvelope<ConnectionsData>? = dispatchRaw([
            "command": "control",
            "params": ["method": "connections", "params": filter],
        ])
        if let data = env?.data {
            connections = data.connections
        }
    }

    public func refreshTraffic(range: String = "24h", groupBy: String = "node", includeDirect: Bool = true) {
        let env: ControlEnvelope<TrafficData>? = dispatchRaw([
            "command": "control",
            "params": [
                "method": "traffic",
                "params": [
                    "range": range,
                    "group_by": groupBy,
                    "include_direct": includeDirect,
                ],
            ],
        ])
        if let data = env?.data {
            traffic = data
        }
    }

    public func runExplain(target: String, process: String = "") {
        let trimmedTarget = target.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedTarget.isEmpty else { return }
        var params: [String: Any] = ["target": trimmedTarget]
        let trimmedProcess = process.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedProcess.isEmpty {
            params["process"] = trimmedProcess
        }
        let env: ControlEnvelope<ExplainData>? = dispatchRaw([
            "command": "control",
            "params": ["method": "explain", "params": params],
        ])
        if let data = env?.data {
            explainResult = data
        } else if let err = env?.error {
            showToast(err.message, isError: true)
        }
    }

    public func runDnsQuery(host: String, recordType: String = "A") {
        let trimmed = host.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let env: ControlEnvelope<DnsQueryData>? = dispatchRaw([
            "command": "control",
            "params": [
                "method": "dns_query",
                "params": ["host": trimmed, "record_type": recordType],
            ],
        ])
        if let data = env?.data {
            dnsResult = data
        } else if let err = env?.error {
            showToast(err.message, isError: true)
        }
    }

    public func runAudit(process: String = "", domain: String = "") {
        var params: [String: Any] = [:]
        if !process.trimmingCharacters(in: .whitespaces).isEmpty {
            params["process"] = process.trimmingCharacters(in: .whitespaces)
        }
        if !domain.trimmingCharacters(in: .whitespaces).isEmpty {
            params["domain"] = domain.trimmingCharacters(in: .whitespaces)
        }
        let env: ControlEnvelope<AuditRoutesData>? = dispatchRaw([
            "command": "control",
            "params": ["method": "audit_routes", "params": params],
        ])
        if let data = env?.data {
            auditResult = data
        }
    }

    public func refreshLogs(level: String = "", host: String = "") {
        var params: [String: Any] = ["limit": 120]
        if !level.isEmpty && level != "all" {
            params["level"] = level
        }
        if !host.trimmingCharacters(in: .whitespaces).isEmpty {
            params["host"] = host.trimmingCharacters(in: .whitespaces)
        }
        let env: ControlEnvelope<LogsData>? = dispatchRaw([
            "command": "control",
            "params": ["method": "logs", "params": params],
        ])
        if let data = env?.data {
            logs = data.entries
        }
    }

    // MARK: - Settings & Portable Config v2

    public func setLanguage(_ preference: String) {
        let _: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "set_language",
            "params": ["preference": preference],
        ])
        refreshSnapshot()
    }

    public func upsertSubscription(
        id: String? = nil,
        name: String,
        url: String,
        enabled: Bool = true,
        proxyDnsMode: String? = nil,
        proxyDnsUrls: [String] = []
    ) {
        var params: [String: Any] = [
            "name": name.trimmingCharacters(in: .whitespacesAndNewlines),
            "url": url.trimmingCharacters(in: .whitespacesAndNewlines),
            "enabled": enabled,
        ]
        if let id, !id.isEmpty {
            params["id"] = id
        }
        if let proxyDnsMode, !proxyDnsMode.isEmpty {
            params["proxy_dns_mode"] = proxyDnsMode
        }
        if !proxyDnsUrls.isEmpty {
            params["proxy_dns_urls"] = proxyDnsUrls
        }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "upsert_subscription",
            "params": params,
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, id == nil ? "已添加订阅源" : "订阅与节点 DoH 已更新", id == nil ? "Subscription added" : "Subscription updated"))
        }
        refreshSnapshot()
    }

    public func toggleSubscription(id: String, enabled: Bool) {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "toggle_subscription",
            "params": ["id": id, "enabled": enabled],
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func refreshSubscription(id: String) {
        runAsyncDispatch([
            "command": "refresh_subscription",
            "params": ["id": id],
        ]) { [weak self] (env: ControlEnvelope<ServiceWorkspaceSnapshot>?) in
            guard let self else { return }
            if let err = env?.error {
                self.showToast(err.message, isError: true)
            } else {
                self.showToast(ManisFormat.tr(self.zh, "订阅节点已刷新", "Subscription refreshed"))
            }
        }
    }

    public func removeSubscription(id: String) {
        let _: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "remove_subscription",
            "params": ["id": id],
        ])
        refreshSnapshot()
    }

    public func upsertSingleNode(id: String? = nil, name: String, link: String, enabled: Bool = true) {
        var params: [String: Any] = [
            "name": name.trimmingCharacters(in: .whitespacesAndNewlines),
            "link": link.trimmingCharacters(in: .whitespacesAndNewlines),
            "enabled": enabled,
        ]
        if let id, !id.isEmpty {
            params["id"] = id
        }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "upsert_single_node",
            "params": params,
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "单节点已保存", "Single node saved"))
        }
        refreshSnapshot()
    }

    public func toggleSingleNode(id: String, enabled: Bool) {
        let _: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "toggle_single_node",
            "params": ["id": id, "enabled": enabled],
        ])
        refreshSnapshot()
    }

    public func removeSingleNode(id: String) {
        let _: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "remove_single_node",
            "params": ["id": id],
        ])
        refreshSnapshot()
    }

    public func setStartupPreferences(launchAtLogin: Bool? = nil, autoConnect: Bool? = nil) {
        var params: [String: Any] = [:]
        if let launchAtLogin { params["launch_at_login"] = launchAtLogin }
        if let autoConnect { params["auto_connect"] = autoConnect }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "set_startup_preferences",
            "params": params,
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        }
        refreshSnapshot()
    }

    public func setTailscale(
        enabled: Bool,
        hostname: String,
        authKey: String?,
        controlUrl: String?,
        exitNode: String?,
        subnetCidrs: [String] = []
    ) {
        var params: [String: Any] = [
            "enabled": enabled,
            "hostname": hostname,
            "subnet_cidrs": subnetCidrs,
        ]
        if let authKey, !authKey.isEmpty {
            params["auth_key"] = authKey
        }
        if let controlUrl, !controlUrl.isEmpty {
            params["control_url"] = controlUrl
        }
        if let exitNode, !exitNode.isEmpty {
            params["exit_node"] = exitNode
        }
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "set_tailscale",
            "params": params,
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "Tailscale 本机状态已保存", "Tailscale device state saved"))
        }
        refreshSnapshot()
    }

    public func resetTailscaleState() {
        let env: ControlEnvelope<[String: AnyCodable]>? = dispatchRaw([
            "command": "desktop_reset_tailscale_state",
        ])
        if let err = env?.error {
            showToast(err.message, isError: true)
        } else {
            showToast(ManisFormat.tr(zh, "已重置 Tailscale 设备状态", "Tailscale device state reset"))
        }
    }

    public func checkCoreUpdate() {
        runAsyncDispatch(["command": "desktop_check_core_update"]) { [weak self] (env: ControlEnvelope<DesktopCoreUpdateData>?) in
            guard let self else { return }
            if let data = env?.data {
                self.showToast(data.message)
            } else if let err = env?.error {
                self.showToast(err.message, isError: true)
            }
        }
    }

    public func exportPortableConfig() -> String {
        let env: ControlEnvelope<PortableConfigExportData>? = dispatchRaw(["command": "export_portable_config"])
        return env?.data?.content ?? ""
    }

    public func validatePortableConfig(_ content: String) -> Result<ValidateConfigData, ManisStoreError> {
        let env: ControlEnvelope<ValidateConfigData>? = dispatchRaw([
            "command": "control",
            "params": [
                "method": "validate_config",
                "params": ["content": content],
            ],
        ])
        if let data = env?.data {
            return .success(data)
        }
        return .failure(ManisStoreError(env?.error?.message ?? "Validation failed"))
    }

    public func importPortableConfig(_ content: String) -> Result<Void, ManisStoreError> {
        let env: ControlEnvelope<ServiceWorkspaceSnapshot>? = dispatchRaw([
            "command": "import_portable_config",
            "params": ["content": content],
        ])
        if env?.ok == true {
            refreshSnapshot()
            showToast(ManisFormat.tr(zh, "便携配置已应用", "Portable config applied"))
            return .success(())
        }
        let message = env?.error?.message ?? "Import failed"
        showToast(message, isError: true)
        return .failure(ManisStoreError(message))
    }
}

/// Typed string error wrapper conforming to Swift `Error` for `Result` returns in `ManisStore`.
public struct ManisStoreError: Error, LocalizedError, Equatable, Sendable {
    public let message: String

    public init(_ message: String) {
        self.message = message
    }

    public var errorDescription: String? { message }
}

/// Sendable wrapper for the thread-safe Rust `ManisDesktopHandle` pointer during off-main dispatches.
private struct SendableOpaqueHandle: @unchecked Sendable {
    let ptr: OpaquePointer
}

/// Lightweight untyped Codable placeholder for heterogeneous JSON response objects.
private struct AnyCodable: Codable {
    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() { return }
        if (try? container.decode(Bool.self)) != nil { return }
        if (try? container.decode(Int.self)) != nil { return }
        if (try? container.decode(Double.self)) != nil { return }
        if (try? container.decode(String.self)) != nil { return }
        if (try? container.decode([AnyCodable].self)) != nil { return }
        if (try? container.decode([String: AnyCodable].self)) != nil { return }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encodeNil()
    }
}
