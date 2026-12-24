// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "ManisMac",
    defaultLocalization: "en",
    platforms: [
        .macOS(.v13),
    ],
    products: [
        .library(name: "ManisKit", targets: ["ManisKit"]),
        .executable(name: "Manis", targets: ["ManisMac"]),
    ],
    targets: [
        .target(
            name: "CManisFFI",
            path: "Sources/CManisFFI",
            publicHeadersPath: "include"
        ),
        .target(
            name: "ManisKit",
            dependencies: ["CManisFFI"],
            path: "Sources/ManisKit"
        ),
        .executableTarget(
            name: "ManisMac",
            dependencies: ["CManisFFI", "ManisKit"],
            path: "Sources/ManisMac"
        ),
    ]
)
