// Draws the app icons into assets/. Usage: swift scripts/icon.swift
import AppKit
import CoreGraphics

struct Look {
    let name: String
    let top: Int, bottom: Int, from: Int, to: Int
    let edge: CGFloat
    var grid = false
}

let looks = [
    Look(name: "Murmure", top: 0x26252A, bottom: 0x151417, from: 0xF2EFE7, to: 0xD9774F, edge: 0.10),
    Look(name: "MurmureLight", top: 0xFBFAF6, bottom: 0xF2EFE7, from: 0x151417, to: 0xC4623F, edge: -0.07),
    Look(name: "MurmureDev", top: 0x4D68FF, bottom: 0x2033D0, from: 0xFFFFFF, to: 0xFFFFFF, edge: 0.16, grid: true),
]

let space = CGColorSpace(name: CGColorSpace.sRGB)!
let assets = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent().appendingPathComponent("../assets")

func color(_ hex: Int, _ a: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 255) / 255, green: CGFloat((hex >> 8) & 255) / 255, blue: CGFloat(hex & 255) / 255,
        alpha: a)
}

// The icon body is the 824 pt square centred in a 1024 pt canvas; the mark is laid out in units of that square.
func at(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: 100 + 824 * x, y: 100 + 824 * y) }

func squircle() -> CGPath {
    let path = CGMutablePath()
    for i in 0..<720 {
        let t = Double(i) / 720 * 2 * .pi
        let c = cos(t), s = sin(t)
        let point = CGPoint(x: 512 + 412 * copysign(pow(abs(c), 0.4), c), y: 512 + 412 * copysign(pow(abs(s), 0.4), s))
        if i == 0 { path.move(to: point) } else { path.addLine(to: point) }
    }
    path.closeSubpath()
    return path
}

// An M whose last stroke settles into a calm line. Small sizes get fewer turns and a heavier stroke.
func mark(_ pixels: Int) -> (points: [(Double, Double)], width: Double) {
    switch pixels {
    case ...16:
        return ([(0.14, 0.72), (0.25, 0.29), (0.36, 0.58), (0.47, 0.29), (0.60, 0.67), (0.72, 0.50), (0.87, 0.50)], 0.110)
    case ...32:
        return (
            [(0.14, 0.71), (0.235, 0.29), (0.325, 0.57), (0.415, 0.29), (0.515, 0.68), (0.60, 0.45), (0.69, 0.53), (0.86, 0.50)],
            0.078
        )
    default:
        return (
            [
                (0.150, 0.690), (0.228, 0.305), (0.306, 0.560), (0.384, 0.305), (0.468, 0.665), (0.537, 0.450),
                (0.600, 0.548), (0.670, 0.488), (0.752, 0.512), (0.850, 0.498),
            ], pixels <= 64 ? 0.058 : 0.044
        )
    }
}

func curve(_ points: [(Double, Double)]) -> CGPath {
    let path = CGMutablePath()
    path.move(to: at(points[0].0, points[0].1))
    for i in 0..<points.count - 1 {
        let a = points[max(i - 1, 0)], b = points[i], c = points[i + 1], d = points[min(i + 2, points.count - 1)]
        let k = 0.21
        path.addCurve(
            to: at(c.0, c.1), control1: at(b.0 + (c.0 - a.0) * k, b.1 + (c.1 - a.1) * k),
            control2: at(c.0 - (d.0 - b.0) * k, c.1 - (d.1 - b.1) * k))
    }
    return path
}

func draw(_ look: Look, _ pixels: Int) -> Data {
    let ctx = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let scale = CGFloat(pixels) / 1024
    ctx.translateBy(x: 0, y: CGFloat(pixels))
    ctx.scaleBy(x: scale, y: -scale)
    let body = squircle()

    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14 * scale), blur: 30 * scale, color: color(0, 0.30))
    ctx.addPath(body)
    ctx.setFillColor(color(look.bottom))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(body)
    ctx.clip()
    let fill = CGGradient(colorsSpace: space, colors: [color(look.top), color(look.bottom)] as CFArray, locations: [0, 1])!
    ctx.drawLinearGradient(fill, start: at(0.5, 0), end: at(0.5, 1), options: [])
    if look.grid && pixels >= 64 {
        ctx.setStrokeColor(color(0xFFFFFF, 0.16))
        ctx.setLineWidth(pixels >= 256 ? 3 : 6)
        for i in 1..<8 {
            ctx.move(to: at(Double(i) / 8, 0))
            ctx.addLine(to: at(Double(i) / 8, 1))
            ctx.move(to: at(0, Double(i) / 8))
            ctx.addLine(to: at(1, Double(i) / 8))
        }
        ctx.strokePath()
    }
    let (points, width) = mark(pixels)
    ctx.addPath(curve(points))
    ctx.setLineWidth(824 * width)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.replacePathWithStrokedPath()
    ctx.clip()
    let ink = CGGradient(colorsSpace: space, colors: [color(look.from), color(look.to)] as CFArray, locations: [0.44, 0.68])!
    ctx.drawLinearGradient(
        ink, start: at(0.15, 0.5), end: at(0.85, 0.5), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    ctx.restoreGState()

    ctx.addPath(body)
    ctx.setStrokeColor(look.edge > 0 ? color(0xFFFFFF, look.edge) : color(0, -look.edge))
    ctx.setLineWidth(2)
    ctx.strokePath()
    return NSBitmapImageRep(cgImage: ctx.makeImage()!).representation(using: .png, properties: [:])!
}

let files = FileManager.default
for look in looks {
    let set = files.temporaryDirectory.appendingPathComponent("\(look.name).iconset")
    try? files.removeItem(at: set)
    try! files.createDirectory(at: set, withIntermediateDirectories: true)
    for points in [16, 32, 128, 256, 512] {
        try! draw(look, points).write(to: set.appendingPathComponent("icon_\(points)x\(points).png"))
        try! draw(look, points * 2).write(to: set.appendingPathComponent("icon_\(points)x\(points)@2x.png"))
    }
    let pack = Process()
    pack.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
    pack.arguments = ["-c", "icns", "-o", assets.appendingPathComponent("\(look.name).icns").path, set.path]
    try! pack.run()
    pack.waitUntilExit()
    try? files.removeItem(at: set)
}
try! draw(looks[0], 512).write(to: assets.appendingPathComponent("../docs/icon-dark.png"))
try! draw(looks[1], 512).write(to: assets.appendingPathComponent("../docs/icon-light.png"))
