import AppKit
import Security
import WidgetKit

// The widget belongs to this windowless accessory. A Link activates its
// containing application, which must never be the manager's regular window.
// The running manager and this child communicate through inherited pipes;
// neither the extension nor the relay has a command for recording or sending.
@main
final class MuseRelay: NSObject, NSApplicationDelegate {
    private static let kind = "AgentMeMuse"
    private let connected = CommandLine.arguments.dropFirst().first == "--bridge"

    static func main() {
        let app = NSApplication.shared
        let delegate = MuseRelay()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard connected else {
            // Launch Services started us directly for a tap after AgentMe quit.
            DispatchQueue.main.asyncAfter(deadline: .now() + 8) { NSApp.terminate(nil) }
            return
        }
        DispatchQueue.global(qos: .utility).async {
            while let command = readLine() {
                switch command {
                case "check":
                    WidgetCenter.shared.getCurrentConfigurations { result in
                        switch result {
                        case .success(let list):
                            Self.report(list.contains { $0.kind == Self.kind } ? "installed" : "absent")
                        case .failure: Self.report("unknown")
                        }
                    }
                case "reload": WidgetCenter.shared.reloadTimelines(ofKind: Self.kind)
                default: break
                }
            }
            // Closing the manager closes stdin, even on an abnormal exit.
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }

    private static func report(_ line: String) {
        FileHandle.standardOutput.write(Data((line + "\n").utf8))
    }

    static func accepts(_ url: URL) -> Bool {
        let text = url.absoluteString
        if text == "agentme-widget://home" || text == "agentme-widget://home/" { return true }
        guard let action = url.host, ["select", "next", "open", "expand"].contains(action) else { return false }
        let token = String(url.path.dropFirst())
        return token.utf8.count == 64 && token.allSatisfy(\.isHexDigit)
            && text == "agentme-widget://\(action)/\(token)"
    }

    // A desktop widget can still belong to a different copy of AgentMe.
    // Starting that copy would send SHOW to the main instance and lose the
    // selected session. Only pass links to the same signed application.
    private static func manager(_ container: URL, id: String) -> URL? {
        let running = NSRunningApplication.runningApplications(withBundleIdentifier: id)
            .filter { !$0.isTerminated }
        if running.isEmpty { return container }
        guard running.count == 1, let app = running.first, let url = app.bundleURL else { return nil }
        if url.standardizedFileURL == container.standardizedFileURL { return container }
        let helper = url.appendingPathComponent("Contents/Helpers/AgentMe Muse.app")
        guard Bundle(url: helper)?.bundleIdentifier == id + ".MuseWidgetHost" else { return nil }
        let attributes = [kSecGuestAttributePid as String: app.processIdentifier] as CFDictionary
        var original: SecStaticCode?
        var requirement: SecRequirement?
        var other: SecCode?
        guard SecStaticCodeCreateWithPath(container as CFURL, [], &original) == errSecSuccess,
              let original,
              SecCodeCopyDesignatedRequirement(original, [], &requirement) == errSecSuccess,
              let requirement,
              SecCodeCopyGuestWithAttributes(nil, attributes, [], &other) == errSecSuccess,
              let other, SecCodeCheckValidity(other, [], requirement) == errSecSuccess,
              !app.isTerminated else { return nil }
        return url
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        guard urls.count == 1, let url = urls.first, Self.accepts(url) else { return }
        if connected {
            Self.report(url.absoluteString)
            return
        }
        let container = Bundle.main.bundleURL.deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        guard let id = Bundle(url: container)?.bundleIdentifier,
              Bundle.main.bundleIdentifier == id + ".MuseWidgetHost",
              let host = Self.manager(container, id: id) else { return }
        let options = NSWorkspace.OpenConfiguration()
        // A portrait link can be stale. The manager will bring its window
        // forward only after verifying the login and the displayed page.
        options.activates = url.host == "home"
        options.addsToRecentItems = false
        options.allowsRunningApplicationSubstitution = false
        if !options.activates { options.arguments = ["--muse-widget-background"] }
        NSWorkspace.shared.open([url], withApplicationAt: host, configuration: options) { _, _ in
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }
}
