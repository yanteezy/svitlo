// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Svitlo",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(name: "Svitlo", path: "Sources/Svitlo"),
        .testTarget(name: "SvitloTests", dependencies: ["Svitlo"], path: "Tests/SvitloTests"),
    ]
)
