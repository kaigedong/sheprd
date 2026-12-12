import SheprdRemoteCore
import SwiftUI
import UIKit

/// Everything a Home row shows and offers, worked out once when its agent
/// changes rather than each time the row scrolls into view: its words,
/// colors, and pictures (`face`), what a tap, swipe, or long press acts on,
/// and, once asked, its layout at a width.
///
/// `ChatRowLabel` and `AgentTerminalRowLabel` say the same in SwiftUI;
/// both read `RowText`, so the two lists cannot drift apart.
@MainActor
final class HomeRowContent {
    /// What the row looks like. Two rows with equal faces draw the same,
    /// so an update that leaves a face as it was touches no cell.
    struct Face: Equatable {
        var title: String
        var unread: Bool
        /// The leading status rail's status, none while idle or unknown.
        var rail: Home.AgentStatus?
        /// The rail is dashed: only background work goes on.
        var dashedRail = false
        /// A chat's status line and button; a terminal agent has none.
        var line: ChatStatusLine?
        var drafted = false
        var trailing = Trailing.none
        /// The symbol starting the preview line.
        var symbol: String?
        /// The preview text shown below the title.
        var detail: String
        /// The footer's place parts (`worktree · host`), empty when grouped.
        var place: [Part]
        /// A separate label so truncating the workspace keeps the host intact.
        var host: String? { place.count == 2 ? " · " + place[1].text : nil }
        /// The preview is in the text's own color, not dimmed.
        var detailPrimary = false
        var pill: Pill?
        var tags: [String] = []
        /// What VoiceOver reads for the whole row.
        var accessibility: String
        /// The title and preview are an agent's Markdown (`RowMarkdown`),
        /// not a terminal's screen.
        var markdown = false
    }

    enum Trailing: Equatable {
        case none
        /// How long ago it last answered (`LastAnswer.label`).
        case time(String, unread: Bool)
    }

    struct Part: Equatable {
        var text: String
        /// A workspace whose pull request merged, in that state's color.
        var merged = false
    }

    enum Pill: Equatable {
        case pullRequest(UInt64, Home.PullRequest.Tone)
        case unopened

        var text: String {
            switch self {
            case let .pullRequest(number, _): "#\(number)"
            case .unopened: "+PR"
            }
        }

        var color: UIColor {
            switch self {
            case let .pullRequest(_, tone): UIColor(tone.color)
            case .unopened: UIColor(Home.PullRequest.Tone.waiting.color)
            }
        }

        /// The words' color (`Tokens.ToneInk`).
        var ink: UIColor {
            switch self {
            case let .pullRequest(_, tone): UIColor(tone.ink)
            case .unopened: UIColor(Home.PullRequest.Tone.waiting.ink)
            }
        }

        /// The state's glyph before the number, as `PullRequestPill` draws it.
        var symbol: String? {
            switch self {
            case let .pullRequest(_, tone): tone.symbol
            case .unopened: nil
            }
        }
    }

    let id: String
    let face: Face
    /// The status the edge index colors it by.
    let status: Home.AgentStatus
    /// What a tap opens.
    let route: Route?
    let read: ReadTarget?
    let favorite: FavoriteTarget?
    let close: CloseTarget?
    /// A chat, which a swipe can ask to summarize.
    let summarize: PaneKey?
    /// A chat waiting on a question, drawn as `AnswerCard` instead.
    let card: ChatItem?

    private var strings: (style: ObjectIdentifier, title: NSAttributedString, detail: NSAttributedString, place: NSAttributedString)?
    private var measured: (key: LayoutKey, layout: HomeRowLayout)?
    private var measuredCard: (key: LayoutKey, problem: String?, layout: HomeCardLayout)?

    init(
        id: String, face: Face, status: Home.AgentStatus, route: Route?, read: ReadTarget?, favorite: FavoriteTarget?,
        close: CloseTarget?, summarize: PaneKey?, card: ChatItem?
    ) {
        self.id = id
        self.face = face
        self.status = status
        self.route = route
        self.read = read
        self.favorite = favorite
        self.close = close
        self.summarize = summarize
        self.card = card
    }

    /// Whether `other` draws as this does and offers the same.
    func looks(like other: HomeRowContent) -> Bool {
        face == other.face && status == other.status && route == other.route && read == other.read && favorite == other.favorite
            && close == other.close && card == other.card
    }

    // MARK: Building

    /// `row` as Home lists it: `grouped` under its workspace's section,
    /// which names it, with `pullRequest` the badge GitHub gave its
    /// workspace, at `now`.
    static func make(_ row: HomeRow, grouped: Bool, showsComputer: Bool, pullRequest: Home.PullRequest?, now: Date) -> HomeRowContent {
        let pill: Pill? = pullRequest.map { .pullRequest($0.number, $0.tone) } ?? unopened(row.workspace)
        switch row {
        case let .chat(item):
            return chat(item, id: row.id, grouped: grouped, showsComputer: showsComputer, pill: pill, row: row, now: now)
        case let .agent(item):
            return agent(item, id: row.id, grouped: grouped, showsComputer: showsComputer, pill: pill, row: row, now: now)
        }
    }

    private static func unopened(_ workspace: Home.Workspace) -> Pill? {
        workspace.unopenedCommits != nil ? .unopened : nil
    }

    private static func chat(_ item: ChatItem, id: String, grouped: Bool, showsComputer: Bool, pill: Pill?, row: HomeRow, now: Date) -> HomeRowContent {
        let title = RowText.title(of: item)
        let (symbol, said) = RowText.detail(of: item)
        let detail = said ?? RowText.emptyLine(item)
        let place = Self.place(item.computer, item.workspace, shows: !grouped, showsComputer: showsComputer)
        let line = item.statusLine
        var trailing = Trailing.none
        if !line.carriesTime, let date = item.lastAnswer {
            trailing = .time(LastAnswer.label(date, now: now), unread: item.unread)
        }
        let tags = item.workspace.rowLabels(agent: item.chat.labels)
        let face = Face(
            title: title, unread: item.unread, rail: line.rail, dashedRail: line.dashedRail, line: line,
            drafted: item.drafted, trailing: trailing, symbol: symbol, detail: detail, place: place,
            detailPrimary: item.unread, pill: pill, tags: tags,
            accessibility: spoken(
                unread: item.unread, title: RowMarkdown.plain(title), status: line.spoken, drafted: item.drafted,
                lastAnswer: trailing == .none ? nil : item.lastAnswer,
                detail: RowMarkdown.plain(detail), place: place, pill: pill, tags: tags
            ),
            markdown: true
        )
        let close = CloseTarget.chat(item.key, title: item.chat.title)
        return HomeRowContent(
            id: id, face: face, status: row.status, route: .chat(item.key, title: item.chat.title), read: row.readTarget,
            favorite: row.favoriteTarget, close: close, summarize: item.key, card: item.question == nil ? nil : item
        )
    }

    private static func agent(_ item: TerminalItem, id: String, grouped: Bool, showsComputer: Bool, pill: Pill?, row: HomeRow, now: Date) -> HomeRowContent {
        let detail = RowText.terminalPreview(of: item, showsWorkspace: !grouped)
        let place = Self.place(item.computer, item.workspace, shows: !grouped, showsComputer: showsComputer)
        let rail = Self.rail(item.agent?.status ?? .unknown)
        var trailing = Trailing.none
        if !item.needsYou, !item.working, let date = item.changed {
            trailing = .time(LastAnswer.label(date, now: now), unread: item.unread)
        }
        let tags = item.workspace.rowLabels(agent: item.agent?.labels)
        let face = Face(
            title: item.title, unread: item.unread, rail: rail,
            trailing: trailing, symbol: "apple.terminal", detail: detail, place: place,
            detailPrimary: item.unread, pill: pill, tags: tags,
            accessibility: spoken(
                unread: item.unread, title: item.title, status: rail?.label, drafted: false,
                lastAnswer: trailing == .none ? nil : item.changed,
                detail: String(localized: "Terminal: \(detail)"), place: place, pill: pill, tags: tags
            )
        )
        return HomeRowContent(
            id: id, face: face, status: row.status, route: item.route, read: row.readTarget, favorite: row.favoriteTarget,
            close: item.closeTarget, summarize: nil, card: nil
        )
    }

    /// Where an agent runs: its worktree and host, unless its section names them.
    private static func place(_ computer: Computer, _ workspace: Home.Workspace, shows: Bool, showsComputer: Bool) -> [Part] {
        guard shows else { return [] }
        let name = Part(text: workspace.label, merged: workspace.merged)
        return showsComputer ? [name, Part(text: computer.name)] : [name]
    }

    /// The status `StatusRail` draws for `status`: none while idle or unknown.
    private static func rail(_ status: Home.AgentStatus) -> Home.AgentStatus? {
        switch status {
        case .blocked, .working, .done: status
        case .idle, .unknown: nil
        }
    }

    private static func spoken(
        unread: Bool, title: String, status: String?, drafted: Bool, lastAnswer: Date?,
        detail: String, place: [Part], pill: Pill?, tags: [String]
    ) -> String {
        var words: [String] = []
        if unread { words.append(String(localized: "Unread")) }
        words.append(title)
        if let status { words.append(status) }
        if drafted { words.append(String(localized: "Draft not sent")) }
        if let lastAnswer {
            words.append(String(localized: "Last answered \(lastAnswer.formatted(.relative(presentation: .named)))"))
        }
        words.append(detail)
        if !place.isEmpty { words.append(place.map(\.text).joined(separator: ", ")) }
        switch pill {
        case let .pullRequest(number, tone)?: words.append(String(localized: "Pull request \(number), \(tone.label)"))
        case .unopened?: words.append(String(localized: "No pull request"))
        case nil: break
        }
        words += tags
        return words.joined(separator: ", ")
    }

    // MARK: Drawing

    /// The title, preview, and footer place as the row's labels draw them in `style`.
    func text(_ style: HomeRowStyle) -> (title: NSAttributedString, detail: NSAttributedString, place: NSAttributedString) {
        if let strings, strings.style == ObjectIdentifier(style) { return (strings.title, strings.detail, strings.place) }
        let titleFont = face.unread ? style.titleBold : style.title
        let title = face.markdown
            ? RowMarkdownText.attributed(face.title, font: titleFont, color: .label)
            : NSAttributedString(string: face.title, attributes: [.font: titleFont, .foregroundColor: UIColor.label])
        let color: UIColor = face.detailPrimary ? .label : .secondaryLabel
        let detailBase: [NSAttributedString.Key: Any] = [.font: style.detail, .foregroundColor: color]
        let detail = NSMutableAttributedString()
        if let symbol = face.symbol, let image = style.art.symbol(symbol, font: style.detail) {
            detail.append(NSAttributedString(attachment: NSTextAttachment(image: image.withTintColor(color))))
            detail.append(NSAttributedString(string: " ", attributes: detailBase))
            detail.addAttributes([.font: style.detail], range: NSRange(location: 0, length: detail.length))
        }
        detail.append(face.markdown
            ? RowMarkdownText.attributed(face.detail, font: style.detail, color: color)
            : NSAttributedString(string: face.detail, attributes: detailBase))

        let workspace = face.place.first
        let ink: UIColor = workspace?.merged == true ? UIColor(Home.PullRequest.Tone.merged.ink) : .secondaryLabel
        let place = NSAttributedString(string: workspace?.text ?? "", attributes: [.font: style.caption, .foregroundColor: ink])
        strings = (ObjectIdentifier(style), title, detail, place)
        return (title, detail, place)
    }

    /// The text of the trailing time.
    var trailingText: String? {
        switch face.trailing {
        case .none: nil
        case let .time(text, _): text
        }
    }

    /// Where everything sits in a row `width` wide whose content starts
    /// `leading` from its edge and ends `trailing` before the other, kept
    /// until the style or size changes, so a row scrolling back into view,
    /// and the table asking its height, cost nothing.
    func layout(_ style: HomeRowStyle, width: CGFloat, leading: CGFloat, trailing: CGFloat) -> HomeRowLayout {
        let key = LayoutKey(style: ObjectIdentifier(style), width: width, leading: leading, trailing: trailing)
        if let measured, measured.key == key { return measured.layout }
        let layout = HomeRowLayout(self, style: style, width: width, leading: leading, trailing: trailing)
        measured = (key, layout)
        return layout
    }

    /// The card's layout from `make`, kept while the style, width, and
    /// problem hold.
    func cachedCard(_ style: HomeRowStyle, width: CGFloat, problem: String?, make: () -> HomeCardLayout) -> HomeCardLayout {
        let key = LayoutKey(style: ObjectIdentifier(style), width: width, leading: 0, trailing: 0)
        if let measuredCard, measuredCard.key == key, measuredCard.problem == problem { return measuredCard.layout }
        let layout = make()
        measuredCard = (key, problem, layout)
        return layout
    }

    private struct LayoutKey: Equatable {
        let style: ObjectIdentifier
        let width: CGFloat
        let leading: CGFloat
        let trailing: CGFloat
    }
}

/// The frames of a Home row's parts, in its content view.
struct HomeRowLayout {
    var height: CGFloat = HomeRowStyle.minimumHeight
    var rail = CGRect.zero
    var dot = CGRect.zero
    var title = CGRect.zero
    var draft = CGRect.zero
    var time = CGRect.zero
    /// The status line's glyph and words, empty without one.
    var glyph = CGRect.zero
    var status = CGRect.zero
    var detail = CGRect.zero
    var place = CGRect.zero
    var host = CGRect.zero
    var pill = CGRect.zero
    var tags: [CGRect] = []
    /// The button last in the row, empty without one.
    var button = CGRect.zero
    var chevron = CGRect.zero
    /// Where the separator under the row starts: under the text.
    var separator: CGFloat = 0

    @MainActor
    init(_ content: HomeRowContent, style: HomeRowStyle, width: CGFloat, leading: CGFloat, trailing: CGFloat) {
        let face = content.face
        let text = content.text(style)
        let textX = leading
        let chevronSize = style.chevron?.size ?? .zero
        let chevronX = width - trailing - chevronSize.width
        let right = chevronX - HomeRowStyle.chevronGap
        let available = max(right - textX, 0)
        separator = textX

        // The title's line: title, then draft pencil, unread dot, and timestamp.
        var used: CGFloat = 0
        var timeWidth: CGFloat = 0
        let timeFont = Self.timeFont(face, style)
        switch face.trailing {
        case .none: break
        case let .time(text, _): timeWidth = TextMeasure.width(text, font: timeFont)
        }
        let dotSide = HomeRowStyle.dotSide
        if timeWidth > 0 {
            used += timeWidth
            if face.unread { used += HomeRowStyle.dotGap + dotSide }
            used += HomeRowStyle.itemGap
        } else if face.unread {
            used += dotSide + HomeRowStyle.itemGap
        }
        let draftSize = face.drafted ? (style.art.symbol("pencil.circle.fill", font: style.footnote)?.size ?? .zero) : .zero
        if face.drafted { used += draftSize.width + HomeRowStyle.itemGap }
        let titleWidth = max(available - used, 0)
        let titleHeight = TextMeasure.height(text.title, width: titleWidth, lines: style.titleLines)

        let detailHeight = TextMeasure.height(text.detail, width: available, lines: style.detailLines)
        let footer = HomeRowFooter(face, style: style, width: available)

        // Tags wrap under the footer (or preview when no footer shows).
        var tagFrames: [CGRect] = []
        var origin = CGPoint.zero
        var lineHeight: CGFloat = 0
        for tag in face.tags {
            var size = Self.tag(tag, style).size
            size.width = min(size.width, available)
            if origin.x > 0, origin.x + size.width > available {
                origin = CGPoint(x: 0, y: origin.y + lineHeight + HomeRowStyle.tagGap)
                lineHeight = 0
            }
            tagFrames.append(CGRect(origin: origin, size: size))
            origin.x += size.width + HomeRowStyle.tagGap
            lineHeight = max(lineHeight, size.height)
        }
        let tagsHeight = tagFrames.isEmpty ? 0 : origin.y + lineHeight

        let buttonSize: CGSize = face.line?.action.map { style.buttonSize($0.title, prominent: false, width: .greatestFiniteMagnitude) } ?? .zero

        var column = titleHeight + HomeRowStyle.lineGap + detailHeight
        if footer.height > 0 { column += HomeRowStyle.lineGap + 1 + footer.height }
        if tagsHeight > 0 { column += HomeRowStyle.lineGap + 2 + tagsHeight }
        if buttonSize.height > 0 { column += HomeRowStyle.buttonGap + buttonSize.height }
        height = ceil(max(HomeRowStyle.minimumHeight, column + HomeRowStyle.verticalPadding * 2))
        let top = floor((height - column) / 2)

        if style.differentiateWithoutColor {
            let side = HomeRowStyle.railSymbolSide
            rail = CGRect(
                x: leading - HomeRowStyle.railSymbolInset,
                y: round(top + (style.title.lineHeight - side) / 2),
                width: side,
                height: side
            )
        } else {
            rail = CGRect(
                x: leading - HomeRowStyle.railInset,
                y: top + 2,
                width: HomeRowStyle.railWidth,
                height: max(column - 4, 16)
            )
        }
        title = CGRect(x: textX, y: top, width: titleWidth, height: titleHeight)
        var x = right
        let timeBaseline = top + style.title.ascender
        if timeWidth > 0 {
            x -= timeWidth
            let y = timeBaseline - timeFont.ascender
            time = CGRect(x: x, y: round(y), width: timeWidth, height: ceil(timeFont.lineHeight))
            if face.unread {
                x -= HomeRowStyle.dotGap + dotSide
                let dotY = round(timeBaseline - 3.5 - dotSide / 2)
                dot = CGRect(x: x, y: dotY, width: dotSide, height: dotSide)
            }
            x -= HomeRowStyle.itemGap
        } else if face.unread {
            x -= dotSide
            let dotY = round(timeBaseline - 3.5 - dotSide / 2)
            dot = CGRect(x: x, y: dotY, width: dotSide, height: dotSide)
            x -= HomeRowStyle.itemGap
        }
        if face.drafted {
            x -= draftSize.width
            draft = CGRect(x: x, y: round(top + (style.title.lineHeight - draftSize.height) / 2), width: draftSize.width, height: draftSize.height)
        }
        let detailY = top + titleHeight + HomeRowStyle.lineGap
        detail = CGRect(x: textX, y: detailY, width: available, height: detailHeight)
        var cursorY = detail.maxY
        if footer.height > 0 {
            let y = cursorY + HomeRowStyle.lineGap + 1
            func position(_ rect: CGRect) -> CGRect {
                rect == .zero ? .zero : rect.offsetBy(dx: textX, dy: y)
            }
            place = position(footer.place)
            host = position(footer.host)
            pill = position(footer.pill)
            glyph = position(footer.glyph)
            status = position(footer.status)
            cursorY = y + footer.height
        }
        let tagsY = cursorY + HomeRowStyle.lineGap + 2
        tags = tagFrames.map { $0.offsetBy(dx: textX, dy: tagsY) }
        if buttonSize.height > 0 {
            let contentEnd = tagsHeight > 0 ? tagsY + tagsHeight : cursorY
            button = CGRect(
                x: textX, y: contentEnd + HomeRowStyle.buttonGap, width: min(buttonSize.width, available), height: buttonSize.height
            )
        }
        chevron = CGRect(
            x: chevronX, y: floor((height - chevronSize.height) / 2), width: chevronSize.width, height: chevronSize.height
        )
    }

    static let pillVertical: CGFloat = 2

    @MainActor
    static func timeFont(_ face: HomeRowContent.Face, _ style: HomeRowStyle) -> UIFont {
        switch face.trailing {
        case .time(_, unread: true): style.timeBold
        case .time(_, unread: false), .none: style.time
        }
    }

    @MainActor
    static func pill(_ pill: HomeRowContent.Pill, _ style: HomeRowStyle) -> UIImage {
        style.art.pill(pill.text, font: style.pill, color: pill.color, ink: pill.ink, horizontal: Tokens.Space.m, vertical: pillVertical, symbol: pill.symbol)
    }

    @MainActor
    static func tag(_ tag: String, _ style: HomeRowStyle) -> UIImage {
        style.art.pill(tag, font: style.tag, color: UIColor(RepositoryAvatar.tint(tag.lowercased())), ink: UIColor(Tokens.repoInk(for: tag.lowercased())), horizontal: Tokens.Space.m, vertical: 3)
    }
}

/// The footer reserves the trailing status, any PR badge and the host before
/// giving the workspace the remaining width. Let the status take a second
/// line when those would crowd out even the start of the workspace name.
@MainActor
private struct HomeRowFooter {
    var height: CGFloat
    var place = CGRect.zero
    var host = CGRect.zero
    var pill = CGRect.zero
    var glyph = CGRect.zero
    var status = CGRect.zero

    init(_ face: HomeRowContent.Face, style: HomeRowStyle, width: CGFloat) {
        let gap = HomeRowStyle.itemGap
        let caption = ceil(style.caption.lineHeight)
        let badge = face.pill.map { HomeRowLayout.pill($0, style).size } ?? .zero
        let hasPlace = !face.place.isEmpty
        let hostWidth = face.host.map { TextMeasure.width($0, font: style.caption) } ?? 0
        let badgeSpace = badge.width + (hasPlace && badge.width > 0 ? gap : 0)
        let metadataHeight = max(hasPlace ? caption : 0, badge.height)
        let lineHeight = face.line == nil ? 0 : max(ceil(style.status.lineHeight), style.glyphSide)
        let lineWidth = face.line.map {
            style.glyphSide + HomeRowStyle.glyphGap + Self.wordsWidth($0, style.status)
        } ?? 0
        let minimumPlace = hasPlace ? hostWidth + 3 * style.caption.pointSize : 0
        let stacked = metadataHeight > 0 && lineHeight > 0 && minimumPlace + badgeSpace + gap + lineWidth > width
        let rowHeight = stacked ? metadataHeight : max(metadataHeight, lineHeight)
        height = rowHeight + (stacked ? HomeRowStyle.lineGap + lineHeight : 0)
        let end = stacked || lineHeight == 0 ? width : max(0, width - lineWidth - gap)

        if badge.width > 0 {
            pill = CGRect(x: max(0, end - badge.width), y: round((rowHeight - badge.height) / 2),
                          width: min(end, badge.width), height: badge.height)
        }
        if let name = face.place.first {
            let room = max(0, end - badgeSpace)
            let y = round((rowHeight - caption) / 2)
            let nameWidth = min(TextMeasure.width(name.text, font: style.caption), max(0, room - hostWidth))
            place = CGRect(x: 0, y: y, width: nameWidth, height: caption)
            if hostWidth > 0 {
                host = CGRect(x: nameWidth, y: y, width: min(room, hostWidth), height: caption)
            }
        }
        if lineHeight > 0 {
            let y = stacked ? height - lineHeight : round((height - lineHeight) / 2)
            let side = style.glyphSide
            glyph = CGRect(x: max(0, width - lineWidth), y: y + round((lineHeight - side) / 2), width: side, height: side)
            let x = glyph.maxX + HomeRowStyle.glyphGap
            status = CGRect(x: x, y: y, width: max(0, width - x), height: lineHeight)
        }
    }

    /// Reserve changes of unit so a ticking clock never changes row height.
    private static func wordsWidth(_ line: ChatStatusLine, _ font: UIFont) -> CGFloat {
        let now = Date.now
        var width = TextMeasure.width(line.text(at: now), font: font)
        switch line.clock {
        case .none: break
        case let .running(start):
            // Allow for "59m 59s" even while the clock still reads "1s".
            let beforeHour = start.addingTimeInterval(60 * 60 - 1)
            width = max(width, TextMeasure.width(line.text(at: beforeHour), font: font))
        case let .ago(date):
            let beforeHour = date.addingTimeInterval(59 * 60)
            width = max(width, TextMeasure.width(line.text(at: beforeHour), font: font))
        }
        return width
    }
}
