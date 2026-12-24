import Foundation

/// Five aligned top-level workspaces shared across Android, Linux, and macOS.
public enum ManisWorkspace: String, CaseIterable, Identifiable {
    case nodes
    case rules
    case activity
    case diagnostics
    case settings

    public var id: String { rawValue }

    public var sfSymbol: String {
        switch self {
        case .nodes: return "network"
        case .rules: return "arrow.triangle.branch"
        case .activity: return "waveform.path.ecg"
        case .diagnostics: return "stethoscope"
        case .settings: return "slider.horizontal.3"
        }
    }

    public func title(zh: Bool) -> String {
        switch self {
        case .nodes: return ManisFormat.tr(zh, "节点与策略", "Nodes")
        case .rules: return ManisFormat.tr(zh, "路由规则", "Rules")
        case .activity: return ManisFormat.tr(zh, "实时活动", "Activity")
        case .diagnostics: return ManisFormat.tr(zh, "诊断中心", "Diagnostics")
        case .settings: return ManisFormat.tr(zh, "设置", "Settings")
        }
    }
}

public enum ManisAppearanceMode: String, CaseIterable, Identifiable {
    case system
    case light
    case dark

    public var id: String { rawValue }

    public func title(zh: Bool) -> String {
        switch self {
        case .system: return ManisFormat.tr(zh, "跟随系统", "System")
        case .light: return ManisFormat.tr(zh, "浅色", "Light")
        case .dark: return ManisFormat.tr(zh, "深色", "Dark")
        }
    }
}

public struct ThroughputSample: Identifiable, Equatable {
    public let id = UUID()
    public let downloadBps: UInt64
    public let uploadBps: UInt64

    public init(downloadBps: UInt64, uploadBps: UInt64) {
        self.downloadBps = downloadBps
        self.uploadBps = uploadBps
    }
}

// MARK: - Wire Envelopes

public struct ControlErrorData: Codable, Equatable {
    public let code: String
    public let message: String
}

public struct ControlEnvelope<T: Codable>: Codable {
    public let protocolVersion: UInt32?
    public let ok: Bool
    public let source: String?
    public let data: T?
    public let error: ControlErrorData?

    enum CodingKeys: String, CodingKey {
        case protocolVersion = "protocol_version"
        case ok, source, data, error
    }
}

public struct ProxyModeResultData: Codable {
    public let proxyMode: String
    public let message: String

    enum CodingKeys: String, CodingKey {
        case proxyMode = "proxy_mode"
        case message
    }
}

public struct StartupPreferencesData: Codable, Equatable {
    public let launchAtLogin: Bool
    public let autoConnect: Bool
    public let autostartSupported: Bool

    public init(launchAtLogin: Bool = false, autoConnect: Bool = false, autostartSupported: Bool = false) {
        self.launchAtLogin = launchAtLogin
        self.autoConnect = autoConnect
        self.autostartSupported = autostartSupported
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.launchAtLogin = try c.decodeIfPresent(Bool.self, forKey: .launchAtLogin) ?? false
        self.autoConnect = try c.decodeIfPresent(Bool.self, forKey: .autoConnect) ?? false
        self.autostartSupported = try c.decodeIfPresent(Bool.self, forKey: .autostartSupported) ?? false
    }

    public static let empty = StartupPreferencesData()
}

public struct PolicyMemberData: Codable, Equatable, Hashable {
    public let sourceId: String
    public let nodeName: String

    public init(sourceId: String, nodeName: String) {
        self.sourceId = sourceId
        self.nodeName = nodeName
    }
}

public struct ManagedPolicySummaryData: Codable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let strategy: String
    public let icon: String
    public let matcherKind: String
    public let nameFilter: String?
    public let members: [PolicyMemberData]

    public init(
        id: String,
        name: String,
        strategy: String,
        icon: String = "none",
        matcherKind: String = "all",
        nameFilter: String? = nil,
        members: [PolicyMemberData] = []
    ) {
        self.id = id
        self.name = name
        self.strategy = strategy
        self.icon = icon
        self.matcherKind = matcherKind
        self.nameFilter = nameFilter
        self.members = members
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.name = try c.decode(String.self, forKey: .name)
        self.strategy = try c.decodeIfPresent(String.self, forKey: .strategy) ?? "manual"
        self.icon = try c.decodeIfPresent(String.self, forKey: .icon) ?? "none"
        self.matcherKind = try c.decodeIfPresent(String.self, forKey: .matcherKind) ?? "all"
        self.nameFilter = try c.decodeIfPresent(String.self, forKey: .nameFilter)
        self.members = try c.decodeIfPresent([PolicyMemberData].self, forKey: .members) ?? []
    }
}

public struct SourceNodeData: Codable, Equatable, Identifiable {
    public var id: String { "\(sourceId):\(name)" }
    public let name: String
    public let sourceId: String
    public let runtimeProviderName: String?
    public let region: String
    public let protocolName: String
    public let latencyMs: UInt64?
    public let latencyMeasuredAtUnixSecs: UInt64?
    public let exitIp: String?
    public let alive: Bool?
    public let selectedGlobal: Bool

    enum CodingKeys: String, CodingKey {
        case name, sourceId, runtimeProviderName, region, latencyMs, latencyMeasuredAtUnixSecs, exitIp, alive, selectedGlobal
        case protocolName = "protocol"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.name = try c.decode(String.self, forKey: .name)
        self.sourceId = try c.decodeIfPresent(String.self, forKey: .sourceId) ?? ""
        self.runtimeProviderName = try c.decodeIfPresent(String.self, forKey: .runtimeProviderName)
        self.region = try c.decodeIfPresent(String.self, forKey: .region) ?? "--"
        self.protocolName = try c.decodeIfPresent(String.self, forKey: .protocolName) ?? "Proxy"
        self.latencyMs = try c.decodeIfPresent(UInt64.self, forKey: .latencyMs)
        self.latencyMeasuredAtUnixSecs = try c.decodeIfPresent(UInt64.self, forKey: .latencyMeasuredAtUnixSecs)
        self.exitIp = try c.decodeIfPresent(String.self, forKey: .exitIp)
        self.alive = try c.decodeIfPresent(Bool.self, forKey: .alive)
        self.selectedGlobal = try c.decodeIfPresent(Bool.self, forKey: .selectedGlobal) ?? false
    }
}

public struct NodeSourceGroupData: Codable, Equatable, Identifiable {
    public let id: String
    public let subscriptionId: String?
    public let runtimeProviderName: String?
    public let name: String
    public let vehicle: String
    public let detail: String
    public let lastUpdatedUnixSecs: UInt64
    public let collapsed: Bool
    public let nodes: [SourceNodeData]

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.subscriptionId = try c.decodeIfPresent(String.self, forKey: .subscriptionId)
        self.runtimeProviderName = try c.decodeIfPresent(String.self, forKey: .runtimeProviderName)
        self.name = try c.decode(String.self, forKey: .name)
        self.vehicle = try c.decodeIfPresent(String.self, forKey: .vehicle) ?? "HTTPS"
        self.detail = try c.decodeIfPresent(String.self, forKey: .detail) ?? "pending"
        self.lastUpdatedUnixSecs = try c.decodeIfPresent(UInt64.self, forKey: .lastUpdatedUnixSecs) ?? 0
        self.collapsed = try c.decodeIfPresent(Bool.self, forKey: .collapsed) ?? false
        self.nodes = try c.decodeIfPresent([SourceNodeData].self, forKey: .nodes) ?? []
    }
}

public struct SubscriptionDnsInfoData: Codable, Equatable, Identifiable {
    public let id: String
    public let custom: Bool
    public let urls: [String]

    public init(id: String, custom: Bool = false, urls: [String] = []) {
        self.id = id
        self.custom = custom
        self.urls = urls
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.custom = try c.decodeIfPresent(Bool.self, forKey: .custom) ?? false
        self.urls = try c.decodeIfPresent([String].self, forKey: .urls) ?? []
    }
}

public struct DesktopBenchmarkResultData: Codable, Equatable {
    public let tested: Int
}

public struct DesktopCoreUpdateData: Codable, Equatable {
    public let upToDate: Bool
    public let version: String
    public let message: String

    enum CodingKeys: String, CodingKey {
        case version, message
        case upToDate = "up_to_date"
    }
}

public struct ServiceWorkspaceSnapshot: Codable, Equatable {
    public let revision: UInt64
    public let language: String
    public let startup: StartupPreferencesData
    public let status: StatusData
    public let policies: PoliciesData
    public let rules: RulesData
    public let config: ConfigSummaryData
    public let nodeSources: [NodeSourceGroupData]
    public let managedPolicies: [ManagedPolicySummaryData]
    public let subscriptionDns: [SubscriptionDnsInfoData]
    public let collapsedGroups: [String]

    public init(
        revision: UInt64,
        language: String,
        startup: StartupPreferencesData = .empty,
        status: StatusData,
        policies: PoliciesData,
        rules: RulesData,
        config: ConfigSummaryData,
        nodeSources: [NodeSourceGroupData] = [],
        managedPolicies: [ManagedPolicySummaryData] = [],
        subscriptionDns: [SubscriptionDnsInfoData] = [],
        collapsedGroups: [String] = []
    ) {
        self.revision = revision
        self.language = language
        self.startup = startup
        self.status = status
        self.policies = policies
        self.rules = rules
        self.config = config
        self.nodeSources = nodeSources
        self.managedPolicies = managedPolicies
        self.subscriptionDns = subscriptionDns
        self.collapsedGroups = collapsedGroups
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.revision = try c.decodeIfPresent(UInt64.self, forKey: .revision) ?? 0
        self.language = try c.decodeIfPresent(String.self, forKey: .language) ?? "system"
        self.startup = try c.decodeIfPresent(StartupPreferencesData.self, forKey: .startup) ?? .empty
        self.status = try c.decodeIfPresent(StatusData.self, forKey: .status) ?? .empty
        self.policies = try c.decodeIfPresent(PoliciesData.self, forKey: .policies) ?? .empty
        self.rules = try c.decodeIfPresent(RulesData.self, forKey: .rules) ?? .empty
        self.config = try c.decodeIfPresent(ConfigSummaryData.self, forKey: .config) ?? .empty
        self.nodeSources = try c.decodeIfPresent([NodeSourceGroupData].self, forKey: .nodeSources) ?? []
        self.managedPolicies = try c.decodeIfPresent([ManagedPolicySummaryData].self, forKey: .managedPolicies) ?? []
        self.subscriptionDns = try c.decodeIfPresent([SubscriptionDnsInfoData].self, forKey: .subscriptionDns) ?? []
        self.collapsedGroups = try c.decodeIfPresent([String].self, forKey: .collapsedGroups) ?? []
    }

    public static let empty = ServiceWorkspaceSnapshot(
        revision: 0,
        language: "system",
        startup: .empty,
        status: .empty,
        policies: .empty,
        rules: .empty,
        config: .empty,
        nodeSources: [],
        managedPolicies: [],
        subscriptionDns: [],
        collapsedGroups: []
    )
}

public struct StatusData: Codable, Equatable {
    public let appVersion: String
    public let coreVersion: String?
    public let controllerState: String
    public let proxyMode: String
    public let routingMode: String
    public let activeConnections: Int
    public let uploadTotalBytes: UInt64
    public let downloadTotalBytes: UInt64
    public let uiMemoryBytes: UInt64?
    public let kernelMemoryBytes: UInt64?
    public let policyGroupCount: Int
    public let customDohEnabledCount: Int
    public let customDohTotalCount: Int

    enum CodingKeys: String, CodingKey {
        case appVersion = "app_version"
        case coreVersion = "core_version"
        case controllerState = "controller_state"
        case proxyMode = "proxy_mode"
        case routingMode = "routing_mode"
        case activeConnections = "active_connections"
        case uploadTotalBytes = "upload_total_bytes"
        case downloadTotalBytes = "download_total_bytes"
        case uiMemoryBytes = "ui_memory_bytes"
        case kernelMemoryBytes = "kernel_memory_bytes"
        case policyGroupCount = "policy_group_count"
        case customDohEnabledCount = "custom_doh_enabled_count"
        case customDohTotalCount = "custom_doh_total_count"
    }

    public static let empty = StatusData(
        appVersion: "3.0.0",
        coreVersion: nil,
        controllerState: "stopped",
        proxyMode: "off",
        routingMode: "rule",
        activeConnections: 0,
        uploadTotalBytes: 0,
        downloadTotalBytes: 0,
        uiMemoryBytes: nil,
        kernelMemoryBytes: nil,
        policyGroupCount: 0,
        customDohEnabledCount: 0,
        customDohTotalCount: 0
    )
}

public struct PoliciesData: Codable, Equatable {
    public let routingMode: String
    public let globalTarget: String?
    public let groups: [PolicyGroupData]

    enum CodingKeys: String, CodingKey {
        case routingMode = "routing_mode"
        case globalTarget = "global_target"
        case groups
    }

    public static let empty = PoliciesData(routingMode: "rule", globalTarget: nil, groups: [])
}

public struct PolicyGroupData: Codable, Equatable, Identifiable {
    public var id: String { name }
    public let name: String
    public let strategy: String
    public let allowsManualSelection: Bool
    public let current: String?
    public let savedTarget: String?
    public let latencyMs: UInt64?
    public let latencyMeasuredAtUnixSecs: UInt64?
    public let exitIp: String?
    public let candidates: [PolicyCandidateData]

    enum CodingKeys: String, CodingKey {
        case name, strategy, current, candidates
        case allowsManualSelection = "allows_manual_selection"
        case savedTarget = "saved_target"
        case latencyMs = "latency_ms"
        case latencyMeasuredAtUnixSecs = "latency_measured_at_unix_secs"
        case exitIp = "exit_ip"
    }
}

public struct PolicyCandidateData: Codable, Equatable, Identifiable {
    public var id: String { name }
    public let name: String
    public let kind: String
    public let latencyMs: UInt64?
    public let latencyMeasuredAtUnixSecs: UInt64?
    public let exitIp: String?
    public let protocolName: String?
    public let alive: Bool?

    enum CodingKeys: String, CodingKey {
        case name, kind, alive
        case latencyMs = "latency_ms"
        case latencyMeasuredAtUnixSecs = "latency_measured_at_unix_secs"
        case exitIp = "exit_ip"
        case protocolName = "protocol"
    }
}

public struct RulesData: Codable, Equatable {
    public let routingMode: String
    public let groupOrder: [String]
    public let manualRules: [ManualRuleData]
    public let localGroups: [LocalRuleGroupData]
    public let remoteSources: [RemoteRuleSourceData]
    public let finalTarget: String

    enum CodingKeys: String, CodingKey {
        case routingMode = "routing_mode"
        case groupOrder = "group_order"
        case manualRules = "manual_rules"
        case localGroups = "local_groups"
        case remoteSources = "remote_sources"
        case finalTarget = "final_target"
    }

    public static let empty = RulesData(
        routingMode: "rule",
        groupOrder: [],
        manualRules: [],
        localGroups: [],
        remoteSources: [],
        finalTarget: "DIRECT"
    )
}

public struct ManualRuleData: Codable, Equatable, Identifiable {
    public var id: Int { index }
    public let index: Int
    public let enabled: Bool
    public let isFinal: Bool
    public let matchExpression: String
    public let targetPolicy: String

    enum CodingKeys: String, CodingKey {
        case index, enabled
        case isFinal = "is_final"
        case matchExpression = "match_expression"
        case targetPolicy = "target_policy"
    }
}

public struct LocalRuleGroupData: Codable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let enabled: Bool
    public let targetPolicy: String
    public let ruleCount: Int
    public let rules: [ManualRuleData]

    enum CodingKeys: String, CodingKey {
        case id, name, enabled, rules
        case targetPolicy = "target_policy"
        case ruleCount = "rule_count"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.name = try c.decode(String.self, forKey: .name)
        self.enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        self.targetPolicy = try c.decodeIfPresent(String.self, forKey: .targetPolicy) ?? "DIRECT"
        self.rules = try c.decodeIfPresent([ManualRuleData].self, forKey: .rules) ?? []
        self.ruleCount = try c.decodeIfPresent(Int.self, forKey: .ruleCount) ?? self.rules.count
    }
}

public struct RemoteRuleSourceData: Codable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let enabled: Bool
    public let targetPolicy: String
    public let ruleCount: Int
    public let previewRules: [String]

    enum CodingKeys: String, CodingKey {
        case id, name, enabled
        case targetPolicy = "target_policy"
        case ruleCount = "rule_count"
        case previewRules = "preview_rules"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.name = try c.decode(String.self, forKey: .name)
        self.enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        self.targetPolicy = try c.decodeIfPresent(String.self, forKey: .targetPolicy) ?? "DIRECT"
        self.ruleCount = try c.decodeIfPresent(Int.self, forKey: .ruleCount) ?? 0
        self.previewRules = try c.decodeIfPresent([String].self, forKey: .previewRules) ?? []
    }
}

public struct ConfigSummaryData: Codable, Equatable {
    public let redacted: Bool
    public let routingMode: String
    public let subscriptions: [RedactedSubscriptionData]
    public let singleNodes: [RedactedSingleNodeData]
    public let customProxyDns: [ProxyDnsEntryData]
    public let tailscale: RedactedTailscaleData?
    public let policyGroups: [String]
    public let manualRuleCount: Int
    public let localRuleGroupCount: Int
    public let remoteRuleSourceCount: Int

    enum CodingKeys: String, CodingKey {
        case redacted, subscriptions, tailscale
        case routingMode = "routing_mode"
        case singleNodes = "single_nodes"
        case customProxyDns = "custom_proxy_dns"
        case policyGroups = "policy_groups"
        case manualRuleCount = "manual_rule_count"
        case localRuleGroupCount = "local_rule_group_count"
        case remoteRuleSourceCount = "remote_rule_source_count"
    }

    public static let empty = ConfigSummaryData(
        redacted: true,
        routingMode: "rule",
        subscriptions: [],
        singleNodes: [],
        customProxyDns: [],
        tailscale: nil,
        policyGroups: [],
        manualRuleCount: 0,
        localRuleGroupCount: 0,
        remoteRuleSourceCount: 0
    )
}

public struct RedactedSubscriptionData: Codable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let enabled: Bool
    public let urlHost: String?
    public let proxyDnsCount: Int
    public let customProxyDns: Bool
    public let proxyDnsHosts: [String]

    enum CodingKeys: String, CodingKey {
        case id, name, enabled
        case urlHost = "url_host"
        case proxyDnsCount = "proxy_dns_count"
        case customProxyDns = "custom_proxy_dns"
        case proxyDnsHosts = "proxy_dns_hosts"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.name = try c.decode(String.self, forKey: .name)
        self.enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        self.urlHost = try c.decodeIfPresent(String.self, forKey: .urlHost)
        self.proxyDnsCount = try c.decodeIfPresent(Int.self, forKey: .proxyDnsCount) ?? 0
        self.customProxyDns = try c.decodeIfPresent(Bool.self, forKey: .customProxyDns) ?? false
        self.proxyDnsHosts = try c.decodeIfPresent([String].self, forKey: .proxyDnsHosts) ?? []
    }
}

public struct RedactedSingleNodeData: Codable, Equatable, Identifiable {
    public let id: String
    public let name: String
    public let enabled: Bool

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.name = try c.decode(String.self, forKey: .name)
        self.enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
    }
}

public struct ProxyDnsEntryData: Codable, Equatable, Identifiable {
    public var id: String { url }
    public let url: String
    public let enabled: Bool
}

public struct RedactedTailscaleData: Codable, Equatable {
    public let enabled: Bool
    public let hostname: String
    public let hasAuthKey: Bool
    public let controlUrl: String?
    public let subnetCidrs: [String]
    public let exitNode: String?

    enum CodingKeys: String, CodingKey {
        case enabled, hostname
        case hasAuthKey = "has_auth_key"
        case controlUrl = "control_url"
        case subnetCidrs = "subnet_cidrs"
        case exitNode = "exit_node"
    }
}

public struct ConnectionsData: Codable, Equatable {
    public let totalActive: Int
    public let returned: Int
    public let connections: [ConnectionData]

    enum CodingKeys: String, CodingKey {
        case totalActive = "total_active"
        case returned, connections
    }
}

public struct ConnectionData: Codable, Equatable, Identifiable {
    public var id: String { "\(target)-\(process ?? "")-\(downloadBytes)-\(uploadBytes)" }
    public let target: String
    public let host: String?
    public let destinationIp: String?
    public let destinationPort: String?
    public let network: String?
    public let process: String?
    public let processPath: String?
    public let rule: String?
    public let rulePayload: String?
    public let chains: [String]
    public let exit: String?
    public let uploadBytes: UInt64
    public let downloadBytes: UInt64

    enum CodingKeys: String, CodingKey {
        case target, host, network, process, rule, chains, exit
        case destinationIp = "destination_ip"
        case destinationPort = "destination_port"
        case processPath = "process_path"
        case rulePayload = "rule_payload"
        case uploadBytes = "upload_bytes"
        case downloadBytes = "download_bytes"
    }
}

public struct TrafficData: Codable, Equatable {
    public let range: String
    public let groupBy: String
    public let totals: TrafficTotalsData
    public let rankings: [TrafficRankingRowData]
    public let series: [TrafficSeriesPointData]?

    enum CodingKeys: String, CodingKey {
        case range, totals, rankings, series
        case groupBy = "group_by"
    }
}

public struct TrafficTotalsData: Codable, Equatable {
    public let totalBytes: UInt64
    public let downloadBytes: UInt64
    public let uploadBytes: UInt64
    public let proxyBytes: UInt64
    public let directBytes: UInt64
    public let connections: UInt64

    enum CodingKeys: String, CodingKey {
        case connections
        case totalBytes = "total_bytes"
        case downloadBytes = "download_bytes"
        case uploadBytes = "upload_bytes"
        case proxyBytes = "proxy_bytes"
        case directBytes = "direct_bytes"
    }
}

public struct TrafficRankingRowData: Codable, Equatable, Identifiable {
    public var id: String { key }
    public let key: String
    public let totalBytes: UInt64
    public let downloadBytes: UInt64
    public let uploadBytes: UInt64
    public let connections: UInt64
    public let shareBps: UInt16

    enum CodingKeys: String, CodingKey {
        case key, connections
        case totalBytes = "total_bytes"
        case downloadBytes = "download_bytes"
        case uploadBytes = "upload_bytes"
        case shareBps = "share_bps"
    }
}

public struct TrafficSeriesPointData: Codable, Equatable, Identifiable {
    public var id: Int64 { slotKey }
    public let slotKey: Int64
    public let label: String
    public let totalBytes: UInt64
    public let proxyBytes: UInt64
    public let directBytes: UInt64

    enum CodingKeys: String, CodingKey {
        case label
        case slotKey = "slot_key"
        case totalBytes = "total_bytes"
        case proxyBytes = "proxy_bytes"
        case directBytes = "direct_bytes"
    }
}

public struct ExplainData: Codable, Equatable {
    public let target: String
    public let process: String?
    public let routingMode: String
    public let matchedSource: String
    public let matchedRule: String
    public let targetPolicy: String
    public let policyChain: [String]
    public let resolvedExit: String?
    public let resolvedIps: [String]?
    public let note: String?
    public let matchingLiveConnections: [ConnectionData]
    public let matchingRecentLogs: [LogEntryData]?

    enum CodingKeys: String, CodingKey {
        case target, process, note
        case routingMode = "routing_mode"
        case matchedSource = "matched_source"
        case matchedRule = "matched_rule"
        case targetPolicy = "target_policy"
        case policyChain = "policy_chain"
        case resolvedExit = "resolved_exit"
        case resolvedIps = "resolved_ips"
        case matchingLiveConnections = "matching_live_connections"
        case matchingRecentLogs = "matching_recent_logs"
    }
}

public struct DnsQueryData: Codable, Equatable {
    public let host: String
    public let recordType: String
    public let status: UInt16
    public let ips: [String]
    public let containsFakeIp: Bool
    public let answers: [DnsAnswerData]

    enum CodingKeys: String, CodingKey {
        case host, status, ips, answers
        case recordType = "record_type"
        case containsFakeIp = "contains_fake_ip"
    }
}

public struct DnsAnswerData: Codable, Equatable, Identifiable {
    public var id: String { "\(name)-\(recordType)-\(data)" }
    public let name: String
    public let recordType: UInt16
    public let ttl: UInt32
    public let data: String

    enum CodingKeys: String, CodingKey {
        case name, ttl, data
        case recordType = "record_type"
    }
}

public struct AuditRoutesData: Codable, Equatable {
    public let totalObservations: Int
    public let warnings: [SplitRoutingWarningData]?
    public let processSummaries: [ProcessRouteSummaryData]
    public let hosts: [HostRouteAuditData]

    enum CodingKeys: String, CodingKey {
        case warnings, hosts
        case totalObservations = "total_observations"
        case processSummaries = "process_summaries"
    }
}

public struct SplitRoutingWarningData: Codable, Equatable, Identifiable {
    public var id: String { "\(process)-\(domainFamily)" }
    public let process: String
    public let domainFamily: String
    public let exits: [String]
    public let sampleHosts: [String]
    public let detail: String

    enum CodingKeys: String, CodingKey {
        case process, exits, detail
        case domainFamily = "domain_family"
        case sampleHosts = "sample_hosts"
    }
}

public struct ProcessRouteSummaryData: Codable, Equatable, Identifiable {
    public var id: String { process }
    public let process: String
    public let totalObservations: Int
    public let exits: [ExitCountData]

    enum CodingKeys: String, CodingKey {
        case process, exits
        case totalObservations = "total_observations"
    }
}

public struct ExitCountData: Codable, Equatable, Identifiable {
    public var id: String { exit }
    public let exit: String
    public let count: Int
}

public struct HostRouteAuditData: Codable, Equatable, Identifiable {
    public var id: String { "\(process)-\(host)-\(exit)" }
    public let process: String
    public let host: String
    public let domainFamily: String
    public let rule: String?
    public let policyGroup: String?
    public let exit: String
    public let observations: Int

    enum CodingKeys: String, CodingKey {
        case process, host, rule, exit, observations
        case domainFamily = "domain_family"
        case policyGroup = "policy_group"
    }
}

public struct LogsData: Codable, Equatable {
    public let totalBuffered: Int
    public let returned: Int
    public let entries: [LogEntryData]

    enum CodingKeys: String, CodingKey {
        case returned, entries
        case totalBuffered = "total_buffered"
    }
}

public struct LogEntryData: Codable, Equatable, Identifiable {
    public var id: UInt64 { sequence }
    public let source: String
    public let sequence: UInt64
    public let timestampMs: UInt64
    public let level: String
    public let message: String
    public let process: String?
    public let targetHost: String?
    public let exit: String?

    enum CodingKeys: String, CodingKey {
        case source, sequence, level, message, process, exit
        case timestampMs = "timestamp_ms"
        case targetHost = "target_host"
    }
}

public struct ValidateConfigData: Codable, Equatable {
    public let valid: Bool
    public let subscriptions: Int
    public let singleNodes: Int
    public let policyGroups: Int
    public let ruleSources: Int
    public let manualRules: Int
    public let localRuleGroups: Int

    enum CodingKeys: String, CodingKey {
        case valid, subscriptions
        case singleNodes = "single_nodes"
        case policyGroups = "policy_groups"
        case ruleSources = "rule_sources"
        case manualRules = "manual_rules"
        case localRuleGroups = "local_rule_groups"
    }
}

public struct PortableConfigExportData: Codable, Equatable {
    public let format: String
    public let content: String
}

public struct RemoteRefreshSummaryData: Codable, Equatable {
    public let refreshed: Int
    public let errors: [String]
}

public struct ManualConditionDraft: Identifiable, Equatable {
    public let id = UUID()
    public var kind: String
    public var parameter: String

    public init(kind: String = "host-suffix", parameter: String = "") {
        self.kind = kind
        self.parameter = parameter
    }
}
