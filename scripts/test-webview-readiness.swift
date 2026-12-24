// Run from the project root with xcrun swift scripts/test-webview-readiness.swift.
// Exercise the production probe offscreen. The matching Rust tests control the actual deadline.
import AppKit
import WebKit

let _ = NSApplication.shared.setActivationPolicy(.prohibited)
let source = try String(contentsOfFile: "src-tauri/src/session_manager/webview_scripts.rs", encoding: .utf8)
guard let start = source.range(of: "const DOM_PAINT_READY_JS: &str = r#\""),
      let end = source.range(of: "\"#;", range: start.upperBound..<source.endIndex) else {
    fatalError("DOM probe missing")
}
let probe = String(source[start.upperBound..<end.lowerBound])
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
config.preferences.javaScriptCanOpenWindowsAutomatically = false
let page = WKWebView(frame: CGRect(x: 0, y: 0, width: 960, height: 700), configuration: config)
page.loadHTMLString("""
<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="default-src 'none'"></head>
<body><div role="progressbar">Loading</div></body></html>
""", baseURL: URL(string: "https://muse.ai/"))

func check(_ stage: String, ready: Bool, then: @escaping () -> Void = {}) {
    page.evaluateJavaScript(probe) { obj, err in
        guard err == nil, let text = obj as? String,
              let state = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String:Bool],
              state["paintReady"] == ready, state["inputReady"] == ready else {
            print("Unexpected readiness at", stage)
            exit(1)
        }
        print(stage, "ready =", ready)
        then()
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 1) { check("preload", ready: false) }
DispatchQueue.main.asyncAfter(deadline: .now() + 28) {
    let selected = ProcessInfo.processInfo.systemUptime
    check("simulated selection", ready: false)
    DispatchQueue.main.asyncAfter(deadline: .now() + 2) { check("old deadline", ready: false) }
    DispatchQueue.main.asyncAfter(deadline: .now() + 3) {
        page.evaluateJavaScript("document.body.innerHTML='<textarea rows=3 cols=60></textarea>'") { _, error in
            guard error == nil else { exit(1) }
            check("first sample", ready: false) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.42) {
                    check("second sample", ready: true) {
                        let write = "const t=document.querySelector('textarea'); t.value='Offline'; t.value==='Offline'"
                        page.evaluateJavaScript(write) { result, err in
                            guard result as? Bool == true && err == nil else { exit(1) }
                            print("Offscreen selection to input check (ms)", Int((ProcessInfo.processInfo.systemUptime - selected) * 1000))
                            exit(0)
                        }
                    }
                }
            }
        }
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 40) { print("timeout"); exit(1) }
RunLoop.main.run()
