import AppKit
import SwiftUI

/// Manis 3.0 "Arctic Slate & Deep Carbon" semantic design tokens for macOS (SwiftUI).
public enum ManisTheme {
    private static func dynamic(light: UInt32, dark: UInt32, lightAlpha: CGFloat = 1, darkAlpha: CGFloat = 1) -> Color {
        let nsColor = NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            let hex = isDark ? dark : light
            let alpha = isDark ? darkAlpha : lightAlpha
            let r = CGFloat((hex >> 16) & 0xFF) / 255.0
            let g = CGFloat((hex >> 8) & 0xFF) / 255.0
            let b = CGFloat(hex & 0xFF) / 255.0
            return NSColor(srgbRed: r, green: g, blue: b, alpha: alpha)
        }
        return Color(nsColor: nsColor)
    }

    // Surfaces (Porcelain Light & Carbon Dark — aligned 1:1 with Linux & Android v3)
    public static let canvas = dynamic(light: 0xF6F7F9, dark: 0x181A1F)
    public static let surface = dynamic(light: 0xFFFFFF, dark: 0x20232A)
    public static let surfaceElevated = dynamic(light: 0xFFFFFF, dark: 0x272B34)
    public static let surfaceSubtle = dynamic(light: 0xEFF1F5, dark: 0x15171C)
    public static let hairline = dynamic(light: 0x0F172A, dark: 0xFFFFFF, lightAlpha: 0.09, darkAlpha: 0.08)
    public static let hairlineStrong = dynamic(light: 0x0F172A, dark: 0xFFFFFF, lightAlpha: 0.16, darkAlpha: 0.16)

    // Ink / Typography
    public static let inkPrimary = dynamic(light: 0x111827, dark: 0xF3F4F6)
    public static let inkSecondary = dynamic(light: 0x4B5563, dark: 0x9CA3AF)
    public static let inkMuted = dynamic(light: 0x6B7280, dark: 0x6B7280)

    // Brand & Semantic Accents
    public static let accent = dynamic(light: 0x2563EB, dark: 0x3B82F6)
    public static let accentSoft = dynamic(light: 0x2563EB, dark: 0x3B82F6, lightAlpha: 0.11, darkAlpha: 0.18)
    public static let routeTrace = dynamic(light: 0x0284C7, dark: 0x38BDF8)
    public static let routeTraceSoft = dynamic(light: 0x0284C7, dark: 0x38BDF8, lightAlpha: 0.11, darkAlpha: 0.16)

    public static let success = dynamic(light: 0x059669, dark: 0x34D399)
    public static let successSoft = dynamic(light: 0x059669, dark: 0x34D399, lightAlpha: 0.12, darkAlpha: 0.16)
    public static let warning = dynamic(light: 0xD97706, dark: 0xFBBF24)
    public static let warningSoft = dynamic(light: 0xD97706, dark: 0xFBBF24, lightAlpha: 0.13, darkAlpha: 0.18)
    public static let danger = dynamic(light: 0xDC2626, dark: 0xF87171)
    public static let dangerSoft = dynamic(light: 0xDC2626, dark: 0xF87171, lightAlpha: 0.12, darkAlpha: 0.18)
    public static let info = dynamic(light: 0x2563EB, dark: 0x60A5FA)
    public static let infoSoft = dynamic(light: 0x2563EB, dark: 0x3B82F6, lightAlpha: 0.11, darkAlpha: 0.18)

    // Radii (refined compact desktop proportions)
    public static let radiusCard: CGFloat = 10
    public static let radiusControl: CGFloat = 7
    public static let radiusChip: CGFloat = 5
}

/// Official Manis geometric brand silhouette (vector Shape, zero emoji).
public struct ManisBrandMark: Shape {
    public init() {}

    public func path(in rect: CGRect) -> Path {
        let w = rect.width
        let h = rect.height
        let s = min(w, h) / 24.0
        let ox = rect.minX + (w - 24.0 * s) * 0.5
        let oy = rect.minY + (h - 24.0 * s) * 0.5
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: ox + x * s, y: oy + y * s)
        }

        var path = Path()
        // Outer armored shell arc
        path.move(to: pt(4.5, 16.5))
        path.addCurve(to: pt(12.0, 4.5), control1: pt(4.5, 9.8), control2: pt(7.6, 4.5))
        path.addCurve(to: pt(19.5, 13.0), control1: pt(16.6, 4.5), control2: pt(19.5, 8.2))
        path.addCurve(to: pt(15.2, 19.2), control1: pt(19.5, 16.8), control2: pt(17.7, 19.2))
        path.addLine(to: pt(8.2, 19.2))
        path.addCurve(to: pt(4.5, 16.5), control1: pt(6.0, 19.2), control2: pt(4.5, 18.1))
        path.closeSubpath()

        // Inner routing conduit notch
        path.move(to: pt(8.5, 14.8))
        path.addCurve(to: pt(12.2, 8.8), control1: pt(8.5, 11.2), control2: pt(10.0, 8.8))
        path.addCurve(to: pt(15.6, 13.2), control1: pt(14.3, 8.8), control2: pt(15.6, 10.6))
        path.addCurve(to: pt(13.2, 15.8), control1: pt(15.6, 14.8), control2: pt(14.5, 15.8))
        path.addLine(to: pt(9.8, 15.8))
        path.closeSubpath()
        return path
    }
}

/// Shared formatting and localization helpers across macOS/iOS views.
public enum ManisFormat {
    public static func tr(_ zh: Bool, _ cn: String, _ en: String) -> String {
        zh ? cn : en
    }

    public static func isChinese(_ languageCode: String) -> Bool {
        if languageCode.lowercased().hasPrefix("zh") {
            return true
        }
        if languageCode.lowercased() == "en" {
            return false
        }
        return Locale.preferredLanguages.first?.lowercased().hasPrefix("zh") ?? false
    }

    public static func bytes(_ value: UInt64) -> String {
        let kb: Double = 1024.0
        let mb = kb * 1024.0
        let gb = mb * 1024.0
        let d = Double(value)
        if d >= gb {
            return String(format: "%.2f GB", d / gb)
        } else if d >= mb {
            return String(format: "%.1f MB", d / mb)
        } else if d >= kb {
            return String(format: "%.1f KB", d / kb)
        } else {
            return "\(value) B"
        }
    }

    public static func rate(_ bps: UInt64) -> String {
        "\(bytes(bps))/s"
    }

    public static func latencyColor(_ latencyMs: UInt64?) -> Color {
        guard let ms = latencyMs else { return ManisTheme.inkMuted }
        if ms < 120 { return ManisTheme.success }
        if ms < 280 { return ManisTheme.warning }
        return ManisTheme.danger
    }

    public static func latencySoftColor(_ latencyMs: UInt64?) -> Color {
        guard let ms = latencyMs else { return ManisTheme.surfaceSubtle }
        if ms < 120 { return ManisTheme.successSoft }
        if ms < 280 { return ManisTheme.warningSoft }
        return ManisTheme.dangerSoft
    }

    public static func strategyBadge(_ strategy: String, zh: Bool) -> String {
        switch strategy.lowercased() {
        case "latency", "url-test":
            return tr(zh, "自动测速", "Auto-Fast")
        case "fallback":
            return tr(zh, "故障转移", "Fallback")
        default:
            return tr(zh, "手动选择", "Manual")
        }
    }

    public static func latencyAge(
        _ measuredAtUnixSecs: UInt64?,
        now: UInt64 = UInt64(max(0, Date().timeIntervalSince1970)),
        zh: Bool
    ) -> String? {
        guard let ts = measuredAtUnixSecs, ts > 0 else { return nil }
        let delta = now >= ts ? (now - ts) : 0
        if delta < 10 {
            return tr(zh, "刚刚", "now")
        } else if delta < 60 {
            return zh ? "\(delta)秒前" : "\(delta)s ago"
        } else if delta < 3600 {
            let mins = delta / 60
            return zh ? "\(mins)分前" : "\(mins)m ago"
        } else if delta < 86_400 {
            let hours = delta / 3600
            return zh ? "\(hours)小时前" : "\(hours)h ago"
        } else {
            let days = delta / 86_400
            return zh ? "\(days)天前" : "\(days)d ago"
        }
    }

    public static func regionCode(for name: String) -> String {
        let upper = name.uppercased()
        if name.contains("香港") || name.contains("🇭🇰") || upper.contains("HK") || upper.contains("HONG KONG") {
            return "HK"
        }
        if name.contains("日本") || name.contains("东京") || name.contains("大阪") || name.contains("🇯🇵") || upper.contains("JP") || upper.contains("TOKYO") || upper.contains("OSAKA") {
            return "JP"
        }
        if name.contains("新加坡") || name.contains("狮城") || name.contains("🇸🇬") || upper.contains("SG") || upper.contains("SINGAPORE") {
            return "SG"
        }
        if name.contains("台湾") || name.contains("台北") || name.contains("🇹🇼") || upper.contains("TW") || upper.contains("TAIWAN") {
            return "TW"
        }
        if name.contains("美国") || name.contains("洛杉矶") || name.contains("硅谷") || name.contains("圣何塞") || name.contains("🇺🇸") || upper.contains("US") || upper.contains("USA") {
            return "US"
        }
        if name.contains("英国") || name.contains("伦敦") || name.contains("🇬🇧") || upper.contains("UK") || upper.contains("GB") {
            return "UK"
        }
        if name.contains("德国") || name.contains("法兰克福") || name.contains("🇩🇪") || upper.contains("DE") {
            return "DE"
        }
        if name.contains("韩国") || name.contains("首尔") || name.contains("🇰🇷") || upper.contains("KR") {
            return "KR"
        }
        return "--"
    }
}

/// Reusable card container matching Manis 3.0 hairline borders and surface hierarchy.
public struct ManisCard<Content: View>: View {
    private let padding: CGFloat
    private let content: () -> Content

    public init(padding: CGFloat = 16, @ViewBuilder content: @escaping () -> Content) {
        self.padding = padding
        self.content = content
    }

    public var body: some View {
        content()
            .padding(padding)
            .background(ManisTheme.surface)
            .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusCard, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ManisTheme.radiusCard, style: .continuous)
                    .strokeBorder(ManisTheme.hairline, lineWidth: 1)
            )
    }
}

/// Crisp capsule badge for latency, strategy, route trace, or status indicators.
public struct ManisPill: View {
    private let text: String
    private let foreground: Color
    private let background: Color
    private let monospaced: Bool

    public init(_ text: String, foreground: Color, background: Color, monospaced: Bool = false) {
        self.text = text
        self.foreground = foreground
        self.background = background
        self.monospaced = monospaced
    }

    public var body: some View {
        Text(text)
            .font(monospaced ? .system(size: 10.5, weight: .semibold, design: .monospaced) : .system(size: 10.5, weight: .semibold))
            .monospacedDigit()
            .foregroundColor(foreground)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(background)
            .clipShape(RoundedRectangle(cornerRadius: ManisTheme.radiusChip, style: .continuous))
    }
}

/// Tabular latency (`XX ms`) paired with relative measurement age (`刚刚` / `2分前`), macOS 13.0+.
public struct ManisLatencyView: View {
    private let latencyMs: UInt64?
    private let measuredAt: UInt64?
    private let zh: Bool
    private let compact: Bool

    public init(latencyMs: UInt64?, measuredAt: UInt64?, zh: Bool, compact: Bool = false) {
        self.latencyMs = latencyMs
        self.measuredAt = measuredAt
        self.zh = zh
        self.compact = compact
    }

    public var body: some View {
        HStack(spacing: compact ? 4 : 5) {
            if let ms = latencyMs, ms > 0 {
                Text("\(ms) ms")
                    .font(.system(size: compact ? 10.5 : 11, weight: .semibold, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(ManisFormat.latencyColor(ms))
                if let age = ManisFormat.latencyAge(measuredAt, zh: zh) {
                    Text(age)
                        .font(.system(size: compact ? 9.5 : 10, design: .monospaced))
                        .foregroundColor(ManisTheme.inkMuted)
                }
            } else {
                Text("—")
                    .font(.system(size: compact ? 10.5 : 11, design: .monospaced))
                    .foregroundColor(ManisTheme.inkMuted)
            }
        }
    }
}
