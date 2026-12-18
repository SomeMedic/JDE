// Regenerate the Finder artwork from JDE's own Station layers. Run from repository root:
// swift port/installer/render.swift [output directory]
import AppKit

let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
let sky = root.appendingPathComponent("port/preview/sky")
let out = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "port/installer", isDirectory: true)
let canvas = NSSize(width: 760, height: 460)
let frames = try Data(contentsOf: sky.appendingPathComponent("traveller.frames"), options: .mappedIfSafe)
func traveller(_ frame: Int) -> NSImage {
    let offsets = frames.withUnsafeBytes { bytes in
        (frame...frame+1).map { Int(bytes.loadUnaligned(fromByteOffset: $0*4, as: UInt32.self)) }
    }
    return NSImage(data: frames[offsets[0]..<offsets[1]])!
}

func halo(_ file: String) throws -> CTFontDescriptor {
    let unzip = Process(), data = Pipe()
    unzip.executableURL = URL(fileURLWithPath: "/usr/bin/unzip")
    unzip.arguments = ["-p", "port/preview/Halo-Aurora-Pebble.zip", "fonts/JDEHalo\(file).ttf"]
    unzip.standardOutput = data
    try unzip.run()
    let bytes = data.fileHandleForReading.readDataToEndOfFile()
    unzip.waitUntilExit()
    return CTFontManagerCreateFontDescriptorFromData(bytes as CFData)!
}
let display = try halo("Display-Bold"), body = try halo("Sans-Medium")
func rgb(_ n: Int, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(n>>16)/255, green: CGFloat((n>>8)&255)/255, blue: CGFloat(n&255)/255, alpha: a)
}

func draw(_ c: CGContext) {
    func layer(_ name: String, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ opacity: CGFloat = 1) {
        let image = name == "vesper" ? traveller(281) : NSImage(contentsOf: sky.appendingPathComponent(name + ".webp"))!
        image.draw(in: NSRect(x:x, y:y, width:w, height:h), from:.zero, operation:.sourceOver, fraction:opacity, respectFlipped:true, hints:nil)
    }
    func label(_ text: String, _ y: CGFloat, _ size: CGFloat, _ color: Int, _ weight: CTFontDescriptor, _ spacing: CGFloat = 0) {
        let font = CTFontCreateWithFontDescriptor(weight, size, nil) as NSFont
        let line = NSAttributedString(string:text, attributes:[.font:font, .foregroundColor:rgb(color), .kern: spacing])
        line.draw(at: NSPoint(x:(canvas.width-line.size().width)/2, y:y-line.size().height/2))
    }
    func light(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat, _ color: Int, _ a: CGFloat) {
        let gradient = NSGradient(starting:rgb(color,a), ending:rgb(color,0))!
        gradient.draw(fromCenter:NSPoint(x:x,y:y), radius:0, toCenter:NSPoint(x:x,y:y), radius:r, options:[])
    }
    rgb(0x0d152d).setFill()
    NSRect(origin:.zero, size:canvas).fill()
    layer("sky",0,-8,760,475)
    light(118,55,320,0x345ebd,0.28)
    light(615,398,360,0x9652b6,0.35)
    light(380,525,300,0x40b8be,0.47)
    layer("day",0,200,760,260)
    layer("orbit",0,321,760,91)
    layer("ridge",-135,207,1030,258)
    layer("rings",546,-7,179,127)
    layer("moon",46,307,37,37)
    layer("comet",36,-9,197,131,0.9)
    layer("mint",202,25,48,48)
    layer("gold",713,123,36,36)
    layer("mint",660,300,39,39)
    layer("gold",81,140,27,27)
    for (x,color) in [(190,0x51f9cb),(570,0x81baff)] {
        let mid = CGFloat(x)
        light(mid,220,101,color,0.16)
        c.setStrokeColor(rgb(color,0.22).cgColor)
        c.setLineWidth(1)
        c.addArc(center: CGPoint(x:mid,y:224), radius:71, startAngle:.pi*0.8, endAngle:.pi*2.2, clockwise:false)
        c.strokePath()
        // Finder draws black labels on custom backgrounds, even in dark mode.
        let plate = NSBezierPath(roundedRect:NSRect(x:mid-75,y:283,width:150,height:32), xRadius:16, yRadius:16)
        rgb(0xdce9ff,0.82).setFill()
        plate.fill()
    }
    let mint = rgb(0x8bf6d7)
    c.saveGState()
    c.setLineCap(.round)
    c.setLineJoin(.round)
    c.setStrokeColor(mint.cgColor)
    c.setLineWidth(3.2)
    c.setLineDash(phase:0, lengths:[2,8])
    c.move(to:CGPoint(x:288,y:226))
    c.addCurve(to:CGPoint(x:436,y:226), control1:CGPoint(x:327,y:253), control2:CGPoint(x:395,y:192))
    c.strokePath()
    c.setLineDash(phase:0,lengths:[])
    c.move(to:CGPoint(x:444,y:228))
    c.addLine(to:CGPoint(x:473,y:228))
    c.move(to:CGPoint(x:463,y:218))
    c.addLine(to:CGPoint(x:473,y:228))
    c.addLine(to:CGPoint(x:463,y:238))
    c.strokePath()
    c.restoreGState()
    layer("vesper",306,95,148,148)
    label("JDE",53,48,0xf5f9ff,display,1)
    label("Next step ahead of IDE",90,15,0x9debdc,body,0.15)
}

let image = NSImage(size:canvas)
for scale in 1...2 {
    let rep = NSBitmapImageRep(bitmapDataPlanes:nil, pixelsWide:760*scale, pixelsHigh:460*scale,
        bitsPerSample:8, samplesPerPixel:4, hasAlpha:true, isPlanar:false, colorSpaceName:.deviceRGB, bytesPerRow:0, bitsPerPixel:0)!
    rep.size = canvas
    NSGraphicsContext.saveGraphicsState()
    let g = NSGraphicsContext(bitmapImageRep:rep)!
    let ctx = g.cgContext
    ctx.translateBy(x:0,y:canvas.height)
    ctx.scaleBy(x:1,y:-1)
    NSGraphicsContext.current = NSGraphicsContext(cgContext:ctx, flipped:true)
    ctx.interpolationQuality = .high
    draw(ctx)
    NSGraphicsContext.restoreGraphicsState()
    image.addRepresentation(rep)
    if CommandLine.arguments.count > 1 {
        try rep.representation(using:.png,properties:[:])!.write(to:out.appendingPathComponent("art-\(scale).png"))
    }
}
try image.tiffRepresentation(using:.lzw,factor:1)!.write(to:out.appendingPathComponent("background.tiff"))
