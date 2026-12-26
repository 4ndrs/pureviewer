// Throwaway #229. Which gallery outline works with and without a macOS shadow?
// Run from the checkout with swift src/outline.prototype.swift [0|1|2|3] [--no-shadow]
// 0–3 choose the outline. S toggles the shadow. Click to open or return.
import AppKit
import ImageIO

let checking = CommandLine.arguments.contains("--check")
let names = ["No Outline", "Original White · 1 pt", "Dark · 1 px", "Dark + Pale · 1 px Each"]

final class Preview: NSWindow {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    let grid = Gallery()
    let options = NSMenu(title: "Gallery")
    var shadowEnabled = !CommandLine.arguments.contains("--no-shadow")
    var mode = CommandLine.arguments.dropFirst().compactMap { Int($0) }.first(where: { names.indices.contains($0) }) ?? 1

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 806, height: 684),
                   styleMask: [.borderless, .resizable], backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        isRestorable = false
        isOpaque = false
        backgroundColor = .clear
        minSize = NSSize(width: 350, height: 240)
        contentView = grid
        center()
        options.autoenablesItems = false
        for (i, label) in (names + ["System Window Shadow"]).enumerated() {
            if i == 4 { options.addItem(.separator()) }
            let item = options.addItem(withTitle: label, action: #selector(choose(_:)),
                                       keyEquivalent: i == 4 ? "s" : String(i))
            item.target = self
            item.tag = i
            item.keyEquivalentModifierMask = []
        }
        show()
    }

    @objc func choose(_ sender: NSMenuItem) {
        guard grid.image == nil else { return }
        if sender.tag == 4 { shadowEnabled.toggle() } else { mode = sender.tag }
        show()
    }

    func show(_ image: Int? = nil) {
        grid.image = image
        grid.outline = image == nil ? mode : 0
        hasShadow = image == nil && shadowEnabled
        for item in options.items where !item.isSeparatorItem {
            item.isEnabled = image == nil
            let marked = item.tag == 4 ? hasShadow : item.tag == grid.outline
            item.state = marked ? .on : .off
        }
        grid.needsDisplay = true
        makeFirstResponder(grid)
        print("image=\(image.map(String.init) ?? "none") outline=\(grid.outline) shadow=\(hasShadow) frame=\(frame)")
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown {
            let key = event.charactersIgnoringModifiers?.lowercased()
            if event.modifierFlags.contains(.command) && ["w","q"].contains(key ?? "") {
                close()
                return
            }
            if grid.image != nil {
                if key == "g" || event.keyCode == 53 || event.keyCode == 36 { show() }
                return
            }
            if event.keyCode == 36 { show(0); return }
            if let item = options.items.first(where: { !$0.isSeparatorItem && $0.keyEquivalent == key }) {
                choose(item)
                return
            }
        }
        super.sendEvent(event)
    }
}

final class Gallery: NSView {
    override var acceptsFirstResponder: Bool { true }
    var outline = 1
    var image: Int?
    let tiles: [NSImage] = {
        let url = URL(fileURLWithPath: "assets/gallery-still.webp")
        let sheet = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
        return (0..<35).map { n in
            let crop = CGRect(x: 116 + n % 7 * 256, y: 80 + n / 7 * 256, width: 248, height: 248)
            return NSImage(cgImage: sheet.cropping(to: crop)!, size: crop.size)
        }
    }()
    var handle: NSRect { NSRect(x: bounds.midX - 56, y: bounds.maxY - 34, width: 112, height: 26) }
    var cross: NSRect { NSRect(x: bounds.maxX - 40, y: bounds.maxY - 40, width: 30, height: 30) }
    var cells: [(Int, NSRect)] {
        let columns = max(1, Int((bounds.width / 128).rounded()))
        let gap: CGFloat = 4
        var pitch = (bounds.width + gap) / CGFloat(columns)
        let rows = Int(ceil(bounds.height / pitch))
        // If a resize puts the bottom edge in a gutter, let the right edge
        // clip the last column a little so the tiles remain square.
        pitch = max(pitch, (bounds.height + gap) / CGFloat(rows))
        return (0..<(columns * rows)).map { i in
            let x = CGFloat(i % columns) * pitch
            let y = bounds.height - CGFloat(i / columns) * pitch
            let side = pitch - gap
            return (i % tiles.count, NSRect(x: x, y: y - side, width: side, height: side))
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.clear.setFill()
        bounds.fill(using: .copy)
        if let image {
            let size = min(bounds.width, bounds.height)
            tiles[image].draw(in: NSRect(x: bounds.midX - size / 2, y: bounds.midY - size / 2,
                                        width: size, height: size))
            return
        }
        let corner: CGFloat = 14
        NSBezierPath(roundedRect: bounds, xRadius: corner, yRadius: corner).addClip()
        NSColor(white: 0.075, alpha: 1).setFill()
        bounds.fill()
        for (index, rect) in cells { tiles[index].draw(in: rect) }
        NSColor(white: 0.05, alpha: 0.68).setFill()
        NSBezierPath(roundedRect: handle, xRadius: 13, yRadius: 13).fill()
        NSBezierPath(ovalIn: cross).fill()
        NSColor.white.setFill()
        NSBezierPath(roundedRect: handle.insetBy(dx: 25, dy: 11), xRadius: 2, yRadius: 2).fill()
        NSColor.white.setStroke()
        let x = NSBezierPath()
        x.lineWidth = 1.8
        x.lineCapStyle = .round
        for sign: CGFloat in [-1, 1] {
            x.move(to: NSPoint(x: cross.midX - 5, y: cross.midY + sign * 5))
            x.line(to: NSPoint(x: cross.midX + 5, y: cross.midY - sign * 5))
        }
        x.stroke()

        let pixel = 1 / (window?.backingScaleFactor ?? 1)
        func stroke(_ color: NSColor, width: CGFloat, inset: CGFloat) {
            let path = NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset),
                                    xRadius: corner, yRadius: corner)
            path.lineWidth = width
            color.setStroke()
            path.stroke()
        }
        switch outline {
        case 1:
            stroke(.white.withAlphaComponent(0.42), width: 1, inset: 0.5)
        case 2, 3:
            stroke(.black.withAlphaComponent(0.40), width: pixel, inset: pixel / 2)
            if outline == 3 {
                stroke(.white.withAlphaComponent(0.42), width: pixel, inset: 1.5 * pixel)
            }
        default: break
        }
    }

    override func mouseDown(with event: NSEvent) {
        guard let preview = window as? Preview else { return }
        let point = convert(event.locationInWindow, from: nil)
        if image != nil { preview.show(); return }
        if cross.contains(point) { preview.close(); return }
        if handle.contains(point) { preview.performDrag(with: event); return }
        if let tile = cells.first(where: { $0.1.contains(point) }) { preview.show(tile.0) }
    }
}

final class Delegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

let app = NSApplication.shared
let delegate = Delegate()
app.delegate = delegate
app.setActivationPolicy(checking ? .prohibited : .regular)
NSWindow.allowsAutomaticWindowTabbing = false
let window = Preview()
if checking {
    let grid = window.grid
    let frame = window.frame
    let cells = grid.cells.map { $0.1 }
    precondition(cells.count == 36 && cells.allSatisfy { $0.size == NSSize(width: 131, height: 131) })
    precondition(cells.first!.minX == 0 && cells.first!.maxY == 684)
    precondition(cells.last!.maxX == 806 && cells.last!.minY == -122)
    precondition(cells[1].minX - cells[0].maxX == 4 && cells[0].minY - cells[6].maxY == 4)
    func render() -> NSBitmapImageRep {
        let rep = grid.bitmapImageRepForCachingDisplay(in: grid.bounds)!
        grid.cacheDisplay(in: grid.bounds, to: rep)
        return rep
    }
    for shadow in [true, false] {
        var edges = [[CGFloat]]()
        if shadow != window.shadowEnabled { window.choose(window.options.item(withTag: 4)!) }
        for mode in names.indices {
            window.choose(window.options.item(withTag: mode)!)
            precondition(window.options.item(withTag: mode)!.state == .on)
            precondition((window.options.item(withTag: 4)!.state == .on) == shadow)
            precondition(window.hasShadow == shadow && grid.outline == mode)
            let bitmap = render()
            edges.append((0..<3).map { x in
                bitmap.colorAt(x: x, y: bitmap.pixelsHigh / 2)!.usingColorSpace(.deviceGray)!.whiteComponent
            })
            window.show(3)
            let clean = render()
            precondition(clean.colorAt(x: 0, y: clean.pixelsHigh / 2)!.alphaComponent == 0)
            precondition(!window.hasShadow && grid.outline == 0 && grid.image == 3)
            window.show()
            precondition(window.hasShadow == shadow && grid.outline == mode && grid.image == nil)
            precondition(window.frame == frame && !window.isVisible && window.toolbar == nil)
            precondition(window.styleMask == [.borderless, .resizable])
        }
        print("Left edge luminance across 3 pixels:", edges)
        precondition(edges[1][0] > edges[0][0] && edges[2][0] < edges[0][0])
        precondition(edges[3][0] == edges[2][0] && edges[3][1] > edges[2][1])
        precondition(edges[2][1] == edges[0][1] && edges[3][2] == edges[0][2])
    }
    print("All 8 combinations passed. Last row shows 9 pt of 131 pt square tiles.")
} else {
    let menu = NSMenu()
    let main = NSMenu()
    menu.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = main
    main.addItem(withTitle: "Quit Preview", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
    menu.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = window.options
    app.mainMenu = menu
    window.makeKeyAndOrderFront(nil)
    app.activate()
    app.run()
}
