// One visible, nonpersistent native WebKit surface. A fresh document for
// every sample resets the Mission model while preserving the same viewport.
import AppKit
import WebKit

@MainActor final class Receiver: NSObject, WKScriptMessageHandler {
    var result: String?

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, result == nil else { return }
        result = message.body as? String
    }
}

func fail(_ reason: String) -> Never {
    FileHandle.standardError.write(Data((reason + "\n").utf8))
    exit(1)
}

let files = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let plan = try JSONDecoder().decode([[String: Int]].self, from: Data(contentsOf: files.appendingPathComponent("plan.json")))
let pages = try ["base.html", "current.html"].map {
    try String(contentsOf: files.appendingPathComponent($0), encoding: .utf8)
}
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let configuration = WKWebViewConfiguration()
configuration.websiteDataStore = .nonPersistent()
let rect = NSRect(x: 0, y: 0, width: 1152, height: 720)
let webView = WKWebView(frame: rect, configuration: configuration)
let window = NSWindow(contentRect: rect, styleMask: [.titled], backing: .buffered, defer: false)
window.contentView = webView
window.center()
window.makeKeyAndOrderFront(nil)
window.makeFirstResponder(webView)
app.activate(ignoringOtherApps: true)

Task { @MainActor in
    let receiver = Receiver()
    webView.configuration.userContentController.add(receiver, name: "missionProbe")
    for (index, step) in plan.enumerated() {
        let variant = step["variant"]!
        let name = variant == 0 ? "base" : "current"
        window.title = "Mission · \(index + 1)/\(plan.count) · \(name) · \(step["size"]!)"
        guard let data = try? JSONEncoder().encode(step) else { fail("Invalid Mission plan") }
        let config = String(decoding: data, as: UTF8.self)
        let html = pages[variant].replacingOccurrences(of: "/*MISSION_RUN*/", with: config)
        receiver.result = nil
        webView.loadHTMLString(html, baseURL: URL(string: "https://mission-check.invalid/"))
        let deadline = ProcessInfo.processInfo.systemUptime + 30
        while receiver.result == nil {
            if ProcessInfo.processInfo.systemUptime > deadline { fail("Timed out in \(window.title)") }
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        guard let json = receiver.result, let row = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any]
        else { fail("Invalid Mission probe response") }
        if let message = row["error"] { fail("\(window.title) · \(message)") }
        guard window.isKeyWindow, window.occlusionState.contains(.visible) else { fail("Mission window lost focus") }
        print(json)
    }
    exit(0)
}
app.run()
