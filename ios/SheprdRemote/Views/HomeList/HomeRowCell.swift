import SheprdRemoteCore
import SwiftUI
import UIKit

/// A chat or terminal agent in Home's list, drawn as `ChatRowLabel` and
/// `AgentTerminalRowLabel` draw it, at the speed of a plain table row.
///
/// Showing a row sets finished text and pictures (`HomeRowContent`) and
/// places them at frames worked out once per row and width
/// (`HomeRowLayout`): no Auto Layout, no text measured, and no picture
/// drawn while scrolling. Only the text is in views; the status rail,
/// pills, unread dot, chevron, and separator are bare layers showing cached
/// bitmaps, which a cell going in and out of reuse does not have to tell
/// about traits, visibility, or touches. The status line's glyph is one
/// too, turned by Core Animation while the chat works. A row with a button
/// makes it when first needed.
final class HomeRowCell: UITableViewCell {
    static let reuseID = "HomeRow"

    private let rail = HomeRowCell.layer()
    /// The dashes of a rail that is not whole.
    private let dashes: CAShapeLayer = {
        let layer = CAShapeLayer()
        layer.actions = HomeRowCell.still
        layer.fillColor = nil
        layer.lineWidth = HomeRowStyle.railWidth
        layer.lineDashPattern = [StatusRail.dash as NSNumber, StatusRail.dash as NSNumber]
        layer.cornerRadius = HomeRowStyle.railWidth / 2
        layer.masksToBounds = true
        return layer
    }()
    private let glyph = HomeRowCell.layer()
    private let dot = HomeRowCell.layer()
    private let draft = HomeRowCell.layer()
    private let pill = HomeRowCell.layer()
    private let chevron = HomeRowCell.layer()
    private let separator = HomeRowCell.layer()
    private var tags: [CALayer] = []
    private let title = UILabel()
    private let time = UILabel()
    private let status = UILabel()
    private let detail = UILabel()
    private let place = UILabel()
    private let host = UILabel()
    private var button: CardPillButton?

    private(set) var content: HomeRowContent?
    private var style: HomeRowStyle?
    /// Says the width and margins it was laid out at, so the list can
    /// measure the rows it has not shown at the same.
    var reportsGeometry: ((RowGeometry) -> Void)?
    /// Does what the row's button offers.
    var act: (ChatStatusLine.Action) -> Void = { _ in }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        rail.cornerRadius = HomeRowStyle.railWidth / 2
        dot.cornerRadius = HomeRowStyle.dotSide / 2
        for label in [title, status, detail, place, host] {
            label.lineBreakMode = .byTruncatingTail
        }
        status.numberOfLines = 1
        place.numberOfLines = 1
        time.textAlignment = .right
        status.textAlignment = .right
        host.textColor = .secondaryLabel
        let layer = contentView.layer
        for sublayer in [rail, dashes, glyph, dot, draft, pill, chevron, separator] {
            layer.addSublayer(sublayer)
        }
        for label in [title, time, status, detail, place, host] {
            contentView.addSubview(label)
        }
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// No change of a layer animates.
    private static var still: [String: CAAction] {
        [
            "contents": NSNull(), "position": NSNull(), "bounds": NSNull(), "hidden": NSNull(),
            "backgroundColor": NSNull(), "frame": NSNull(), "strokeColor": NSNull(), "path": NSNull(),
        ]
    }

    /// A layer that shows a bitmap and never animates a change.
    private static func layer() -> CALayer {
        let layer = CALayer()
        layer.actions = still
        layer.contentsGravity = .resize
        return layer
    }

    /// Shows `content` in `style`, with the separator under it unless
    /// `last` in its section.
    func show(_ content: HomeRowContent, style: HomeRowStyle, last: Bool, now: Date) {
        let changed = self.content !== content || self.style !== style
        self.content = content
        self.style = style
        if separator.isHidden != last { separator.isHidden = last }
        guard changed else { return }
        let face = content.face
        let text = content.text(style)
        let traits = traitCollection
        let scale = traits.displayScale
        for layer in [rail, dashes, glyph, dot, draft, pill, chevron, separator] + tags {
            layer.contentsScale = scale
        }
        let dashed = face.dashedRail && !style.differentiateWithoutColor
        rail.isHidden = face.rail == nil || dashed
        dashes.isHidden = face.rail == nil || !dashed
        dashes.strokeColor = face.rail.map { UIColor($0.color).resolvedColor(with: traits).cgColor }
        if let status = face.rail {
            if style.differentiateWithoutColor, let symbol = face.dashedRail ? StatusRail.dashedSymbol : status.railSymbol {
                rail.backgroundColor = nil
                rail.cornerRadius = 0
                rail.contentsGravity = .resizeAspect
                rail.contents = style.art.painted(
                    symbol, font: style.caption, color: UIColor(status.color), weight: .semibold
                )?.cgImage
            } else {
                rail.contents = nil
                rail.cornerRadius = HomeRowStyle.railWidth / 2
                rail.contentsGravity = .resize
                rail.backgroundColor = UIColor(status.color).resolvedColor(with: traits).cgColor
            }
        } else {
            rail.contents = nil
            rail.backgroundColor = nil
        }
        dot.backgroundColor = tintColor.resolvedColor(with: traits).cgColor
        dot.isHidden = !face.unread
        title.attributedText = text.title
        title.numberOfLines = style.titleLines
        showLine(face.line, style: style, now: now)
        detail.attributedText = text.detail
        detail.numberOfLines = style.detailLines
        place.attributedText = text.place
        place.isHidden = face.place.isEmpty
        host.font = style.caption
        host.text = face.host
        host.isHidden = face.host == nil
        draft.isHidden = !face.drafted
        if face.drafted { draft.contents = style.art.painted("pencil.circle.fill", font: style.footnote, color: tintColor)?.cgImage }
        time.font = HomeRowLayout.timeFont(face, style)
        switch face.trailing {
        case .time(_, unread: true): time.textColor = tintColor
        case .time(_, unread: false), .none: time.textColor = .secondaryLabel
        }
        time.text = content.trailingText
        time.isHidden = time.text == nil
        pill.contents = face.pill.map { HomeRowLayout.pill($0, style).cgImage } ?? nil
        pill.isHidden = face.pill == nil
        while tags.count < face.tags.count {
            let layer = Self.layer()
            layer.contentsScale = scale
            contentView.layer.addSublayer(layer)
            tags.append(layer)
        }
        for (index, layer) in tags.enumerated() {
            layer.isHidden = index >= face.tags.count
            if index < face.tags.count { layer.contents = HomeRowLayout.tag(face.tags[index], style).cgImage }
        }
        chevron.contents = style.chevronImage?.cgImage
        separator.backgroundColor = UIColor.separator.resolvedColor(with: traits).cgColor
        accessibilityLabel = face.accessibility
        setNeedsLayout()
    }

    /// The footer status, and the button it asks for.
    private func showLine(_ line: ChatStatusLine?, style: HomeRowStyle, now: Date) {
        glyph.isHidden = line == nil
        status.isHidden = line == nil
        if let line {
            glyph.contents = style.art.statusGlyph(line.glyph, side: style.glyphSide, symbols: style.differentiateWithoutColor).cgImage
            status.font = style.status
            status.textColor = line.tone.map { UIColor($0.ink) } ?? .secondaryLabel
            status.text = line.text(at: now)
        }
        turn()
        showAction()
    }

    /// Draws the button as the row's chat has it: again once a restart was
    /// refused, after the tap turned it off.
    func showAction() {
        guard let style, let action = content?.face.line?.action else {
            self.button?.isHidden = true
            accessibilityCustomActions = nil
            return
        }
        let button = self.button ?? makeButton()
        button.isHidden = false
        button.configure(title: action.title, prominent: false, compact: true, style: style)
        button.isEnabled = action.isEnabled
        // The row is one element to VoiceOver, so the button is its action.
        accessibilityCustomActions = action.isEnabled
            ? [UIAccessibilityCustomAction(name: action.title) { [weak self] _ in
                self?.tapped()
                return true
            }]
            : nil
    }

    private func makeButton() -> CardPillButton {
        let button = CardPillButton(type: .custom)
        button.addTarget(self, action: #selector(tapped), for: .touchUpInside)
        contentView.addSubview(button)
        self.button = button
        return button
    }

    @objc private func tapped() {
        guard let style, let action = content?.face.line?.action, action.isEnabled else { return }
        if action == .restart {
            // At once; the row itself follows with the list's next update.
            button?.configure(title: ChatStatusLine.Action.restarting.title, prominent: false, compact: true, style: style)
            button?.isEnabled = false
        }
        act(action)
    }

    /// Turns the glyph while the chat works, in step with every
    /// `WorkingOrbit`, and holds it still under Reduce Motion.
    private func turn() {
        guard content?.face.line?.glyph == .working, !UIAccessibility.isReduceMotionEnabled else {
            glyph.removeAnimation(forKey: "orbit")
            return
        }
        guard glyph.animation(forKey: "orbit") == nil else { return }
        let period = WorkingOrbit.period
        let turn = CABasicAnimation(keyPath: "transform.rotation.z")
        turn.fromValue = 0
        turn.toValue = Double.pi * 2
        turn.duration = period
        turn.repeatCount = .infinity
        turn.isRemovedOnCompletion = false
        turn.beginTime = glyph.convertTime(CACurrentMediaTime(), from: nil)
            - Date.now.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: period)
        glyph.add(turn, forKey: "orbit")
    }

    /// Moves the status line's time on, without laying anything out again.
    func tick(_ now: Date) {
        guard let line = content?.face.line else { return }
        if line.clock != .none {
            let said = line.text(at: now)
            if status.text != said {
                status.text = said
                alignGlyph()
            }
        }
        // Reduce Motion may have changed since.
        turn()
    }

    /// The label reserves room for a longer time. Keep its orbit beside
    /// the actual digits, even when the duration changes units.
    private func alignGlyph() {
        guard !status.isHidden else { return }
        let width = min(status.bounds.width, ceil(status.intrinsicContentSize.width))
        glyph.position.x = status.frame.maxX - width - HomeRowStyle.glyphGap - glyph.bounds.width / 2
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let content, let style else { return }
        let geometry = RowGeometry(cell: self)
        reportsGeometry?(geometry)
        let layout = content.layout(style, width: geometry.width, leading: geometry.leading, trailing: geometry.trailing)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        rail.frame = layout.rail
        dashes.frame = layout.rail
        let line = CGMutablePath()
        line.move(to: CGPoint(x: layout.rail.width / 2, y: 0))
        line.addLine(to: CGPoint(x: layout.rail.width / 2, y: layout.rail.height))
        dashes.path = line
        glyph.frame = layout.glyph
        status.frame = layout.status
        alignGlyph()
        button?.frame = layout.button
        dot.frame = layout.dot
        title.frame = layout.title
        draft.frame = layout.draft
        time.frame = layout.time
        detail.frame = layout.detail
        place.frame = layout.place
        host.frame = layout.host
        pill.frame = layout.pill
        for (layer, frame) in zip(tags, layout.tags) { layer.frame = frame }
        chevron.frame = layout.chevron
        let hairline = 1 / max(traitCollection.displayScale, 1)
        separator.frame = CGRect(
            x: layout.separator, y: contentView.bounds.height - hairline,
            width: max(contentView.bounds.width - layout.separator, 0), height: hairline
        )
        CATransaction.commit()
    }
}

/// The width a row's content has and its margins, which its layout depends
/// on. The margins are a list row's, whatever the cell's own say.
struct RowGeometry: Equatable {
    var width: CGFloat
    var leading: CGFloat
    var trailing: CGFloat

    /// A SwiftUI list row's insets, which leave the leading status rail room
    /// before the text.
    static let inset: CGFloat = 20

    @MainActor
    init(cell: UITableViewCell) {
        width = cell.contentView.bounds.width
        leading = Self.inset
        trailing = Self.inset
    }

    init(width: CGFloat, leading: CGFloat, trailing: CGFloat) {
        self.width = width
        self.leading = leading
        self.trailing = trailing
    }
}
