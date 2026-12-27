import AppKit
import Foundation

guard CommandLine.arguments.count >= 2 else {
    fputs("Usage: make_icon.swift <out.icns>\n", stderr)
    exit(1)
}

let outIcns = URL(fileURLWithPath: CommandLine.arguments[1])
let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("ns2icon_\(UUID().uuidString).iconset")
try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
defer { try? FileManager.default.removeItem(at: tmpDir) }

func renderPNG(size: Int, to url: URL) throws {
    let s = CGFloat(size)
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: size,
        pixelsHigh: size,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let ctx = NSGraphicsContext.current!.cgContext

    // Background rounded macOS icon squircle
    let inset = s * 0.08
    let rect = CGRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
    let path = NSBezierPath(roundedRect: rect, xRadius: s * 0.21, yRadius: s * 0.21)
    path.addClip()

    let colors = [
        NSColor(calibratedRed: 0.09, green: 0.12, blue: 0.19, alpha: 1).cgColor,
        NSColor(calibratedRed: 0.14, green: 0.19, blue: 0.29, alpha: 1).cgColor,
    ] as CFArray
    let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1])!
    ctx.drawLinearGradient(grad, start: CGPoint(x: 0, y: s), end: CGPoint(x: s, y: 0), options: [])

    // Left cyan accent bar & right coral-red accent bar (Switch 2 Joy-Con motif)
    let barW = s * 0.13
    let barH = s * 0.56
    let barY = (s - barH) * 0.5
    let leftBar = NSBezierPath(roundedRect: CGRect(x: rect.minX + s * 0.08, y: barY, width: barW, height: barH), xRadius: barW * 0.45, yRadius: barW * 0.45)
    NSColor(calibratedRed: 0.04, green: 0.72, blue: 0.91, alpha: 1).setFill()
    leftBar.fill()

    let rightBar = NSBezierPath(roundedRect: CGRect(x: rect.maxX - s * 0.08 - barW, y: barY, width: barW, height: barH), xRadius: barW * 0.45, yRadius: barW * 0.45)
    NSColor(calibratedRed: 0.96, green: 0.30, blue: 0.32, alpha: 1).setFill()
    rightBar.fill()

    // Subtle stick dots
    let dotR = barW * 0.30
    NSColor.white.withAlphaComponent(0.9).setFill()
    NSBezierPath(ovalIn: CGRect(x: rect.minX + s * 0.08 + (barW - dotR * 2) / 2, y: barY + barH * 0.68, width: dotR * 2, height: dotR * 2)).fill()
    NSBezierPath(ovalIn: CGRect(x: rect.maxX - s * 0.08 - barW + (barW - dotR * 2) / 2, y: barY + barH * 0.24, width: dotR * 2, height: dotR * 2)).fill()

    // Center "NS2" typography
    let font = NSFont.systemFont(ofSize: s * 0.23, weight: .heavy)
    let attrs: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: NSColor.white,
    ]
    let str = NSAttributedString(string: "NS2", attributes: attrs)
    let strSize = str.size()
    str.draw(at: CGPoint(x: (s - strSize.width) / 2, y: (s - strSize.height) / 2 + s * 0.01))

    NSGraphicsContext.restoreGraphicsState()
    let data = rep.representation(using: .png, properties: [:])!
    try data.write(to: url)
}

let specs: [(Int, String)] = [
    (16, "icon_16x16.png"),
    (32, "icon_16x16@2x.png"),
    (32, "icon_32x32.png"),
    (64, "icon_32x32@2x.png"),
    (128, "icon_128x128.png"),
    (256, "icon_128x128@2x.png"),
    (256, "icon_256x256.png"),
    (512, "icon_256x256@2x.png"),
    (512, "icon_512x512.png"),
    (1024, "icon_512x512@2x.png"),
]

for (sz, name) in specs {
    try renderPNG(size: sz, to: tmpDir.appendingPathComponent(name))
}

let p = Process()
p.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
p.arguments = ["-c", "icns", tmpDir.path, "-o", outIcns.path]
try p.run()
p.waitUntilExit()
if p.terminationStatus != 0 {
    exit(p.terminationStatus)
}
