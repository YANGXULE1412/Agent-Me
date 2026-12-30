import SwiftUI
import WidgetKit
import ImageIO

struct MuseSummary: Decodable {
    let language: String
    let sessions: [Persona]
    let preview: String?
    var validUntil: Double? = nil
    var page: Int? = nil
    var pages: Int? = nil
    var previewState: String? = nil
    var nextRoute: String? = nil

    var pageLink: URL {
        guard let route = nextRoute, route.utf8.count == 64, route.allSatisfy(\.isHexDigit) else { return Self.home }
        return URL(string: "agentme-widget://next/\(route)") ?? Self.home
    }

    var english: Bool { language == "en" }
    var primary: Persona? { sessions.first }
    var pageCount: Int { max(1, pages ?? 1) }
    var currentPage: Int { min(pageCount, max(1, page ?? 1)) }

    var previewText: String {
        if let preview, !preview.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return preview
        }
        switch previewState {
        case "private": return english ? "Sensitive content. Open the card to read it." : "含敏感内容，请打开卡片查看"
        case "loading": return english ? "Waiting for a reply." : "等待本次回复"
        default: return english ? "Not synced yet. Open the card to view." : "尚未同步，点开查看"
        }
    }

    struct Persona: Decodable, Identifiable {
        let route: String
        let name: String
        let avatar: String?
        let value: String
        let extra: Bool
        let percent: Double?
        let reset: String
        let resetAt: Double?
        let observedAt: Double?
        let region: String?
        var gallerySymbol: String? = nil
        var id: String { route }

        func link(_ action: String) -> URL {
            guard gallerySymbol == nil else { return MuseSummary.home }
            return URL(string: "agentme-widget://\(action)/\(route)") ?? MuseSummary.home
        }

        var flag: String? {
            guard let code = region, code.utf8.count == 2,
                  code.utf8.allSatisfy({ (65...90).contains($0) }) else { return nil }
            return String(String.UnicodeScalarView(code.unicodeScalars.compactMap {
                Unicode.Scalar($0.value + 127397)
            }))
        }

        func countdown(at now: Date) -> String {
            guard let resetAt else { return reset }
            let seconds = resetAt / 1000 - now.timeIntervalSince1970
            guard seconds > 0, seconds < 86400 * 3650 else { return "—" }
            let hours = Int(seconds / 3600)
            if hours == 0 { return "<1H" }
            if hours < 24 { return "\(hours)H" }
            return "\(hours / 24)D" + (hours % 24 == 0 ? "" : "\(hours % 24)H")
        }

        var level: Color {
            guard let percent else { return .secondary }
            return percent > 50 ? .green : percent > 25 ? .orange : .red
        }

        // Avoid embedding a full-resolution image in WidgetKit's archived view.
        func thumbnail() -> CGImage? {
            guard let avatar, avatar.utf8.count <= 60_000,
                  let comma = avatar.firstIndex(of: ","),
                  let data = Data(base64Encoded: String(avatar[avatar.index(after: comma)...])),
                  let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 144
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        }
    }

    static let home = URL(string: "agentme-widget://home")!
    static var prefersEnglish: Bool { Locale.preferredLanguages.first?.hasPrefix("zh") != true }
    // System previews never disclose a real conversation or account.
    static var sample: MuseSummary {
        let en = prefersEnglish
        let names = en ? ["Mira", "Sky", "Tea", "Leaf"] : ["小芽", "阿蓝", "橘子", "青团"]
        let symbols = ["leaf.fill", "bird.fill", "sun.max.fill", "hare.fill"]
        let sessions = [76, 93, 42, 58].enumerated().map { i, value in
            Persona(route: String(i), name: names[i], avatar: nil, value: "\(value)%", extra: false, percent: Double(value),
                    reset: "1D8H", resetAt: nil, observedAt: nil, region: "JP", gallerySymbol: symbols[i])
        }
        return MuseSummary(language: en ? "en" : "zh-CN", sessions: sessions,
                           preview: en ? "I found two quiet cafés on your walking route. Which one would you like to visit?"
                            : "沿河的小路上有两家安静的咖啡馆。想去看得到河景的那家，还是有庭院的那家？")
    }
}

struct MuseEntry: TimelineEntry {
    let date: Date
    let summary: MuseSummary?
    let updated: Date?

    // Schedule the next hour boundaries relative to the reset (including
    // multi-day quotas). Never extend a cached login past its known expiry.
    func timeline() -> [MuseEntry] {
        let expiration = summary?.validUntil.map { Date(timeIntervalSince1970: $0 / 1000) }
        if let expiration, expiration <= date {
            return [MuseEntry(date: date, summary: nil, updated: nil)]
        }
        var entries = [self]
        if let reset = summary?.primary?.resetAt {
            let end = Date(timeIntervalSince1970: reset / 1000)
            let remaining = end.timeIntervalSince(date)
            if remaining > 0 {
                let first = date.addingTimeInterval(remaining.truncatingRemainder(dividingBy: 3600) + 1)
                for hour in 0..<12 {
                    let next = first.addingTimeInterval(Double(hour) * 3600)
                    if next > end.addingTimeInterval(1) || next >= (expiration ?? .distantFuture) { break }
                    entries.append(MuseEntry(date: next, summary: summary, updated: updated))
                }
            }
        }
        if let expiration {
            entries.append(MuseEntry(date: expiration, summary: nil, updated: nil))
        }
        return entries
    }
}

private struct Portrait: View {
    let person: MuseSummary.Persona
    let main: Bool
    let size: CGFloat
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let picture = person.thumbnail()
        ZStack {
            Circle().fill(.primary.opacity(scheme == .dark ? 0.09 : 0.055))
            if let picture {
                let face = Image(decorative: picture, scale: 2).resizable().scaledToFill()
                    .frame(width: size, height: size).clipShape(Circle())
                if main { face.blur(radius: 9).opacity(0.32).allowsHitTesting(false) }
                face
            } else if let symbol = person.gallerySymbol {
                Image(systemName: symbol)
                    .font(.system(size: main ? 24 : 12, weight: .medium))
                    .foregroundStyle(main ? Color.green : .secondary)
            } else {
                Text(String(person.name.prefix(1)))
                    .font(.system(size: main ? 21 : 11, weight: .semibold, design: .rounded))
            }
        }
        .frame(width: size, height: size)
        .overlay(Circle().strokeBorder(.primary.opacity(main ? 0.13 : 0.07), lineWidth: 0.8))
        .overlay(alignment: .bottom) {
            if !main {
                Capsule().fill(.secondary.opacity(0.25))
                    .overlay(alignment: .leading) {
                        Capsule().fill(.primary.opacity(0.65))
                            .frame(width: size * 0.8 * min(1, max(0, (person.percent ?? 0) / 100)))
                    }
                    .frame(width: size * 0.8, height: 2).offset(y: 4)
            }
        }
    }
}

private struct SessionRail: View {
    let snapshot: MuseSummary
    let primary: MuseSummary.Persona

    var body: some View {
        let paged = snapshot.pageCount > 1
        let english = snapshot.english
        let others = snapshot.sessions.dropFirst().prefix(3)
        VStack(spacing: 0) {
            Link(destination: primary.link("open")) {
                Portrait(person: primary, main: true, size: paged ? 40 : 46)
                    .overlay(alignment: .topTrailing) {
                        Image(systemName: "arrow.up.right").font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(.secondary).offset(x: 5, y: -1)
                    }
                    .frame(width: 62, height: paged ? 44 : 50)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("\(english ? "Open in AgentMe" : "在 AgentMe 打开会话") · \(primary.name) · \(primary.value)")

            if !others.isEmpty {
                VStack(spacing: 0) {
                    ForEach(others) { person in
                        Link(destination: person.link("select")) {
                            Portrait(person: person, main: false, size: paged ? 20 : 24)
                                .offset(y: -2)
                                .frame(width: 52, height: paged ? 26 : 32)
                                .contentShape(Rectangle())
                        }
                        .accessibilityLabel("\(english ? "Show summary" : "切换摘要") · \(person.name) · \(person.value)")
                    }
                }
                .padding(.vertical, 2)
                .background(.primary.opacity(0.045), in: Capsule())
            }
            if paged {
                // Keep the control in place when the last page has fewer portraits.
                Spacer(minLength: 2)
                Link(destination: snapshot.pageLink) {
                    HStack(spacing: 3) {
                        Text(verbatim: "\(snapshot.currentPage)/\(snapshot.pageCount)")
                            .monospacedDigit().lineLimit(1).minimumScaleFactor(0.75)
                        Image(systemName: "chevron.right").font(.system(size: 9, weight: .bold))
                    }
                    .font(.system(size: 11, weight: .medium))
                    .frame(width: 50, height: 22)
                    .background(.primary.opacity(0.09), in: Capsule())
                    .contentShape(Rectangle())
                }
                .accessibilityLabel(english
                    ? "Next page of sessions, page \(snapshot.currentPage) of \(snapshot.pageCount)"
                    : "下一页会话，当前第 \(snapshot.currentPage) 页，共 \(snapshot.pageCount) 页")
            }
        }
        .frame(width: 64, height: paged ? 150 : nil)
    }
}

struct MuseBody: View {
    let entry: MuseEntry
    private var english: Bool { entry.summary?.english ?? MuseSummary.prefersEnglish }

    var body: some View {
        if let snapshot = entry.summary, let primary = snapshot.primary {
            HStack(spacing: 0) {
                SessionRail(snapshot: snapshot, primary: primary)
                Divider().opacity(0.55).padding(.vertical, 13)
                VStack(alignment: .leading, spacing: 7) {
                    HStack(spacing: 6) {
                        Text(primary.name).font(.system(size: 15, weight: .semibold))
                            .lineLimit(1).truncationMode(.tail)
                        Text("Muse").font(.system(size: 11, weight: .medium)).foregroundStyle(.secondary).fixedSize()
                        Spacer(minLength: 1)
                        // A new reply doesn't make the quota any fresher.
                        if let time = primary.observedAt.map({ Date(timeIntervalSince1970: $0 / 1000) }) ?? entry.updated {
                            HStack(spacing: 3) {
                                Text(primary.observedAt != nil ? (english ? "Quota" : "额度") : (english ? "Synced" : "同步"))
                                Text(time, style: Calendar.current.isDate(time, inSameDayAs: entry.date) ? .time : .date)
                            }
                            .font(.system(size: 10)).foregroundStyle(.secondary).lineLimit(1).fixedSize()
                        }
                    }
                    Link(destination: primary.link("expand")) {
                        Text(verbatim: snapshot.previewText)
                            .font(.system(size: 14)).lineSpacing(3).multilineTextAlignment(.leading)
                            .lineLimit(4).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(english ? "Open full card" : "展开完整卡片")
                    .accessibilityValue(Text(verbatim: snapshot.previewText))
                    HStack(spacing: english ? 5 : 8) {
                        HStack(spacing: 4) {
                            Circle().stroke(.secondary.opacity(0.23), lineWidth: 2.6)
                                .overlay(Circle().trim(from: 0, to: min(1, max(0, (primary.percent ?? 0) / 100)))
                                    .stroke(primary.level, style: .init(lineWidth: 2.6, lineCap: .round))
                                    .rotationEffect(.degrees(-90))).frame(width: 11, height: 11)
                            Text((primary.extra ? "+" : "") + primary.value)
                                .truncationMode(.tail)
                        }.accessibilityLabel("\(english ? "Remaining" : "剩余额度") \(primary.value)")
                        HStack(spacing: 3) {
                            Image(systemName: "clock.arrow.circlepath")
                            Text(primary.countdown(at: entry.date))
                        }.foregroundStyle(.secondary)
                            .accessibilityLabel("\(english ? "Resets in" : "重置倒计时") \(primary.countdown(at: entry.date))")
                        if let flag = primary.flag { Text(flag).font(.system(size: 14)) }
                        Spacer(minLength: 0)
                        Link(destination: primary.link("expand")) {
                            HStack(spacing: 4) {
                                Image(systemName: "bubble.left.and.text.bubble.right")
                                Text(english ? "Quick reply" : "快捷回复")
                            }.padding(.horizontal, english ? 7 : 9).frame(height: 26)
                             .background(.primary.opacity(0.09), in: Capsule())
                             .contentShape(Rectangle())
                        }.fixedSize().accessibilityLabel(english ? "Quick reply" : "快捷回复")
                    }.font(.system(size: 11, weight: .medium)).monospacedDigit().lineLimit(1).minimumScaleFactor(0.8)
                }.padding(.leading, 12).padding(.trailing, 14).padding(.top, 13).padding(.bottom, 11)
            }
            .buttonStyle(.plain)
            .privacySensitive()
            .widgetURL(primary.link("expand"))
        } else {
            VStack(alignment: .leading, spacing: 10) {
                Label("Muse", systemImage: "bubble.left.and.text.bubble.right")
                    .font(.headline)
                Text(entry.summary == nil
                    ? (english ? "Open AgentMe to sync your Muse widget." : "打开 AgentMe，同步 Muse 的消息和额度。")
                    : (english ? "Sign in to a Muse session in AgentMe." : "在 AgentMe 中添加并登录一个 Muse 会话。"))
                    .font(.system(size: 14))
                Label(english ? "Open AgentMe" : "打开 AgentMe", systemImage: "arrow.up.right")
                    .font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
            }.frame(maxWidth: .infinity, alignment: .leading).padding(18).widgetURL(MuseSummary.home)
        }
    }
}
