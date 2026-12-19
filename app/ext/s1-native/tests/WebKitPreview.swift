import AppKit
import WebKit

@main
@MainActor
final class WebKitPreview: NSObject, WKNavigationDelegate {
    private let window: NSWindow
    private let holder: NSView
    private let web: WKWebView

    static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let fixture = WebKitPreview()
        fixture.web.navigationDelegate = fixture
        fixture.web.loadHTMLString("""
            <!doctype html>
            <style>
              body { margin:0; background:red }
              div { position:fixed; bottom:0; right:0; width:50%; height:50%; background:blue }
            </style>
            <button id="save">Save</button><div></div>
            """, baseURL: nil)
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) { fatalError("WebKit timed out") }
        withExtendedLifetime(fixture) { app.run() }
    }

    override init() {
        let frame = NSRect(x: 0, y: 0, width: 200, height: 160)
        window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
        holder = NSView(frame: frame)
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        let script = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
        let bridge = "window.messages=[];window.nsh={postMessage: raw=>messages.push(JSON.parse(raw))};"
        config.userContentController.addUserScript(WKUserScript(
            source: bridge + script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        web = WKWebView(frame: frame, configuration: config)
        super.init()
        window.contentView?.addSubview(holder)
        holder.addSubview(web)
    }

    func webView(_ page: WKWebView, didFinish navigation: WKNavigation!) {
        let node = UInt(bitPattern: ObjectIdentifier(holder))
        let number = window.windowNumber
        precondition(!s1_page_options(window: number, node: node + 1, zoom: 1, appearance: 1, refresh: false))
        precondition(s1_page_options(window: number, node: node, zoom: 1, appearance: 2, refresh: false))
        page.evaluateJavaScript("""
            window.__s1Panel.update({picking:true, colors:["teal"], marks:[], routes:null});
            for (const event of ["pointerdown","pointerup"]) {
              document.querySelector("button").dispatchEvent(new PointerEvent(event, {bubbles:true,clientX:18,clientY:16}));
            }
            window.__s1Panel.capture(true);
            const hit = window.messages.find(entry => entry.type === "selection")?.hit;
            hit?.selector === "#save" && hit.name === "Save" && matchMedia("(prefers-color-scheme: dark)").matches
            """) { value, error in
            precondition(error == nil && value as? Bool == true, "Element selection or appearance failed")
            s1_snapshot(window: number, node: node, x: 0.5, y: 0.5, width: 0.5, height: 0.5) { encoded in
                guard let data = Data(base64Encoded: encoded), let bitmap = NSBitmapImageRep(data: data),
                      let color = bitmap.colorAt(x: bitmap.pixelsWide / 2, y: bitmap.pixelsHigh / 2) else {
                    fatalError("Expected a readable PNG")
                }
                precondition(bitmap.pixelsWide * 4 == bitmap.pixelsHigh * 5)
                precondition(color.blueComponent > 0.95 && color.redComponent < 0.05 && color.greenComponent < 0.05)
                print("WebKit preview passed with a blue \(bitmap.pixelsWide) × \(bitmap.pixelsHigh) crop")
                exit(0)
            }
        }
    }
}
