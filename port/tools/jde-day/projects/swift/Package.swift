// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "Routes",
    targets: [
        .executableTarget(name: "Routes"),
        .testTarget(name: "RoutesTests", dependencies: ["Routes"]),
    ]
)
