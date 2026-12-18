import AppKit

// Build-time only. Keep the three books legible even in the Dock's small size.
let iconset = URL(fileURLWithPath: CommandLine.arguments[1])
for base in [16, 32, 128, 256, 512] {
    for factor in [1, 2] {
        let pixels = base * factor
        guard let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
              let context = NSGraphicsContext(bitmapImageRep: bitmap) else { fatalError("bitmap") }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        let canvas = context.cgContext
        let unit = CGFloat(pixels) / 128
        canvas.scaleBy(x: unit, y: unit)
        NSColor(calibratedRed: 0.105, green: 0.107, blue: 0.125, alpha: 1).setFill()
        NSBezierPath(roundedRect: NSRect(x: 11, y: 11, width: 106, height: 106), xRadius: 24, yRadius: 24).fill()
        for x in [34, 53, 72] {
            canvas.saveGState()
            canvas.translateBy(x: CGFloat(x), y: 34)
            if x == 72 { canvas.rotate(by: 0.23) }
            NSColor.white.setStroke()
            let path = NSBezierPath(roundedRect: NSRect(x: 0, y: 0, width: 12, height: 58), xRadius: 3, yRadius: 3)
            path.lineWidth = 3
            path.move(to: NSPoint(x: 1, y: 12))
            path.line(to: NSPoint(x: 11, y: 12))
            path.stroke()
            canvas.restoreGState()
        }
        NSGraphicsContext.restoreGraphicsState()
        let name = "icon_\(base)x\(base)" + (factor == 2 ? "@2x" : "") + ".png"
        try bitmap.representation(using: .png, properties: [:])!.write(to: iconset.appendingPathComponent(name))
    }
}
