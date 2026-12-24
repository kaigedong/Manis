import AppKit
import ManisKit
import SwiftUI

struct MenuBarPopoverView: View {
    @EnvironmentObject private var store: ManisStore
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            // Header
            HStack(spacing: 10) {
                ZStack {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(store.snapshot.status.proxyMode == "off" ? ManisTheme.surfaceSubtle : ManisTheme.accent)
                        .frame(width: 28, height: 28)
                    ManisBrandMark()
                        .fill(store.snapshot.status.proxyMode == "off" ? ManisTheme.inkSecondary : Color.white)
                        .frame(width: 16, height: 16)
                }

                VStack(alignment: .leading, spacing: 1) {
                    Text("Manis")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundColor(ManisTheme.inkPrimary)
                    Text(statusSubtitle)
                        .font(.system(size: 11))
                        .foregroundColor(ManisTheme.inkSecondary)
                }

                Spacer()

                ManisPill(
                    store.snapshot.status.proxyMode.uppercased(),
                    foreground: store.snapshot.status.proxyMode == "off" ? ManisTheme.inkMuted : ManisTheme.success,
                    background: store.snapshot.status.proxyMode == "off" ? ManisTheme.surfaceSubtle : ManisTheme.successSoft,
                    monospaced: true
                )
            }

            // Proxy mode segmented control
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

            // Routing mode segmented control
            Picker("", selection: Binding(
                get: { store.snapshot.status.routingMode },
                set: { store.setRoutingMode($0) }
            )) {
                Text(ManisFormat.tr(store.zh, "规则分流", "Rule")).tag("rule")
                Text(ManisFormat.tr(store.zh, "全局代理", "Global")).tag("global")
                Text(ManisFormat.tr(store.zh, "全部直连", "Direct")).tag("direct")
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            // Live throughput bar
            HStack {
                Label(ManisFormat.rate(store.downloadBps), systemImage: "arrow.down.circle.fill")
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisTheme.accent)
                Spacer()
                Label(ManisFormat.rate(store.uploadBps), systemImage: "arrow.up.circle")
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisTheme.inkSecondary)
                Spacer()
                Text("\(store.snapshot.status.activeConnections) \(ManisFormat.tr(store.zh, "连接", "conn"))")
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisTheme.inkMuted)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(ManisTheme.surfaceSubtle)
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))

            // Top policy groups quick switch
            if !store.snapshot.policies.groups.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text(ManisFormat.tr(store.zh, "常用策略组", "Quick Policies"))
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundColor(ManisTheme.inkMuted)

                    ForEach(store.snapshot.policies.groups.prefix(3)) { group in
                        HStack {
                            Text(group.name)
                                .font(.system(size: 12, weight: .medium))
                                .foregroundColor(ManisTheme.inkPrimary)
                                .lineLimit(1)
                            Spacer()
                            if group.allowsManualSelection && !group.candidates.isEmpty {
                                Menu {
                                    ForEach(group.candidates.prefix(24)) { candidate in
                                        Button {
                                            store.selectPolicy(group: group.name, node: candidate.name)
                                        } label: {
                                            let suffix: String = {
                                                guard let ms = candidate.latencyMs, ms > 0 else { return "" }
                                                if let age = ManisFormat.latencyAge(candidate.latencyMeasuredAtUnixSecs, zh: store.zh) {
                                                    return " (\(ms) ms · \(age))"
                                                }
                                                return " (\(ms) ms)"
                                            }()
                                            Text("\(candidate.name)\(suffix)")
                                        }
                                    }
                                } label: {
                                    Text(group.current ?? group.savedTarget ?? "DIRECT")
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundColor(ManisTheme.accent)
                                        .lineLimit(1)
                                }
                                .menuStyle(.borderlessButton)
                                .fixedSize()
                            } else {
                                Text(group.current ?? "AUTO")
                                    .font(.system(size: 11, weight: .medium))
                                    .foregroundColor(ManisTheme.inkSecondary)
                            }
                        }
                        .padding(.vertical, 2)
                    }
                }
            }

            Divider()

            HStack(spacing: 8) {
                Button {
                    openMainWindow(workspace: .nodes)
                } label: {
                    Label(ManisFormat.tr(store.zh, "打开控制台", "Open Manis"), systemImage: "macwindow")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .tint(ManisTheme.accent)

                Button {
                    openMainWindow(workspace: .diagnostics)
                } label: {
                    Image(systemName: "stethoscope")
                }
                .buttonStyle(.bordered)
                .help(ManisFormat.tr(store.zh, "路由诊断", "Diagnostics"))

                Button {
                    store.shutdown()
                    NSApp.terminate(nil)
                } label: {
                    Image(systemName: "power")
                }
                .buttonStyle(.bordered)
                .help(ManisFormat.tr(store.zh, "退出 Manis", "Quit Manis"))
            }
        }
        .padding(14)
        .frame(width: 320)
    }

    private var statusSubtitle: String {
        if let core = store.snapshot.status.coreVersion, !core.isEmpty {
            return "Mihomo \(core)"
        }
        return ManisFormat.tr(store.zh, "本地控制面就绪", "Local Control Plane Ready")
    }

    private func openMainWindow(workspace: ManisWorkspace) {
        store.selectedWorkspace = workspace
        NSApp.setActivationPolicy(.regular)
        openWindow(id: "main")
        NSApp.activate(ignoringOtherApps: true)
        if let window = NSApp.windows.first(where: { $0.canBecomeKey }) {
            window.makeKeyAndOrderFront(nil)
        }
    }
}
