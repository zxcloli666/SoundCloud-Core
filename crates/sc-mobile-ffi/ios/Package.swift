// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "ScMobile",
    platforms: [.iOS(.v15)],
    products: [
        .library(name: "ScMobile", targets: ["ScMobile"]),
    ],
    targets: [
        .binaryTarget(name: "ScMobileFFI", path: "ScMobileFFI.xcframework"),
        .target(name: "ScMobile", dependencies: ["ScMobileFFI"], path: "Sources/ScMobile"),
    ]
)
