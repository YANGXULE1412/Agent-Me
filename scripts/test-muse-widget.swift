import Foundation

// Compile together with Presentation.swift. No user cache, app launch or
// active WidgetKit installation is required to test the generated timeline.
@main
struct WidgetTimelineTests {
    static let start = Date(timeIntervalSince1970: 1_800_000_000)

    static func snapshot(remaining: Double, expires: Double? = nil) -> MuseEntry {
        let user = MuseSummary.Persona(
            route: String(repeating: "a", count: 64), name: "Test", avatar: nil,
            value: "40%", extra: false, percent: 40, reset: "—",
            resetAt: start.addingTimeInterval(remaining).timeIntervalSince1970 * 1000,
            observedAt: nil, region: "JP"
        )
        let summary = MuseSummary(language: "en", sessions: [user], preview: "Example",
                                  validUntil: expires.map { start.addingTimeInterval($0).timeIntervalSince1970 * 1000 })
        return MuseEntry(date: start, summary: summary, updated: nil)
    }

    static func checkPresentation() throws {
        // Decode the same top-level keys as the shared snapshot, including
        // older snapshots which have no pagination or preview state.
        func decode(_ fields: [String: Any]) throws -> MuseSummary {
            var json = fields
            json["sessions"] = []
            json["language"] = json["language"] ?? "zh-CN"
            return try JSONDecoder().decode(MuseSummary.self, from: JSONSerialization.data(withJSONObject: json))
        }
        let legacy = try decode(["preview": "上一条回复"])
        precondition(legacy.currentPage == 1 && legacy.pageCount == 1)
        precondition(legacy.previewText == "上一条回复")
        let next = String(repeating: "f", count: 64)
        let paged = try decode(["nextRoute": next, "page": 2, "pages": 3, "preview": "来自第二页", "previewState": "loading"])
        precondition(paged.pageLink.absoluteString == "agentme-widget://next/" + next)
        precondition(legacy.pageLink == MuseSummary.home)
        precondition(paged.currentPage == 2 && paged.pageCount == 3)
        precondition(paged.previewText == "来自第二页")
        let first = try decode(["language": "en", "pages": 3, "previewState": "loading"])
        precondition(first.currentPage == 1 && first.pageCount == 3)
        precondition(first.previewText == "Waiting for a reply.")
        let invalid = try decode(["page": 9, "pages": 0, "preview": NSNull()])
        precondition(invalid.currentPage == 1 && invalid.pageCount == 1)
        precondition(invalid.previewText == "尚未同步，点开查看")
        let hidden = try decode(["preview": "  ", "previewState": "private"])
        let pending = try decode(["previewState": "loading"])
        let unavailable = try decode(["preview": "", "previewState": "unavailable"])
        precondition(hidden.previewText == "含敏感内容，请打开卡片查看")
        precondition(pending.previewText == "等待本次回复")
        precondition(unavailable.previewText == "尚未同步，点开查看")
        let privateEN = try decode(["language": "en", "previewState": "private"])
        let unavailableEN = try decode(["language": "en", "previewState": "unavailable"])
        precondition(privateEN.previewText == "Sensitive content. Open the card to read it.")
        precondition(unavailableEN.previewText == "Not synced yet. Open the card to view.")
    }

    static func main() throws {
        try checkPresentation()
        let days = snapshot(remaining: 48 * 3600 + 60).timeline()
        let primary = days[0].summary!.primary!
        precondition(days.count == 13 && days[1].date == start.addingTimeInterval(61))
        precondition(primary.countdown(at: start) == "2D")
        precondition(primary.countdown(at: days[1].date) == "1D23H")
        precondition(primary.flag == "🇯🇵")
        for action in ["open", "expand", "select"] {
            precondition(primary.link(action).absoluteString == "agentme-widget://\(action)/" + primary.route)
            precondition(MuseSummary.sample.primary!.link(action) == MuseSummary.home)
        }

        let short = snapshot(remaining: 53).timeline()
        precondition(short.count == 2)
        precondition(short[0].summary!.primary!.countdown(at: start) == "<1H")
        precondition(short[1].summary!.primary!.countdown(at: short[1].date) == "—")

        let expiring = snapshot(remaining: 7250, expires: 60).timeline()
        precondition(expiring.count == 3 && expiring.last!.date == start.addingTimeInterval(60))
        precondition(expiring.last!.summary == nil)
        let expired = snapshot(remaining: 7200, expires: -1).timeline()
        precondition(expired.count == 1 && expired[0].summary == nil)
        print("Muse widget timeline, expiry, gallery, links, pagination and preview states passed")
    }
}
