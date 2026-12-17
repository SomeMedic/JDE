// Build Finder documents from the same artwork that the editor uses.
// The app bundle is still in staging here. No icon cache or installed app is touched.
import AppKit

struct Aurora: Decodable {
    struct Definition: Decodable { let iconPath: String }
    let iconDefinitions: [String: Definition]
}

enum IconError: Error {
    case missingArtwork(String), renderFailed(Int), encodeFailed(String)
}

// Draw a folded page in the Moon Dust palette. Keep more room for the glyph at
// Finder's small list sizes, where the edge highlight would only blur the page.
func drawPage(_ context: CGContext, small: Bool) {
    let page = CGMutablePath()
    page.move(to: CGPoint(x: 18, y: 17))
    page.addQuadCurve(to: CGPoint(x: 30, y: 5), control: CGPoint(x: 18, y: 5))
    page.addLine(to: CGPoint(x: 98, y: 5))
    page.addQuadCurve(to: CGPoint(x: 110, y: 17), control: CGPoint(x: 110, y: 5))
    page.addLine(to: CGPoint(x: 110, y: 96))
    page.addLine(to: CGPoint(x: 83, y: 123))
    page.addLine(to: CGPoint(x: 30, y: 123))
    page.addQuadCurve(to: CGPoint(x: 18, y: 111), control: CGPoint(x: 18, y: 123))
    page.closeSubpath()
    context.saveGState()
    context.addPath(page)
    context.clip()
    context.setFillColor(red: 0.17, green: 0.20, blue: 0.26, alpha: 1)
    context.fill(CGRect(x: 0, y: 0, width: 128, height: 128))
    context.move(to: CGPoint(x: 83, y: 123))
    context.addLine(to: CGPoint(x: 83, y: 104))
    context.addQuadCurve(to: CGPoint(x: 91, y: 96), control: CGPoint(x: 83, y: 96))
    context.addLine(to: CGPoint(x: 110, y: 96))
    context.setFillColor(red: 0.62, green: 0.68, blue: 0.77, alpha: 1)
    context.fillPath()
    if !small {
        context.addPath(page)
        context.setStrokeColor(red: 1, green: 1, blue: 1, alpha: 0.23)
        context.setLineWidth(2)
        context.strokePath()
    }
    context.restoreGState()
}

func render(_ image: NSImage, pixels: Int, folder: Bool) throws -> Data {
    guard let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                                        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
          let graphics = NSGraphicsContext(bitmapImageRep: bitmap) else { throw IconError.renderFailed(pixels) }
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = graphics
    let scale = CGFloat(pixels) / 128
    let context = graphics.cgContext
    context.scaleBy(x: scale, y: scale)
    context.clear(CGRect(x: 0, y: 0, width: 128, height: 128))
    if !folder { drawPage(context, small: pixels <= 32) }
    let side: CGFloat = folder ? 124 : pixels <= 32 ? 88 : 76
    let y: CGFloat = folder ? 64 : 57
    image.draw(in: CGRect(x: 64 - side / 2, y: y - side / 2, width: side, height: side))
    guard let png = bitmap.representation(using: .png, properties: [:]) else { throw IconError.renderFailed(pixels) }
    return png
}

func build(resources: URL, names: [String]) throws {
    let icons = resources.appendingPathComponent("app/extensions/jde-design/icons")
    let manifest = try Data(contentsOf: icons.appendingPathComponent("aurora-icon-theme.json"))
    let theme = try JSONDecoder().decode(Aurora.self, from: manifest)
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".iconset")
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: directory) }
    for name in names {
        try autoreleasepool {
            let id = String(name.dropFirst(4).dropLast(5))
            guard name.range(of: "^JDE-[a-z0-9-]+[.]icns$", options: .regularExpression) != nil,
                  let path = theme.iconDefinitions[id]?.iconPath, path == "./aurora/\(id).svg" else {
                throw IconError.missingArtwork(name)
            }
            // Aurora's plain file already depicts a folded page. For an unknown
            // document place the JDE mark on the page instead of nesting two.
            let source = id == "file" ? icons.deletingLastPathComponent().appendingPathComponent("brand/Fusion.svg")
                                      : icons.appendingPathComponent(path)
            guard let image = NSImage(contentsOf: source) else { throw IconError.missingArtwork(name) }
            image.cacheMode = .never
            for size in [16, 32, 128, 256, 512] {
                for scale in [1, 2] {
                    let filename = "icon_\(size)x\(size)" + (scale == 2 ? "@2x" : "") + ".png"
                    let data = try render(image, pixels: size * scale, folder: id == "folder")
                    try data.write(to: directory.appendingPathComponent(filename))
                }
            }
            let pack = Process()
            pack.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
            pack.arguments = ["-c", "icns", "-o", resources.appendingPathComponent(name).path, directory.path]
            try pack.run()
            pack.waitUntilExit()
            guard pack.terminationStatus == 0 else { throw IconError.encodeFailed(name) }
        }
    }
}

do {
    try build(resources: URL(fileURLWithPath: CommandLine.arguments[1]), names: Array(CommandLine.arguments.dropFirst(2)))
} catch {
    fputs("JDE Finder icons: \(error)\n", stderr)
    exit(1)
}
