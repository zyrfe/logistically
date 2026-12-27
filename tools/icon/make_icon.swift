// Makes the game's icon, assets/icon.icns, from tools/icon/artwork.png:
//
//   swift tools/icon/make_icon.swift
//
// Run it from the project's folder. The artwork is square and fills its canvas; this gives
// it the shape macOS icons have: a tile of 824 in a canvas of 1024, with continuous
// corners and a soft shadow under it. The small sizes show only the front of the
// engine, since the whole of it is a blur at 16 or 32 points.
import AppKit
import SwiftUI

let canvas: CGFloat = 1024
let tile = CGRect(x: 100, y: 100, width: 824, height: 824)
let corner: CGFloat = 185.4
/// The part of the artwork shown small, as fractions of it from its top left.
let front = CGRect(x: 0.36, y: 0.03, width: 0.48, height: 0.48)
/// The largest size, in pixels, that shows only the front.
let small = 64

let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
guard let art = NSImage(contentsOf: root.appendingPathComponent("tools/icon/artwork.png"))?
    .cgImage(forProposedRect: nil, context: nil, hints: nil)
else { fatalError("no tools/icon/artwork.png here: run this from the project's folder") }
let side = CGFloat(art.width)
let close = art.cropping(to: CGRect(
    x: front.minX * side, y: front.minY * side, width: front.width * side, height: front.height * side))!

func draw(_ pixels: Int) -> Data {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let context = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let scale = CGFloat(pixels) / canvas
    context.scaleBy(x: scale, y: scale)
    context.interpolationQuality = .high
    let shape = RoundedRectangle(cornerRadius: corner, style: .continuous).path(in: tile).cgPath

    // A shadow is measured in pixels, whatever the scale.
    context.saveGState()
    context.setShadow(
        offset: CGSize(width: 0, height: -10 * scale), blur: 24 * scale,
        color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.35))
    context.addPath(shape)
    context.setFillColor(CGColor(srgbRed: 0.1, green: 0.1, blue: 0.1, alpha: 1))
    context.fillPath()
    context.restoreGState()

    context.addPath(shape)
    context.clip()
    context.draw(pixels <= small ? close : art, in: tile)
    // A thin light edge inside the tile, strongest at the top.
    context.addPath(shape)
    context.setLineWidth(6)
    context.replacePathWithStrokedPath()
    context.clip()
    let light = [0.45, 0.08].map { CGColor(srgbRed: 1, green: 1, blue: 1, alpha: $0) }
    context.drawLinearGradient(
        CGGradient(colorsSpace: space, colors: light as CFArray, locations: [0, 1])!,
        start: CGPoint(x: 0, y: tile.maxY), end: CGPoint(x: 0, y: tile.minY), options: [])
    return NSBitmapImageRep(cgImage: context.makeImage()!).representation(using: .png, properties: [:])!
}

let set = FileManager.default.temporaryDirectory
    .appendingPathComponent("logistically-\(ProcessInfo.processInfo.processIdentifier).iconset")
try FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
defer { try? FileManager.default.removeItem(at: set) }
for points in [16, 32, 128, 256, 512] {
    for (scale, mark) in [(1, ""), (2, "@2x")] {
        try draw(points * scale).write(to: set.appendingPathComponent("icon_\(points)x\(points)\(mark).png"))
    }
}
let pack = Process()
pack.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
pack.arguments = ["-c", "icns", set.path, "-o", root.appendingPathComponent("assets/icon.icns").path]
try pack.run()
pack.waitUntilExit()
guard pack.terminationStatus == 0 else { fatalError("iconutil could not make the icon") }
print("assets/icon.icns")
