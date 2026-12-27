// Render the actual offline module page under the workbench CSP on macOS.
// No project, permissions, visible window or persistent browser data needed.
import AppKit
import WebKit

func output(_ arguments: [String]) throws -> String {
    let process = Process()
    let pipe = Pipe()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
    process.arguments = arguments
    process.standardOutput = pipe
    try process.run()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    guard process.terminationStatus == 0, !data.isEmpty else { exit(1) }
    return String(decoding: data, as: UTF8.self)
}

guard let binary = ProcessInfo.processInfo.environment["JDE_MISSION_BIN"] else {
    print("Set JDE_MISSION_BIN to the built Mission executable.")
    exit(1)
}
let fixture = try output(["node", "modules/mission/tests/browser.cjs", "--fixture"])
let csp = try String(contentsOfFile: "native/crates/app/src/workbench/jde_modules/panel_csp.html", encoding: .utf8)
let hostStyle = "<style>body{padding:0 20px}</style>"
let page = try output([binary, "--render"]).replacingOccurrences(of: "<!--CSP-->", with: csp + hostStyle)
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let configuration = WKWebViewConfiguration()
configuration.websiteDataStore = .nonPersistent()
let bridge = """
    window.errors = [];
    window.addEventListener('error', e => errors.push(e.message));
    window.addEventListener('unhandledrejection', e => errors.push(String(e.reason)));
    window.addEventListener('securitypolicyviolation', e => errors.push(e.violatedDirective));
    window.acquireVsCodeApi = () => ({postMessage(m) {
        if (m.action === 'ready') window.postMessage({kind:'state',id:'',revision:1,locale:'ru',
            missionNavigator:1,value:\(fixture)},'*');
        if (m.action === 'mission_navigator') window.rows=m.rows;
        if (m.operation === 'read')
            window.postMessage({kind:'response',id:m.id,result:'fn main() {}'},'*');
    }});
    """
configuration.userContentController.addUserScript(WKUserScript(
    source: bridge, injectionTime: .atDocumentStart, forMainFrameOnly: true))
let webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 1268, height: 850), configuration: configuration)
webView.loadHTMLString(page, baseURL: nil)

Task { @MainActor in
    do {
        for _ in 0..<100 {
            if try await webView.evaluateJavaScript("!!window.rows") as? Bool == true { break }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        let result = try await webView.evaluateJavaScript("""
            (() => {
                const $ = s => document.querySelector(s);
                const check = (test, message) => { if (!test) throw Error(message); };
                check(!errors.length, errors.join(', '));
                check(rows.some(x => x.label === 'Все задачи'), 'Native navigator');
                check($('h1').innerText === 'Работа без сети', 'Sprint overview');
                const hero = $('.hero').getBoundingClientRect();
                check(hero.left === 0 && hero.right === innerWidth, 'Full-width sprint artwork');
                check($('#toolbar').offsetWidth === innerWidth, 'Full-width toolbar');
                $('#toolbar [data-do=board]').click();
                check(document.querySelectorAll('.ticket').length === 12, 'Kanban board');
                $('[data-do="open:142"]').click();
                check($('.md-footer .primary') && $('h1').textContent.includes('Повторить'), 'Focus');
                $('#toolbar [data-do=list]').click();
                check(document.querySelectorAll('.line').length === 12, 'List');
                $('#toolbar [data-do=new]').click();
                check($('.mission-edit[open] [name=title]'), 'Task dialog');
                check(!errors.length, errors.join(', '));
                return navigator.userAgent;
            })()
            """)
        try await Task.sleep(nanoseconds: 150_000_000)
        guard let errors = try await webView.evaluateJavaScript("errors") as? [String], errors.isEmpty else {
            print("WebKit reported an asynchronous error or CSP violation.")
            exit(1)
        }
        print("Mission WebKit passed. Overview, native rows, board, Focus, list and task dialog.")
        print(result ?? "")
        exit(0)
    } catch {
        print("Mission WebKit failed", (error as NSError).userInfo)
        exit(1)
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 18) { print("WebKit timed out."); exit(1) }
app.run()
