import AppKit
import WebKit

private func page(window: Int, node: UInt) -> WKWebView? {
    guard Thread.isMainThread,
          let root = NSApplication.shared.window(withWindowNumber: window)?.contentView else { return nil }
    func holder(_ view: NSView) -> NSView? {
        if UInt(bitPattern: ObjectIdentifier(view)) == node { return view }
        for child in view.subviews {
            if let result = holder(child) { return result }
        }
        return nil
    }
    return holder(root)?.subviews.first(where: { $0 is WKWebView }) as? WKWebView
}

func s1_snapshot(window: Int, node: UInt, x: Double, y: Double, width: Double, height: Double, done: @escaping (String) -> Void) {
    guard let view = page(window: window, node: node), !view.isHiddenOrHasHiddenAncestor else {
        done("")
        return
    }
    let size = view.bounds.size
    let rect = CGRect(x: x * size.width, y: y * size.height, width: width * size.width, height: height * size.height)
        .integral.intersection(view.bounds)
    guard !rect.isEmpty else {
        done("")
        return
    }
    let configuration = WKSnapshotConfiguration()
    configuration.rect = rect
    configuration.snapshotWidth = NSNumber(value: min(rect.width, 1600, 1600 * rect.width / rect.height))
    configuration.afterScreenUpdates = true
    let url = view.url
    view.takeSnapshot(with: configuration) { [weak view] image, _ in
        guard let view, view.url == url, view.window?.windowNumber == window,
              let image, let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
              let data = NSBitmapImageRep(cgImage: cg).representation(using: .png, properties: [:]),
              data.count <= 10 * 1024 * 1024 else {
            done("")
            return
        }
        done(data.base64EncodedString())
    }
}

func s1_page_options(window: Int, node: UInt, zoom: Double, appearance: Int8, refresh: Bool) -> Bool {
    guard let view = page(window: window, node: node) else { return false }
    if refresh {
        view.reloadFromOrigin()
        return true
    }
    switch appearance {
    case 0: view.appearance = nil
    case 1: view.appearance = NSAppearance(named: .aqua)
    case 2: view.appearance = NSAppearance(named: .darkAqua)
    default: return false
    }
    if #available(macOS 11, *), zoom.isFinite && zoom > 0 && view.pageZoom != zoom {
        view.pageZoom = zoom
    }
    return true
}
