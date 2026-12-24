import ManisKit
import SwiftUI

struct MainSplitView: View {
    @EnvironmentObject private var store: ManisStore

    var body: some View {
        NavigationSplitView {
            sidebar
                .navigationSplitViewColumnWidth(min: 204, ideal: 224, max: 256)
        } detail: {
            ZStack(alignment: .bottomTrailing) {
                detailWorkspace
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(ManisTheme.canvas)

                if let toast = store.toastMessage {
                    toastBanner(toast, isError: store.toastIsError)
                        .padding(20)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.easeOut(duration: 0.18), value: store.toastMessage)
        }
        .navigationSplitViewStyle(.balanced)
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                ZStack {
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .fill(ManisTheme.accent)
                        .frame(width: 30, height: 30)
                    ManisBrandMark()
                        .fill(Color.white)
                        .frame(width: 18, height: 18)
                }

                VStack(alignment: .leading, spacing: 1) {
                    Text("Manis")
                        .font(.system(size: 14, weight: .bold))
                        .foregroundColor(ManisTheme.inkPrimary)
                    Text("v\(store.snapshot.status.appVersion)")
                        .font(.system(size: 10, weight: .medium, design: .monospaced))
                        .foregroundColor(ManisTheme.inkMuted)
                }

                Spacer()

                statusDot
            }
            .padding(.horizontal, 14)
            .padding(.top, 12)
            .padding(.bottom, 14)

            List(ManisWorkspace.allCases, selection: Binding(
                get: { store.selectedWorkspace },
                set: { if let next = $0 { store.selectedWorkspace = next } }
            )) { item in
                HStack(spacing: 10) {
                    Image(systemName: item.sfSymbol)
                        .font(.system(size: 13, weight: .semibold))
                        .frame(width: 18)
                    Text(item.title(zh: store.zh))
                        .font(.system(size: 13, weight: .medium))
                    Spacer()
                    if item == .activity && store.snapshot.status.activeConnections > 0 {
                        Text("\(store.snapshot.status.activeConnections)")
                            .font(.system(size: 10, weight: .semibold, design: .monospaced))
                            .monospacedDigit()
                            .foregroundColor(ManisTheme.inkSecondary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(ManisTheme.surfaceSubtle)
                            .clipShape(Capsule())
                    }
                }
                .padding(.vertical, 3)
                .tag(item)
            }
            .listStyle(.sidebar)

            Divider()
                .opacity(0.5)

            sidebarFooter
        }
    }

    private var statusDot: some View {
        let active = store.snapshot.status.proxyMode != "off"
        return Circle()
            .fill(active ? ManisTheme.success : ManisTheme.inkMuted.opacity(0.45))
            .frame(width: 8, height: 8)
            .help(active ? store.snapshot.status.proxyMode.uppercased() : "OFF")
    }

    private var sidebarFooter: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(proxyModeLabel)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundColor(store.snapshot.status.proxyMode == "off" ? ManisTheme.inkSecondary : ManisTheme.success)
                Spacer()
                Text(store.snapshot.status.routingMode.uppercased())
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundColor(ManisTheme.accent)
            }

            HStack(spacing: 10) {
                Label(ManisFormat.rate(store.downloadBps), systemImage: "arrow.down")
                    .font(.system(size: 10, weight: .medium, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisTheme.inkSecondary)
                Spacer()
                Label(ManisFormat.rate(store.uploadBps), systemImage: "arrow.up")
                    .font(.system(size: 10, weight: .medium, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisTheme.inkMuted)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
    }

    private var proxyModeLabel: String {
        switch store.snapshot.status.proxyMode {
        case "system":
            return ManisFormat.tr(store.zh, "系统代理运行中", "System Proxy Active")
        case "tun":
            return ManisFormat.tr(store.zh, "TUN 全局接管", "TUN Mode Active")
        default:
            return ManisFormat.tr(store.zh, "代理已断开", "Proxy Off")
        }
    }

    @ViewBuilder
    private var detailWorkspace: some View {
        switch store.selectedWorkspace {
        case .nodes:
            NodesView()
        case .rules:
            RulesView()
        case .activity:
            ActivityView()
        case .diagnostics:
            DiagnosticsView()
        case .settings:
            SettingsView()
        }
    }

    private func toastBanner(_ message: String, isError: Bool) -> some View {
        HStack(spacing: 8) {
            Image(systemName: isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .foregroundColor(isError ? ManisTheme.danger : ManisTheme.success)
            Text(message)
                .font(.system(size: 12, weight: .medium))
                .foregroundColor(ManisTheme.inkPrimary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(.regularMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(isError ? ManisTheme.danger.opacity(0.4) : ManisTheme.hairlineStrong, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(0.12), radius: 12, y: 4)
    }
}
