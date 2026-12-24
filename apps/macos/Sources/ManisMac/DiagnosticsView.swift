import ManisKit
import SwiftUI

struct DiagnosticsView: View {
    @EnvironmentObject private var store: ManisStore
    @State private var activeTab: DiagTab = .explain

    // Explain inputs
    @State private var explainTarget: String = "api.openai.com"
    @State private var explainProcess: String = ""

    // DNS inputs
    @State private var dnsHost: String = "github.com"
    @State private var dnsType: String = "A"

    // Audit inputs
    @State private var auditProcess: String = ""
    @State private var auditDomain: String = ""

    // Logs inputs
    @State private var logLevel: String = "all"
    @State private var logHost: String = ""

    enum DiagTab: String, CaseIterable, Identifiable {
        case explain
        case dns
        case audit
        case logs
        var id: String { rawValue }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                headerRow
                switch activeTab {
                case .explain:
                    explainPane
                case .dns:
                    dnsPane
                case .audit:
                    auditPane
                case .logs:
                    logsPane
                }
            }
            .padding(24)
        }
        .onAppear {
            store.refreshLogs(level: logLevel, host: logHost)
        }
    }

    private var headerRow: some View {
        HStack {
            VStack(alignment: .leading, spacing: 3) {
                Text(ManisFormat.tr(store.zh, "诊断中心", "Diagnostics Center"))
                    .font(.system(size: 22, weight: .bold))
                    .foregroundColor(ManisTheme.inkPrimary)
                Text(ManisFormat.tr(store.zh, "路由溯源、实时 DNS / Fake-IP 检测、分流泄漏审计与结构化日志", "Route Explain, Live DNS / Fake-IP probe, Split-Routing Audit, and structured logs"))
                    .font(.system(size: 12))
                    .foregroundColor(ManisTheme.inkSecondary)
            }
            Spacer()
            Picker("", selection: $activeTab) {
                Text(ManisFormat.tr(store.zh, "路由解释", "Explain")).tag(DiagTab.explain)
                Text("DNS").tag(DiagTab.dns)
                Text(ManisFormat.tr(store.zh, "泄漏审计", "Audit")).tag(DiagTab.audit)
                Text(ManisFormat.tr(store.zh, "日志", "Logs")).tag(DiagTab.logs)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(width: 300)
        }
    }

    // MARK: - Tab 1: Explain

    private var explainPane: some View {
        VStack(alignment: .leading, spacing: 14) {
            ManisCard {
                HStack(spacing: 10) {
                    TextField(ManisFormat.tr(store.zh, "目标域名或 IP (如 api.openai.com)", "Target host or IP (e.g. api.openai.com)"), text: $explainTarget)
                        .textFieldStyle(.roundedBorder)
                    TextField(ManisFormat.tr(store.zh, "可选进程名", "Optional process"), text: $explainProcess)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 170)
                    Button {
                        store.runExplain(target: explainTarget, process: explainProcess)
                    } label: {
                        Label(ManisFormat.tr(store.zh, "解析链路", "Explain"), systemImage: "magnifyingglass")
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(ManisTheme.accent)
                }
            }

            if let res = store.explainResult {
                ManisCard {
                    VStack(alignment: .leading, spacing: 14) {
                        HStack {
                            Text(res.target)
                                .font(.system(size: 16, weight: .bold, design: .monospaced))
                                .foregroundColor(ManisTheme.inkPrimary)
                            Spacer()
                            ManisPill(res.routingMode.uppercased(), foreground: ManisTheme.accent, background: ManisTheme.accentSoft, monospaced: true)
                        }

                        // 4-step Route Trace
                        VStack(alignment: .leading, spacing: 8) {
                            traceStep("1", ManisFormat.tr(store.zh, "命中来源", "Matched Source"), res.matchedSource, ManisTheme.info)
                            traceStep("2", ManisFormat.tr(store.zh, "命中规则", "Matched Rule"), res.matchedRule, ManisTheme.routeTrace)
                            traceStep("3", ManisFormat.tr(store.zh, "策略链路", "Policy Chain"), res.policyChain.isEmpty ? res.targetPolicy : res.policyChain.joined(separator: " -> "), ManisTheme.accent)
                            traceStep("4", ManisFormat.tr(store.zh, "最终出口", "Resolved Exit"), res.resolvedExit ?? res.targetPolicy, ManisTheme.success)
                        }

                        if let ips = res.resolvedIps, !ips.isEmpty {
                            HStack(spacing: 6) {
                                Text("DNS:")
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundColor(ManisTheme.inkMuted)
                                ForEach(ips, id: \.self) { ip in
                                    ManisPill(ip, foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle, monospaced: true)
                                }
                            }
                        }

                        if let note = res.note, !note.isEmpty {
                            Text(note)
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkSecondary)
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(ManisTheme.surfaceSubtle)
                                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                        }
                    }
                }
            }
        }
    }

    private func traceStep(_ num: String, _ label: String, _ value: String, _ color: Color) -> some View {
        HStack(spacing: 10) {
            Text(num)
                .font(.system(size: 11, weight: .bold, design: .monospaced))
                .foregroundColor(.white)
                .frame(width: 22, height: 22)
                .background(color)
                .clipShape(Circle())
            Text(label)
                .font(.system(size: 12, weight: .medium))
                .foregroundColor(ManisTheme.inkSecondary)
                .frame(width: 110, alignment: .leading)
            Text(value)
                .font(.system(size: 12, weight: .semibold, design: .monospaced))
                .foregroundColor(ManisTheme.inkPrimary)
                .textSelection(.enabled)
            Spacer()
        }
        .padding(.vertical, 6)
        .padding(.horizontal, 10)
        .background(ManisTheme.surfaceSubtle.opacity(0.6))
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }

    // MARK: - Tab 2: Live DNS

    private var dnsPane: some View {
        VStack(alignment: .leading, spacing: 14) {
            ManisCard {
                HStack(spacing: 10) {
                    TextField(ManisFormat.tr(store.zh, "查询域名 (如 github.com)", "Query host (e.g. github.com)"), text: $dnsHost)
                        .textFieldStyle(.roundedBorder)
                    Picker("", selection: $dnsType) {
                        Text("A").tag("A")
                        Text("AAAA").tag("AAAA")
                        Text("CNAME").tag("CNAME")
                        Text("TXT").tag("TXT")
                    }
                    .labelsHidden()
                    .frame(width: 90)
                    Button {
                        store.runDnsQuery(host: dnsHost, recordType: dnsType)
                    } label: {
                        Label(ManisFormat.tr(store.zh, "查询 DNS", "Query"), systemImage: "globe")
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(ManisTheme.accent)
                }
            }

            if let dns = store.dnsResult {
                ManisCard {
                    VStack(alignment: .leading, spacing: 12) {
                        HStack {
                            Text("\(dns.host) (\(dns.recordType))")
                                .font(.system(size: 15, weight: .bold, design: .monospaced))
                            Spacer()
                            if dns.containsFakeIp {
                                ManisPill("FAKE-IP 198.18.0.0/15", foreground: ManisTheme.warning, background: ManisTheme.warningSoft, monospaced: true)
                            } else {
                                ManisPill("REAL IP", foreground: ManisTheme.success, background: ManisTheme.successSoft, monospaced: true)
                            }
                        }

                        if dns.answers.isEmpty {
                            Text(ManisFormat.tr(store.zh, "无 DNS 应答记录 (status \(dns.status))", "No DNS answers (status \(dns.status))"))
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkMuted)
                        } else {
                            ForEach(dns.answers) { ans in
                                HStack {
                                    Text(ans.name)
                                        .font(.system(size: 12, design: .monospaced))
                                        .foregroundColor(ManisTheme.inkSecondary)
                                    Spacer()
                                    Text(ans.data)
                                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                                        .foregroundColor(ManisTheme.inkPrimary)
                                        .textSelection(.enabled)
                                    Text("TTL \(ans.ttl)s")
                                        .font(.system(size: 11, design: .monospaced))
                                        .foregroundColor(ManisTheme.inkMuted)
                                        .frame(width: 72, alignment: .trailing)
                                }
                                .padding(.vertical, 4)
                                Divider().opacity(0.4)
                            }
                        }
                    }
                }
            }
        }
    }

    // MARK: - Tab 3: Route Audit

    private var auditPane: some View {
        VStack(alignment: .leading, spacing: 14) {
            ManisCard {
                HStack(spacing: 10) {
                    TextField(ManisFormat.tr(store.zh, "过滤进程 (可选)", "Filter process (optional)"), text: $auditProcess)
                        .textFieldStyle(.roundedBorder)
                    TextField(ManisFormat.tr(store.zh, "过滤域名 (可选)", "Filter domain (optional)"), text: $auditDomain)
                        .textFieldStyle(.roundedBorder)
                    Button {
                        store.runAudit(process: auditProcess, domain: auditDomain)
                    } label: {
                        Label(ManisFormat.tr(store.zh, "执行审计", "Run Audit"), systemImage: "shield.lefthalf.filled")
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(ManisTheme.accent)
                }
            }

            if let audit = store.auditResult {
                let warnings = audit.warnings ?? []
                if !warnings.isEmpty {
                    ManisCard {
                        VStack(alignment: .leading, spacing: 10) {
                            Label(
                                ManisFormat.tr(store.zh, "发现 \(warnings.count) 条分流冲突 / DIRECT 泄漏警告", "\(warnings.count) Split-Routing / DIRECT Leak Warnings"),
                                systemImage: "exclamationmark.triangle.fill"
                            )
                            .font(.system(size: 13, weight: .bold))
                            .foregroundColor(ManisTheme.warning)

                            ForEach(warnings) { warn in
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Text("\(warn.process) · \(warn.domainFamily)")
                                            .font(.system(size: 12, weight: .semibold, design: .monospaced))
                                        Spacer()
                                        Text(warn.exits.joined(separator: " / "))
                                            .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                            .foregroundColor(ManisTheme.warning)
                                    }
                                    Text(warn.detail)
                                        .font(.system(size: 11))
                                        .foregroundColor(ManisTheme.inkSecondary)
                                }
                                .padding(8)
                                .background(ManisTheme.warningSoft)
                                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                            }
                        }
                    }
                }

                ManisCard {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(ManisFormat.tr(store.zh, "观测样本汇总 (\(audit.totalObservations))", "Observed Host Routes (\(audit.totalObservations))"))
                            .font(.system(size: 14, weight: .semibold))
                        if audit.hosts.isEmpty {
                            Text(ManisFormat.tr(store.zh, "暂无可审计连接样本", "No observed host samples yet"))
                                .font(.system(size: 12))
                                .foregroundColor(ManisTheme.inkMuted)
                        } else {
                            ForEach(audit.hosts.prefix(40)) { row in
                                HStack {
                                    Text(row.process)
                                        .font(.system(size: 11, weight: .semibold))
                                        .frame(width: 110, alignment: .leading)
                                        .lineLimit(1)
                                    Text(row.host)
                                        .font(.system(size: 12, design: .monospaced))
                                        .lineLimit(1)
                                    Spacer()
                                    ManisPill(row.exit, foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft, monospaced: true)
                                    Text("x\(row.observations)")
                                        .font(.system(size: 11, design: .monospaced))
                                        .foregroundColor(ManisTheme.inkMuted)
                                        .frame(width: 44, alignment: .trailing)
                                }
                                Divider().opacity(0.4)
                            }
                        }
                    }
                }
            }
        }
    }

    // MARK: - Tab 4: Logs

    private var logsPane: some View {
        VStack(alignment: .leading, spacing: 14) {
            ManisCard {
                HStack(spacing: 10) {
                    Picker("", selection: $logLevel) {
                        Text(ManisFormat.tr(store.zh, "全部级别", "All")).tag("all")
                        Text("INFO").tag("info")
                        Text("WARN").tag("warning")
                        Text("ERROR").tag("error")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .frame(width: 240)

                    TextField(ManisFormat.tr(store.zh, "过滤域名/关键字", "Filter host"), text: $logHost)
                        .textFieldStyle(.roundedBorder)

                    Button(ManisFormat.tr(store.zh, "刷新日志", "Refresh")) {
                        store.refreshLogs(level: logLevel, host: logHost)
                    }
                    .buttonStyle(.bordered)
                }
            }

            ManisCard {
                if store.logs.isEmpty {
                    Text(ManisFormat.tr(store.zh, "暂无日志记录", "No buffered logs yet"))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkMuted)
                } else {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(store.logs.prefix(80)) { entry in
                            HStack(alignment: .top, spacing: 8) {
                                ManisPill(
                                    entry.level.uppercased(),
                                    foreground: logColor(entry.level),
                                    background: logColor(entry.level).opacity(0.14),
                                    monospaced: true
                                )
                                Text(entry.message)
                                    .font(.system(size: 11, design: .monospaced))
                                    .foregroundColor(ManisTheme.inkPrimary)
                                    .textSelection(.enabled)
                                Spacer()
                            }
                            Divider().opacity(0.35)
                        }
                    }
                }
            }
        }
    }

    private func logColor(_ level: String) -> Color {
        switch level.lowercased() {
        case "error": return ManisTheme.danger
        case "warn", "warning": return ManisTheme.warning
        default: return ManisTheme.info
        }
    }
}
