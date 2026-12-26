// Throwaway #229. Which controls belong above a full-bleed gallery?
// From the checkout: swift src/toolbar.prototype.swift [1|2|3|--check]
// 1 grip + close, 2 transparent title bar, 3 unified toolbar. Click to open/return.
import AppKit
import ImageIO

let checking = CommandLine.arguments.contains("--check")
let names = ["Grip and close", "Transparent title bar", "Unified toolbar"]

final class Preview: NSWindow, NSToolbarDelegate, NSSearchFieldDelegate {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    let grid = Gallery()
    let search = NSSearchToolbarItem(itemIdentifier: .init("sampleSearch"))
    let bar = NSToolbar(identifier: "Preview")
    var variant = 3

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 892, height: 636),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        isRestorable = false
        isOpaque = false
        backgroundColor = .clear
        minSize = NSSize(width: 350, height: 240)
        titleVisibility = .hidden
        titlebarAppearsTransparent = true
        titlebarSeparatorStyle = .none
        toolbarStyle = .unified
        contentView = grid
        bar.delegate = self
        bar.displayMode = .iconOnly
        search.label = "Search"
        search.searchField.placeholderString = "Search 01–35"
        search.searchField.delegate = self
        center()
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.flexibleSpace, search.itemIdentifier]
    }
    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }
    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier,
                 willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        id == search.itemIdentifier ? search : nil
    }
    func controlTextDidChange(_ notification: Notification) {
        grid.query = search.searchField.stringValue
        grid.needsDisplay = true
    }

    func show(_ mode: Int, image: Int? = nil) {
        let saved = frame
        variant = mode
        let gallery = image == nil
        let buttons = gallery && mode != 1
        let unified = gallery && mode == 3
        if !unified { toolbar = nil }
        if mode != 3 {
            grid.query = ""
            search.searchField.stringValue = ""
        }
        if !styleMask.contains(.fullScreen) {
            styleMask = buttons
                ? [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
                : [.borderless, .resizable]
        }
        if unified { toolbar = bar }
        title = "PureViewer · \(mode) · \(names[mode - 1])"
        let lights: [NSWindow.ButtonType] = [.closeButton, .miniaturizeButton, .zoomButton]
        for kind in lights { standardWindowButton(kind)?.isHidden = !buttons }
        hasShadow = gallery
        grid.image = image
        grid.grip = !buttons && gallery
        setFrame(saved, display: false)
        makeFirstResponder(grid)
        contentView?.superview?.layoutSubtreeIfNeeded()
        grid.needsDisplay = true
        let visible = lights.filter { standardWindowButton($0)?.isHidden == false }.count
        print("mode=\(mode) image=\(image.map(String.init) ?? "none") frame=\(frame) grid=\(grid.bounds) lights=\(visible) toolbar=\(toolbar != nil) grip=\(grid.grip) shadow=\(hasShadow)")
        if checking {
            precondition(grid.cells.first!.1.minX == 0 && grid.cells.first!.1.maxY == grid.bounds.height)
            precondition(grid.cells.last!.1.maxX == grid.bounds.width && grid.cells.last!.1.minY == 0)
            precondition(!isVisible && saved == frame && grid.bounds.size == saved.size)
            precondition(visible == (buttons ? 3 : 0) && unified == (toolbar != nil))
        }
    }

    @objc func selectMode(_ sender: NSMenuItem) { show(sender.tag) }
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown {
            let key = event.charactersIgnoringModifiers?.lowercased()
            if event.modifierFlags.contains(.command) && ["w","q"].contains(key ?? "") {
                close()
                return
            }
            if search.searchField.currentEditor() != nil {
                if event.keyCode == 53 {
                    search.searchField.stringValue = ""
                    grid.query = ""
                    grid.needsDisplay = true
                    search.endSearchInteraction()
                    makeFirstResponder(grid)
                    return
                }
                return super.sendEvent(event)
            }
            if grid.image != nil {
                if key == "g" || event.keyCode == 53 || event.keyCode == 36 { show(variant) }
                return
            }
            if let mode = Int(key ?? ""), (1...3).contains(mode) { show(mode); return }
            if event.keyCode == 123 { show((variant + 1) % 3 + 1); return }
            if event.keyCode == 124 { show(variant % 3 + 1); return }
            if event.keyCode == 36, let first = grid.matches.first { show(variant, image: first); return }
            if variant == 3 && (key == "/" || key == "f" && event.modifierFlags.contains(.command)) {
                search.beginSearchInteraction()
                return
            }
        }
        super.sendEvent(event)
    }
}

final class Gallery: NSView {
    override var acceptsFirstResponder: Bool { true }
    var grip = false
    var image: Int?
    var query = ""
    var matches: [Int] {
        (0..<35).filter { query.isEmpty || String(format: "%02d", $0 + 1).contains(query) }
    }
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
        let hits = matches
        if hits.isEmpty { return [] }
        let columns = max(1, Int((bounds.width / 128).rounded()))
        let gap: CGFloat = 4
        let pitch = (bounds.width + gap) / CGFloat(columns)
        let count = columns * Int(ceil(bounds.height / pitch))
        return (0..<(query.isEmpty ? count : min(count, hits.count))).map { i in
            let x = CGFloat(i % columns) * pitch
            let y = bounds.height - CGFloat(i / columns) * pitch
            let bottom = (y - pitch).rounded() <= 0 ? 0 : (y - pitch).rounded() + gap
            let cell = NSRect(x: x.rounded(), y: bottom,
                              width: (x + pitch).rounded() - x.rounded() - gap,
                              height: y.rounded() - bottom)
            return (hits[i % hits.count], cell)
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
        let corner: CGFloat = grip ? 14 : 0
        if grip { NSBezierPath(roundedRect: bounds, xRadius: corner, yRadius: corner).addClip() }
        NSColor(white: 0.075, alpha: 1).setFill()
        bounds.fill()
        for (index, rect) in cells { tiles[index].draw(in: rect) }
        if grip {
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
        }
        NSColor.white.withAlphaComponent(0.42).setStroke()
        NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: corner, yRadius: corner).stroke()
    }

    override func mouseDown(with event: NSEvent) {
        guard let preview = window as? Preview else { return }
        let point = convert(event.locationInWindow, from: nil)
        if image != nil { preview.show(preview.variant); return }
        if grip && cross.contains(point) { preview.close(); return }
        if grip && handle.contains(point) || !grip && point.y >= preview.contentLayoutRect.maxY {
            preview.performDrag(with: event)
            return
        }
        if let tile = cells.first(where: { $0.1.contains(point) }) {
            preview.show(preview.variant, image: tile.0)
        }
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
    for mode in [3, 1, 2, 3] {
        window.show(mode)
        window.show(mode, image: 3)
        window.show(mode)
    }
} else {
    let menu = NSMenu()
    let main = NSMenu()
    menu.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = main
    main.addItem(withTitle: "Quit Preview", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
    let variants = NSMenu(title: "Gallery")
    menu.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = variants
    for (i, label) in names.enumerated() {
        let item = variants.addItem(withTitle: "\(i + 1) · \(label)", action: #selector(Preview.selectMode(_:)), keyEquivalent: "")
        item.target = window
        item.tag = i + 1
    }
    app.mainMenu = menu
    let choice = Int(CommandLine.arguments.last ?? "") ?? 3
    window.show((1...3).contains(choice) ? choice : 3)
    window.makeKeyAndOrderFront(nil)
    app.activate()
    app.run()
}
