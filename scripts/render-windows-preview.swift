// Renders windows/src/index.html (the Windows popover frontend) in WebKit with preview data,
// framed like the macOS screenshots. Usage:
//   swift scripts/render-windows-preview.swift <preview.json> <out.png>
import AppKit
import WebKit

let args = CommandLine.arguments
let root = URL(fileURLWithPath: args[0]).deletingLastPathComponent().deletingLastPathComponent()
let json = try String(contentsOfFile: args[1], encoding: .utf8)
let output = URL(fileURLWithPath: args[2])

final class Loader: NSObject, WKNavigationDelegate {
    var done = false
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { done = true }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let config = WKWebViewConfiguration()
config.userContentController.addUserScript(WKUserScript(
    source: "window.SVITLO_PREVIEW = \(json);", injectionTime: .atDocumentStart, forMainFrameOnly: true))
let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 360, height: 900), configuration: config)
web.appearance = NSAppearance(named: .aqua)
let window = NSWindow(contentRect: web.frame, styleMask: .borderless, backing: .buffered, defer: false)
window.contentView = web
let loader = Loader()
web.navigationDelegate = loader
let page = root.appendingPathComponent("windows/src/index.html")
web.loadFileURL(page, allowingReadAccessTo: page.deletingLastPathComponent())
while !loader.done { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
RunLoop.main.run(until: Date().addingTimeInterval(0.5))

var height: CGFloat = 0
web.evaluateJavaScript("Math.ceil(document.getElementById('app').getBoundingClientRect().height)") { r, _ in
    height = CGFloat((r as? NSNumber)?.doubleValue ?? 700)
}
while height == 0 { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }

let snapConfig = WKSnapshotConfiguration()
snapConfig.rect = CGRect(x: 0, y: 0, width: 360, height: height)
var shot: NSImage?
web.takeSnapshot(with: snapConfig) { image, _ in shot = image }
while shot == nil { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }

// Frame: Windows 11-like wallpaper, rounded window with shadow, 2x pixels.
let pad: CGFloat = 32, scale: CGFloat = 2
let size = CGSize(width: 360 + pad * 2, height: height + pad * 2)
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale),
                           bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                           colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
rep.size = size
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
NSGradient(colors: [NSColor(red: 0.55, green: 0.75, blue: 0.95, alpha: 1), NSColor(red: 0.25, green: 0.45, blue: 0.85, alpha: 1)])!
    .draw(in: CGRect(origin: .zero, size: size), angle: -60)
let frame = CGRect(x: pad, y: pad, width: 360, height: height)
let shape = NSBezierPath(roundedRect: frame, xRadius: 8, yRadius: 8) // Windows 11 window corners
NSGraphicsContext.saveGraphicsState()
let shadow = NSShadow()
shadow.shadowColor = .black.withAlphaComponent(0.3)
shadow.shadowBlurRadius = 18
shadow.shadowOffset = CGSize(width: 0, height: -8)
shadow.set()
NSColor.white.setFill()
shape.fill()
NSGraphicsContext.restoreGraphicsState()
shape.addClip()
shot!.draw(in: frame)
NSGraphicsContext.restoreGraphicsState()
try rep.representation(using: .png, properties: [:])!.write(to: output)
print("wrote \(output.path)")
