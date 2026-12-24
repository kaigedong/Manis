import ManisKit
import SwiftUI

struct ActivityView: View {
    @EnvironmentObject private var store: ManisStore
    @State private var hostFilter: String = ""
    @State private var processFilter: String = ""
    @State private var trafficRange: String = "24h"
    @State private var trafficGroupBy: String = "node"

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                headerRow
                trafficAnalyticsCard
                connectionsCard
            }
            .padding(24)
        }
        .onAppear {
            store.refreshConnections(host: hostFilter, process: processFilter)
            store.refreshTraffic(range: trafficRange, groupBy: trafficGroupBy)
        }
    }

    private var headerRow: some View {
        HStack {
            VStack(alignment: .leading, spacing: 3) {
                Text(ManisFormat.tr(store.zh, "实时活动与流量统计", "Live Activity & Traffic"))
                    .font(.system(size: 22, weight: .bold))
                    .foregroundColor(ManisTheme.inkPrimary)
                Text(ManisFormat.tr(store.zh, "追踪每条连接的规则命中链路与分时段流量占比", "Inspect live Route Truth Chains and time-bucketed traffic analytics"))
                    .font(.system(size: 12))
                    .foregroundColor(ManisTheme.inkSecondary)
            }
            Spacer()
            Button {
                store.refreshConnections(host: hostFilter, process: processFilter)
                store.refreshTraffic(range: trafficRange, groupBy: trafficGroupBy)
            } label: {
                Label(ManisFormat.tr(store.zh, "刷新", "Refresh"), systemImage: "arrow.clockwise")
            }
            .buttonStyle(.bordered)
        }
    }

    private var trafficAnalyticsCard: some View {
        ManisCard {
            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    Text(ManisFormat.tr(store.zh, "流量统计", "Traffic Analytics"))
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(ManisTheme.inkPrimary)
                    Spacer()

                    Picker("", selection: $trafficRange) {
                        Text("24h").tag("24h")
                        Text("7d").tag("7d")
                        Text("30d").tag("30d")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .frame(width: 150)
                    .onChange(of: trafficRange) { next in
                        store.refreshTraffic(range: next, groupBy: trafficGroupBy)
                    }

                    Picker("", selection: $trafficGroupBy) {
                        Text(ManisFormat.tr(store.zh, "按节点", "Node")).tag("node")
                        Text(ManisFormat.tr(store.zh, "按应用", "App")).tag("app")
                        Text(ManisFormat.tr(store.zh, "按规则", "Rule")).tag("rule")
                        Text(ManisFormat.tr(store.zh, "按域名", "Domain")).tag("domain")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .frame(width: 240)
                    .onChange(of: trafficGroupBy) { next in
                        store.refreshTraffic(range: trafficRange, groupBy: next)
                    }
                }

                if let traffic = store.traffic {
                    HStack(spacing: 24) {
                        summaryStat(ManisFormat.tr(store.zh, "总流量", "Total"), ManisFormat.bytes(traffic.totals.totalBytes), ManisTheme.inkPrimary)
                        summaryStat(ManisFormat.tr(store.zh, "代理流量", "Proxy"), ManisFormat.bytes(traffic.totals.proxyBytes), ManisTheme.accent)
                        summaryStat(ManisFormat.tr(store.zh, "直连流量", "Direct"), ManisFormat.bytes(traffic.totals.directBytes), ManisTheme.success)
                        summaryStat(ManisFormat.tr(store.zh, "累计连接", "Sessions"), "\(traffic.totals.connections)", ManisTheme.routeTrace)
                    }

                    if let series = traffic.series, !series.isEmpty {
                        TrafficBarChartView(points: series)
                            .frame(height: 110)
                    }

                    if !traffic.rankings.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(traffic.rankings.prefix(8)) { row in
                                HStack(spacing: 10) {
                                    Text(row.key)
                                        .font(.system(size: 12, weight: .medium))
                                        .foregroundColor(ManisTheme.inkPrimary)
                                        .lineLimit(1)
                                        .frame(width: 180, alignment: .leading)

                                    GeometryReader { geo in
                                        let ratio = min(max(Double(row.shareBps) / 10_000.0, 0.02), 1.0)
                                        ZStack(alignment: .leading) {
                                            Capsule().fill(ManisTheme.surfaceSubtle)
                                            Capsule()
                                                .fill(ManisTheme.accent)
                                                .frame(width: geo.size.width * ratio)
                                        }
                                    }
                                    .frame(height: 7)

                                    Text(ManisFormat.bytes(row.totalBytes))
                                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                        .monospacedDigit()
                                        .foregroundColor(ManisTheme.inkSecondary)
                                        .frame(width: 78, alignment: .trailing)
                                }
                            }
                        }
                    }
                } else {
                    Text(ManisFormat.tr(store.zh, "暂无流量样本", "No traffic samples recorded yet"))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkMuted)
                }
            }
        }
    }

    private func summaryStat(_ title: String, _ value: String, _ color: Color) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
                .font(.system(size: 11))
                .foregroundColor(ManisTheme.inkMuted)
            Text(value)
                .font(.system(size: 16, weight: .bold, design: .monospaced))
                .monospacedDigit()
                .foregroundColor(color)
        }
    }

    private var connectionsCard: some View {
        ManisCard {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
                    Text(ManisFormat.tr(store.zh, "活跃连接 (\(store.connections.count))", "Live Connections (\(store.connections.count))"))
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(ManisTheme.inkPrimary)
                    Spacer()
                    TextField(ManisFormat.tr(store.zh, "筛选域名/IP", "Filter host"), text: $hostFilter)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 160)
                    TextField(ManisFormat.tr(store.zh, "筛选进程", "Filter process"), text: $processFilter)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 140)
                    Button(ManisFormat.tr(store.zh, "筛选", "Apply")) {
                        store.refreshConnections(host: hostFilter, process: processFilter)
                    }
                    .buttonStyle(.bordered)
                }

                if store.connections.isEmpty {
                    Text(ManisFormat.tr(store.zh, "当前没有活跃连接（开启系统代理或 TUN 后自动展示实时连接链路）", "No active connections. Enable System Proxy or TUN to inspect live flows."))
                        .font(.system(size: 12))
                        .foregroundColor(ManisTheme.inkMuted)
                        .padding(.vertical, 12)
                } else {
                    ForEach(store.connections.prefix(60)) { conn in
                        connectionRow(conn)
                        Divider().opacity(0.4)
                    }
                }
            }
        }
    }

    private func connectionRow(_ conn: ConnectionData) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(conn.host ?? conn.target)
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .foregroundColor(ManisTheme.inkPrimary)
                    .lineLimit(1)
                if let process = conn.process, !process.isEmpty {
                    ManisPill(process, foreground: ManisTheme.inkSecondary, background: ManisTheme.surfaceSubtle)
                }
                Spacer()
                Text("D \(ManisFormat.bytes(conn.downloadBytes))  U \(ManisFormat.bytes(conn.uploadBytes))")
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisTheme.inkSecondary)
            }

            // 3-segment Route Truth Chain: [Rule] -> [Policy] -> [Exit]
            HStack(spacing: 6) {
                let ruleLabel = [conn.rule, conn.rulePayload].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: ":")
                ManisPill(ruleLabel.isEmpty ? "MATCH" : ruleLabel, foreground: ManisTheme.info, background: ManisTheme.infoSoft, monospaced: true)
                Image(systemName: "arrow.right")
                    .font(.system(size: 9))
                    .foregroundColor(ManisTheme.inkMuted)
                ManisPill(conn.chains.last ?? "DIRECT", foreground: ManisTheme.routeTrace, background: ManisTheme.routeTraceSoft, monospaced: true)
                if let exit = conn.exit, !exit.isEmpty {
                    Image(systemName: "arrow.right")
                        .font(.system(size: 9))
                        .foregroundColor(ManisTheme.inkMuted)
                    ManisPill(exit, foreground: ManisTheme.success, background: ManisTheme.successSoft, monospaced: true)
                }
                Spacer()
            }
        }
        .padding(.vertical, 4)
    }
}

private struct TrafficBarChartView: View {
    let points: [TrafficSeriesPointData]

    var body: some View {
        Canvas { context, size in
            guard !points.isEmpty, size.width > 8, size.height > 8 else { return }
            let maxBytes = max(points.map(\.totalBytes).max() ?? 1, 1024)
            let count = CGFloat(points.count)
            let gap: CGFloat = 4
            let barWidth = max((size.width - gap * (count - 1)) / count, 4)

            for (idx, pt) in points.enumerated() {
                let x = CGFloat(idx) * (barWidth + gap)
                let totalH = (CGFloat(pt.totalBytes) / CGFloat(maxBytes)) * (size.height - 6)
                let proxyH = (CGFloat(pt.proxyBytes) / CGFloat(maxBytes)) * (size.height - 6)
                let directH = max(totalH - proxyH, 0)

                let directRect = CGRect(x: x, y: size.height - totalH, width: barWidth, height: directH)
                let proxyRect = CGRect(x: x, y: size.height - proxyH, width: barWidth, height: proxyH)
                context.fill(Path(roundedRect: directRect, cornerRadius: 3), with: .color(ManisTheme.success.opacity(0.65)))
                context.fill(Path(roundedRect: proxyRect, cornerRadius: 3), with: .color(ManisTheme.accent))
            }
        }
        .padding(8)
        .background(ManisTheme.surfaceSubtle.opacity(0.55))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}
