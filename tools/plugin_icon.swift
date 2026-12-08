// Draws the FM-1 Tether application's icon and writes it as a 1024 px PNG:
//   swift tools/plugin_icon.swift out.png
// tools/plugin_icon.sh makes crates/fm1-plugin/wrap/FM-1-Tether.icns of it.
// The picture: a small synth (a screen with an FM wave, a row of keys) on its cable.
import AppKit

let size = 1024
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8,
                           samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                           bytesPerRow: 0, bitsPerPixel: 0)!
let gc = NSGraphicsContext(bitmapImageRep: rep)!
NSGraphicsContext.current = gc
let c = gc.cgContext
func rgb(_ hex: UInt32, _ a: CGFloat = 1) -> CGColor {
    CGColor(red: CGFloat((hex >> 16) & 255) / 255, green: CGFloat((hex >> 8) & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: a)
}
func round(_ r: CGRect, _ radius: CGFloat) -> CGPath { CGPath(roundedRect: r, cornerWidth: radius, cornerHeight: radius, transform: nil) }
let amber: UInt32 = 0xffad1f

// the body: macOS's rounded square, 824 px in the 1024 px canvas
let body = CGRect(x: 100, y: 100, width: 824, height: 824)
c.saveGState()
c.setShadow(offset: CGSize(width: 0, height: -10), blur: 24, color: rgb(0x000000, 0.35))
c.addPath(round(body, 186)); c.setFillColor(rgb(0x1b1e23)); c.fillPath()
c.restoreGState()
c.saveGState()
c.addPath(round(body, 186)); c.clip()
let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [rgb(0x363b44), rgb(0x16181c)] as CFArray, locations: [0, 1])!
c.drawLinearGradient(grad, start: CGPoint(x: 0, y: 924), end: CGPoint(x: 0, y: 100), options: [])

// the cable, from the bottom edge up to the synth
c.setStrokeColor(rgb(amber)); c.setLineWidth(30); c.setLineCap(.round)
c.move(to: CGPoint(x: 512, y: 90))
c.addCurve(to: CGPoint(x: 512, y: 262), control1: CGPoint(x: 512, y: 150), control2: CGPoint(x: 512, y: 200))
c.strokePath()
c.addPath(round(CGRect(x: 462, y: 226, width: 100, height: 60), 16)); c.setFillColor(rgb(amber)); c.fillPath()
c.restoreGState()

// the screen, with an FM wave
let screen = CGRect(x: 222, y: 560, width: 580, height: 250)
c.addPath(round(screen, 40)); c.setFillColor(rgb(0x07090b)); c.fillPath()
c.addPath(round(screen, 40)); c.setStrokeColor(rgb(0x000000, 0.6)); c.setLineWidth(6); c.strokePath()
c.saveGState()
c.addPath(round(screen.insetBy(dx: 30, dy: 26), 20)); c.clip()
c.setStrokeColor(rgb(amber)); c.setLineWidth(26); c.setLineCap(.round); c.setLineJoin(.round)
let x0 = screen.minX + 56, x1 = screen.maxX - 56, mid = screen.midY, amp: CGFloat = 70
for i in 0...400 {
    let t = CGFloat(i) / 400
    let ph = t * 2 * .pi * 2
    let y = mid + amp * sin(ph + 1.6 * sin(2 * ph))
    let p = CGPoint(x: x0 + (x1 - x0) * t, y: y)
    if i == 0 { c.move(to: p) } else { c.addLine(to: p) }
}
c.strokePath()
c.restoreGState()

// the keys: seven white, five black
let keys = CGRect(x: 222, y: 300, width: 580, height: 210)
let gap: CGFloat = 12, w = (keys.width - gap * 6) / 7
for i in 0..<7 {
    let r = CGRect(x: keys.minX + CGFloat(i) * (w + gap), y: keys.minY, width: w, height: keys.height)
    c.addPath(round(r, 16)); c.setFillColor(rgb(0xf1eee6)); c.fillPath()
}
for i in [0, 1, 3, 4, 5] {
    let cx = keys.minX + CGFloat(i + 1) * (w + gap) - gap / 2
    let r = CGRect(x: cx - 24, y: keys.minY + 86, width: 48, height: keys.height - 86 + 4)
    c.addPath(round(r, 12)); c.setFillColor(rgb(0x16181c)); c.fillPath()
}

gc.flushGraphics()
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
