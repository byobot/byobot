// swift-tools-version:5.9
// The byobot app's logic, kept apart from the UI so it builds and tests with `swift test`: the contract types
// (generated from schema/v1) and the actor that runs the core. `cargo xtask ios` builds the core into Core/.
import PackageDescription

let package = Package(
    name: "ByobotKit",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "ByobotKit", targets: ["ByobotKit"]),
        .library(name: "ByobotGlance", targets: ["ByobotGlance"]),
    ],
    targets: [
        .binaryTarget(name: "ByobotCoreFFI", path: "Core/ByobotCoreFFI.xcframework"),
        .target(name: "ByobotCore", dependencies: ["ByobotCoreFFI"], path: "Core/Swift"),
        .target(name: "ByobotGlance"),
        .target(name: "ByobotKit", dependencies: ["ByobotCore", "ByobotGlance"],
                swiftSettings: [.define("DEBUG", .when(configuration: .debug))]),
        .testTarget(name: "ByobotKitTests", dependencies: ["ByobotKit"], exclude: ["plan.json"]),
    ]
)
