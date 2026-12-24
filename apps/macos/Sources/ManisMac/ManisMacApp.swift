import AppKit
import Darwin
import ManisKit
import SwiftUI

@MainActor
final class ManisAppDelegate: NSObject, NSApplicationDelegate {
    weak var store: ManisStore?

    func applicationWillTerminate(_ notification: Notification) {
        store?.shutdown()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        if !flag {
            if let window = NSApp.windows.first(where: { $0.canBecomeKey }) {
                window.makeKeyAndOrderFront(nil)
            }
        }
        return true
    }
}

struct ManisMacApp: App {
    @NSApplicationDelegateAdaptor(ManisAppDelegate.self) private var appDelegate
    @StateObject private var store: ManisStore

    init() {
        let created = ManisStore()
        if created.isSecondaryInstance {
            Darwin.exit(0)
        }
        _store = StateObject(wrappedValue: created)
    }

    var body: some Scene {
        WindowGroup("Manis", id: "main") {
            MainSplitView()
                .environmentObject(store)
                .preferredColorScheme(store.preferredColorScheme)
                .frame(minWidth: 960, minHeight: 640)
                .onAppear {
                    appDelegate.store = store
                }
        }
        .windowStyle(.titleBar)
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            CommandMenu("Navigation") {
                Button(ManisFormat.tr(store.zh, "节点与策略", "Nodes")) {
                    store.selectedWorkspace = .nodes
                }
                .keyboardShortcut("1", modifiers: .command)

                Button(ManisFormat.tr(store.zh, "路由规则", "Rules")) {
                    store.selectedWorkspace = .rules
                }
                .keyboardShortcut("2", modifiers: .command)

                Button(ManisFormat.tr(store.zh, "实时活动", "Activity")) {
                    store.selectedWorkspace = .activity
                }
                .keyboardShortcut("3", modifiers: .command)

                Button(ManisFormat.tr(store.zh, "诊断中心", "Diagnostics")) {
                    store.selectedWorkspace = .diagnostics
                }
                .keyboardShortcut("k", modifiers: .command)

                Button(ManisFormat.tr(store.zh, "设置", "Settings")) {
                    store.selectedWorkspace = .settings
                }
                .keyboardShortcut(",", modifiers: .command)
            }
        }

        MenuBarExtra {
            MenuBarPopoverView()
                .environmentObject(store)
                .preferredColorScheme(store.preferredColorScheme)
        } label: {
            Label {
                Text("Manis")
            } icon: {
                Image(systemName: menuBarSymbol)
            }
        }
        .menuBarExtraStyle(.window)

        Settings {
            SettingsView()
                .environmentObject(store)
                .preferredColorScheme(store.preferredColorScheme)
                .frame(minWidth: 680, minHeight: 520)
        }
    }

    private var menuBarSymbol: String {
        switch store.snapshot.status.proxyMode {
        case "tun":
            return "shield.lefthalf.filled"
        case "system":
            return "network"
        default:
            return "network.slash"
        }
    }
}
