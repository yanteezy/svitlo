// Generates every app icon from one drawing (no SF Symbols: their licence forbids app icons).
//   swift scripts/make-icons.swift
// Writes Resources/AppIcon.icns and windows/src-tauri/icons/* (app icon, .ico, tray icons).
import AppKit

let root = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent().deletingLastPathComponent()
let winIcons = root.appendingPathComponent("windows/src-tauri/icons")
try FileManager.default.createDirectory(at: winIcons, withIntermediateDirectories: true)

/// Lightning bolt in a 0…1 box, y pointing down.
let bolt: [CGPoint] = [
    .init(x: 0.62, y: 0.06), .init(x: 0.22, y: 0.56), .init(x: 0.47, y: 0.56), .init(x: 0.37, y: 0.94),
    .init(x: 0.80, y: 0.41), .init(x: 0.55, y: 0.41), .init(x: 0.68, y: 0.06),
]

func boltPath(in rect: CGRect) -> NSBezierPath {
    let path = NSBezierPath()
    for (i, p) in bolt.enumerated() {
        let pt = CGPoint(x: rect.minX + p.x * rect.width, y: rect.maxY - p.y * rect.height)
        i == 0 ? path.move(to: pt) : path.line(to: pt)
    }
    path.close()
    path.lineJoinStyle = .round
    return path
}

func png(_ size: Int, _ draw: (CGRect) -> Void) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                               bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    draw(CGRect(x: 0, y: 0, width: size, height: size))
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

/// The app icon: yellow bolt on a deep night-blue rounded square.
func appIcon(_ rect: CGRect) {
    let s = rect.width
    let tile = rect.insetBy(dx: s * 0.1, dy: s * 0.1) // Apple's icon grid keeps ~10% margin
    let shape = NSBezierPath(roundedRect: tile, xRadius: tile.width * 0.225, yRadius: tile.width * 0.225)
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    shadow.shadowColor = .black.withAlphaComponent(0.3)
    shadow.shadowBlurRadius = s * 0.02
    shadow.shadowOffset = .init(width: 0, height: -s * 0.01)
    shadow.set()
    NSColor.black.setFill()
    shape.fill()
    NSGraphicsContext.restoreGraphicsState()
    NSGradient(colors: [NSColor(red: 0.12, green: 0.16, blue: 0.36, alpha: 1), NSColor(red: 0.03, green: 0.05, blue: 0.14, alpha: 1)])!
        .draw(in: shape, angle: -90)

    let glyph = boltPath(in: tile.insetBy(dx: tile.width * 0.16, dy: tile.height * 0.12))
    NSGraphicsContext.saveGraphicsState()
    let glow = NSShadow()
    glow.shadowColor = NSColor(red: 1, green: 0.8, blue: 0.1, alpha: 0.55)
    glow.shadowBlurRadius = s * 0.06
    glow.set()
    NSColor.systemYellow.setFill()
    glyph.fill()
    NSGraphicsContext.restoreGraphicsState()
    NSGradient(colors: [NSColor(red: 1, green: 0.88, blue: 0.3, alpha: 1), NSColor(red: 1, green: 0.62, blue: 0.04, alpha: 1)])!
        .draw(in: glyph, angle: -90)
}

/// Tray icon: coloured bolt on transparent background; "off" adds a slash.
func trayIcon(_ color: NSColor, slash: Bool) -> (CGRect) -> Void {
    { rect in
        let s = rect.width
        let glyph = boltPath(in: rect.insetBy(dx: s * 0.1, dy: s * 0.04))
        NSColor.black.withAlphaComponent(0.55).setStroke()
        glyph.lineWidth = s * 0.08
        glyph.stroke()
        color.setFill()
        glyph.fill()
        if slash {
            let line = NSBezierPath()
            line.move(to: .init(x: s * 0.12, y: s * 0.88))
            line.line(to: .init(x: s * 0.88, y: s * 0.12))
            line.lineCapStyle = .round
            line.lineWidth = s * 0.16
            NSColor.black.withAlphaComponent(0.6).setStroke()
            line.stroke()
            line.lineWidth = s * 0.09
            color.setStroke()
            line.stroke()
        }
    }
}

// macOS .icns
let iconset = FileManager.default.temporaryDirectory.appendingPathComponent("AppIcon.iconset")
try? FileManager.default.removeItem(at: iconset)
try FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for base in [16, 32, 128, 256, 512] {
    try png(base, appIcon).write(to: iconset.appendingPathComponent("icon_\(base)x\(base).png"))
    try png(base * 2, appIcon).write(to: iconset.appendingPathComponent("icon_\(base)x\(base)@2x.png"))
}
let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", root.appendingPathComponent("Resources/AppIcon.icns").path]
try iconutil.run()
iconutil.waitUntilExit()
try FileManager.default.copyItem(at: root.appendingPathComponent("Resources/AppIcon.icns"),
                                 to: winIcons.appendingPathComponent("icon.icns.tmp"))
try? FileManager.default.removeItem(at: winIcons.appendingPathComponent("icon.icns"))
try FileManager.default.moveItem(at: winIcons.appendingPathComponent("icon.icns.tmp"), to: winIcons.appendingPathComponent("icon.icns"))

// Windows / Tauri PNGs
for (name, size) in [("32x32.png", 32), ("128x128.png", 128), ("128x128@2x.png", 256), ("icon.png", 1024)] {
    try png(size, appIcon).write(to: winIcons.appendingPathComponent(name))
}

// .ico with embedded PNGs (supported since Windows Vista)
let icoSizes = [16, 24, 32, 48, 64, 128, 256]
let images = icoSizes.map { png($0, appIcon) }
var ico = Data([0, 0, 1, 0, UInt8(icoSizes.count), 0])
var offset = 6 + 16 * icoSizes.count
for (size, data) in zip(icoSizes, images) {
    let dim = UInt8(size == 256 ? 0 : size)
    ico += [dim, dim, 0, 0, 1, 0, 32, 0]
    ico += withUnsafeBytes(of: UInt32(data.count).littleEndian) { Data($0) }
    ico += withUnsafeBytes(of: UInt32(offset).littleEndian) { Data($0) }
    offset += data.count
}
images.forEach { ico += $0 }
try ico.write(to: winIcons.appendingPathComponent("icon.ico"))

// Tray icons per status (same colours as the macOS slots)
let tray: [(String, NSColor, Bool)] = [
    ("tray-on.png", NSColor(red: 0.20, green: 0.78, blue: 0.35, alpha: 1), false),
    ("tray-off.png", NSColor(red: 1.00, green: 0.23, blue: 0.19, alpha: 1), true),
    ("tray-possible.png", NSColor(red: 1.00, green: 0.80, blue: 0.00, alpha: 1), false),
    ("tray-unknown.png", NSColor(white: 0.62, alpha: 1), false),
]
for (name, color, slash) in tray {
    try png(32, trayIcon(color, slash: slash)).write(to: winIcons.appendingPathComponent(name))
}
print("icons written")
