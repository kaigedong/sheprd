import SheprdRemoteCore
import SwiftUI
import UIKit

/// Shared column geometry for chat cells: max 680pt wide, centered, 20pt minimum side padding.
enum ChatColumn {
    static let maxReadableWidth: CGFloat = 680
    static let minPadding: CGFloat = 20

    static func frame(in boundsWidth: CGFloat) -> (x: CGFloat, width: CGFloat) {
        let width = min(max(boundsWidth - minPadding * 2, 40), maxReadableWidth)
        let x = floor((boundsWidth - width) / 2)
        return (x, width)
    }
}

/// Thin horizontal divider between turns or Markdown rules.
final class ChatDividerCell: UITableViewCell {
    static let reuseID = "ChatDivider"

    private let line = makeStaticLayer()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        contentView.layer.addSublayer(line)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show() {
        line.backgroundColor = UIColor.separator.resolvedColor(with: traitCollection).cgColor
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let hairline = 1 / max(traitCollection.displayScale, 1)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        line.frame = CGRect(x: col.x, y: floor(contentView.bounds.midY), width: col.width, height: hairline)
        CATransaction.commit()
    }
}

/// Lightweight `UILabel`-backed cell for headings, turn footers, thoughts, and
/// errors: avoids spinning up TextKit 2 / `UITextView` where selection is not needed.
final class ChatLabelCell: UITableViewCell {
    static let reuseID = "ChatLabel"

    private let label = UILabel()
    private var currentAttributed: NSAttributedString?
    private var topPadding: CGFloat = 0
    private var bottomPadding: CGFloat = 12

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        label.lineBreakMode = .byTruncatingTail
        contentView.addSubview(label)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(attributed: NSAttributedString, topPadding: CGFloat, bottomPadding: CGFloat, maxLines: Int = 0, isHeader: Bool = false) {
        accessoryView = nil
        self.topPadding = topPadding
        self.bottomPadding = bottomPadding
        label.numberOfLines = maxLines
        if currentAttributed !== attributed {
            currentAttributed = attributed
            label.attributedText = attributed
        }
        label.accessibilityTraits = isHeader ? [.header, .staticText] : [.staticText]
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let h = max(contentView.bounds.height - topPadding - bottomPadding, 0)
        label.frame = CGRect(x: col.x, y: topPadding, width: col.width, height: h)
    }
}

/// Hit-tests `.link` attributes inside a `UILabel` only when the user taps,
/// avoiding TextKit 2 `UITextView` selection/layout work while scrolling.
enum LabelLinkHitTest {
    static func hasLinks(_ attributed: NSAttributedString) -> Bool {
        var found = false
        attributed.enumerateAttribute(.link, in: NSRange(location: 0, length: attributed.length)) { value, _, stop in
            if value != nil {
                found = true
                stop.pointee = true
            }
        }
        return found
    }

    @MainActor
    static func url(in label: UILabel, at point: CGPoint) -> URL? {
        guard let attributed = label.attributedText, attributed.length > 0 else { return nil }
        let storage = NSTextStorage(attributedString: attributed)
        let layout = NSLayoutManager()
        let container = NSTextContainer(size: label.bounds.size)
        container.lineFragmentPadding = 0
        container.maximumNumberOfLines = label.numberOfLines
        container.lineBreakMode = label.lineBreakMode
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)

        let used = layout.usedRect(for: container)
        let offsetY = max(0, (label.bounds.height - used.height) / 2)
        let adjusted = CGPoint(x: point.x, y: point.y - offsetY)
        guard used.insetBy(dx: -4, dy: -4).contains(adjusted) else { return nil }
        let glyphIndex = layout.glyphIndex(for: adjusted, in: container)
        let glyphRect = layout.boundingRect(forGlyphRange: NSRange(location: glyphIndex, length: 1), in: container)
        guard glyphRect.insetBy(dx: -8, dy: -6).contains(adjusted) else { return nil }
        let charIndex = layout.characterIndexForGlyph(at: glyphIndex)
        guard charIndex < attributed.length else { return nil }
        let value = attributed.attribute(.link, at: charIndex, effectiveRange: nil)
        if let url = value as? URL { return url }
        if let string = value as? String { return URL(string: string) }
        return nil
    }
}

/// Fast `UILabel`-backed cell for paragraphs and lists, with tap-to-open links
/// and long-press Copy (`UIContextMenuInteraction`). Avoids TextKit 2
/// `UITextView` layout and selection passes during scroll reuse.
final class ChatTextBlockCell: UITableViewCell, UIContextMenuInteractionDelegate {
    static let reuseID = "ChatTextBlock"

    private let label = UILabel()
    private lazy var linkTap = UITapGestureRecognizer(target: self, action: #selector(handleTap(_:)))
    private var currentAttributed: NSAttributedString?
    private var topPadding: CGFloat = 0
    private var bottomPadding: CGFloat = 12
    private var copySource: String?
    var onOpenURL: ((URL) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        label.numberOfLines = 0
        label.lineBreakMode = .byWordWrapping
        label.isUserInteractionEnabled = true
        label.addGestureRecognizer(linkTap)
        linkTap.isEnabled = false
        contentView.addSubview(label)
        contentView.addInteraction(UIContextMenuInteraction(delegate: self))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(
        attributed: NSAttributedString,
        topPadding: CGFloat,
        bottomPadding: CGFloat,
        selectable: Bool = true,
        isHeader: Bool = false,
        maxLines: Int = 0,
        copySource: String? = nil,
        onOpenURL: ((URL) -> Void)?
    ) {
        self.topPadding = topPadding
        self.bottomPadding = bottomPadding
        self.copySource = copySource
        self.onOpenURL = onOpenURL
        label.numberOfLines = maxLines
        label.lineBreakMode = maxLines > 0 ? .byTruncatingTail : .byWordWrapping
        if currentAttributed !== attributed {
            currentAttributed = attributed
            label.attributedText = attributed
            linkTap.isEnabled = LabelLinkHitTest.hasLinks(attributed)
        }
        label.accessibilityTraits = isHeader ? [.header, .staticText] : [.staticText]
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let h = max(contentView.bounds.height - topPadding - bottomPadding, 0)
        label.frame = CGRect(x: col.x, y: topPadding, width: col.width, height: h)
    }

    @objc private func handleTap(_ recognizer: UITapGestureRecognizer) {
        guard recognizer.state == .ended else { return }
        let point = recognizer.location(in: label)
        if let url = LabelLinkHitTest.url(in: label, at: point) {
            onOpenURL?(url)
        }
    }

    var fork: (() -> UIAction?)?

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configurationForMenuAtLocation location: CGPoint
    ) -> UIContextMenuConfiguration? {
        guard let copySource else { return nil }
        let extra = fork?().map { [$0] } ?? []
        return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { _ in
            UIMenu(children: [
                UIAction(title: "Copy", image: UIImage(systemName: "doc.on.doc")) { _ in
                    UIPasteboard.general.string = copySource
                },
            ] + extra)
        }
    }
}

/// Blockquote cell: 3pt rounded vertical bar + secondary-colored `UILabel`.
final class ChatQuoteCell: UITableViewCell, UIContextMenuInteractionDelegate {
    static let reuseID = "ChatQuote"

    private let barLayer = makeStaticLayer()
    private let label = UILabel()
    private lazy var linkTap = UITapGestureRecognizer(target: self, action: #selector(handleTap(_:)))
    private var currentAttributed: NSAttributedString?
    private var bottomPadding: CGFloat = 12
    var onOpenURL: ((URL) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        barLayer.cornerRadius = 1.5
        contentView.layer.addSublayer(barLayer)
        label.numberOfLines = 0
        label.lineBreakMode = .byWordWrapping
        label.isUserInteractionEnabled = true
        label.addGestureRecognizer(linkTap)
        linkTap.isEnabled = false
        contentView.addSubview(label)
        contentView.addInteraction(UIContextMenuInteraction(delegate: self))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(attributed: NSAttributedString, bottomPadding: CGFloat, onOpenURL: ((URL) -> Void)?) {
        self.bottomPadding = bottomPadding
        self.onOpenURL = onOpenURL
        barLayer.backgroundColor = UIColor.quaternaryLabel.resolvedColor(with: traitCollection).cgColor
        if currentAttributed !== attributed {
            currentAttributed = attributed
            label.attributedText = attributed
            linkTap.isEnabled = LabelLinkHitTest.hasLinks(attributed)
        }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let h = max(contentView.bounds.height - bottomPadding, 0)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        barLayer.frame = CGRect(x: col.x, y: 0, width: 3, height: h)
        CATransaction.commit()
        label.frame = CGRect(x: col.x + 13, y: 0, width: max(col.width - 13, 20), height: h)
    }

    @objc private func handleTap(_ recognizer: UITapGestureRecognizer) {
        guard recognizer.state == .ended else { return }
        let point = recognizer.location(in: label)
        if let url = LabelLinkHitTest.url(in: label, at: point) {
            onOpenURL?(url)
        }
    }

    var fork: (() -> UIAction?)?

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configurationForMenuAtLocation location: CGPoint
    ) -> UIContextMenuConfiguration? {
        guard let text = currentAttributed?.string, !text.isEmpty else { return nil }
        let extra = fork?().map { [$0] } ?? []
        return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { _ in
            UIMenu(children: [
                UIAction(title: "Copy", image: UIImage(systemName: "doc.on.doc")) { _ in
                    UIPasteboard.general.string = text
                },
            ] + extra)
        }
    }
}

/// Turn prompt heading cell: vertical tint bar, optional picture/spoken labels,
/// heading text, and optional prompts-only meta + chevron.
final class ChatPromptCell: UITableViewCell {
    static let reuseID = "ChatPrompt"

    private let barLayer = makeStaticLayer()
    private let photoIconLayer = makeStaticLayer()
    private let spokenIconLayer = makeStaticLayer()
    private let chevronLayer = makeStaticLayer()

    private let photoLabel = UILabel()
    private let headingLabel = UILabel()
    private let spokenLabel = UILabel()
    private let metaLabel = UILabel()

    private var currentHeading: NSAttributedString?
    private var promptsOnly = false
    private var peeked = false
    private var pictures = 0
    private var spoken = false
    private var hasMeta = false
    private var hasWords = true
    private var bottomPadding: CGFloat = 12
    private var style: ChatRowStyle?

    static func height(
        text: String,
        spoken: Bool,
        promptsOnly: Bool,
        collapsedMeta: String?,
        width: CGFloat,
        bottomPadding: CGFloat,
        style: ChatRowStyle
    ) -> CGFloat {
        let (words, pictures) = PromptPictures.split(PastedEnvelope.unwrap(text))
        let trailingRoom: CGFloat = promptsOnly ? 24 : 0
        let textWidth = max(width - 13 - trailingRoom, 40)
        var innerH: CGFloat = 0
        if pictures > 0 {
            innerH += ceil(style.subheadlineFont.lineHeight)
            if !words.isEmpty { innerH += 6 }
        }
        if !words.isEmpty {
            let attr = style.attributedPlainSized(words, textStyle: .title3, weight: .semibold, color: .label)
            innerH += style.measureTextView(attr, width: textWidth)
        }
        var total = innerH
        if spoken {
            total += 4 + ceil(style.captionFont.lineHeight)
        }
        if promptsOnly, collapsedMeta != nil {
            total += 5 + ceil(style.captionFont.lineHeight)
        }
        let vPad: CGFloat = promptsOnly ? 8 : 0
        return max(24, ceil(total) + vPad + bottomPadding)
    }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear

        photoLabel.textColor = .secondaryLabel
        spokenLabel.textColor = .secondaryLabel
        spokenLabel.text = "Spoken"
        metaLabel.textColor = .secondaryLabel
        metaLabel.lineBreakMode = .byTruncatingTail

        headingLabel.numberOfLines = 0
        headingLabel.lineBreakMode = .byWordWrapping

        for layer in [barLayer, photoIconLayer, spokenIconLayer, chevronLayer] {
            contentView.layer.addSublayer(layer)
        }
        for view in [photoLabel, headingLabel, spokenLabel, metaLabel] {
            contentView.addSubview(view)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(
        text: String,
        spoken: Bool,
        promptsOnly: Bool,
        peeked: Bool,
        collapsedMeta: String?,
        bottomPadding: CGFloat,
        style: ChatRowStyle
    ) {
        self.promptsOnly = promptsOnly
        self.peeked = peeked
        self.spoken = spoken
        self.bottomPadding = bottomPadding
        self.style = style

        let (words, pics) = PromptPictures.split(PastedEnvelope.unwrap(text))
        pictures = pics
        hasWords = !words.isEmpty
        hasMeta = promptsOnly && collapsedMeta != nil

        let scale = traitCollection.displayScale
        for layer in [barLayer, photoIconLayer, spokenIconLayer, chevronLayer] {
            layer.contentsScale = scale
        }
        barLayer.backgroundColor = tintColor.resolvedColor(with: traitCollection).cgColor

        photoIconLayer.isHidden = pics == 0
        photoLabel.isHidden = pics == 0
        if pics > 0 {
            photoIconLayer.contents = style.photoIcon?.cgImage
            photoLabel.font = style.subheadlineFont
            photoLabel.text = pics == 1 ? "Picture" : "\(pics) pictures"
        }

        headingLabel.isHidden = words.isEmpty
        if !words.isEmpty {
            let attr = style.attributedPlainSized(words, textStyle: .title3, weight: .semibold, color: .label)
            if currentHeading !== attr {
                currentHeading = attr
                headingLabel.attributedText = attr
            }
        }

        spokenIconLayer.isHidden = !spoken
        spokenLabel.isHidden = !spoken
        if spoken {
            spokenIconLayer.contents = style.waveformIcon?.cgImage
            spokenLabel.font = style.captionFont
        }

        metaLabel.isHidden = !hasMeta
        if let collapsedMeta, promptsOnly {
            metaLabel.font = style.captionFont
            metaLabel.text = collapsedMeta
        }

        chevronLayer.isHidden = !promptsOnly
        if promptsOnly {
            chevronLayer.contents = (peeked ? style.chevronDown : style.chevronRight)?.cgImage
        }

        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let style else { return }
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let topPad: CGFloat = promptsOnly ? 4 : 0
        let trailingRoom: CGFloat = promptsOnly ? 24 : 0
        let textX = col.x + 13
        let textW = max(col.width - 13 - trailingRoom, 40)

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        var y = topPad
        let barStart = y
        if pictures > 0 {
            let h = ceil(style.subheadlineFont.lineHeight)
            let iw = style.photoIcon?.size.width ?? 16
            let ih = style.photoIcon?.size.height ?? 14
            photoIconLayer.frame = CGRect(x: textX, y: floor(y + (h - ih) / 2), width: iw, height: ih)
            photoLabel.frame = CGRect(x: textX + iw + 6, y: y, width: max(textW - iw - 6, 0), height: h)
            y += h + (hasWords ? 6 : 0)
        }
        if hasWords {
            let h = ceil(headingLabel.sizeThatFits(CGSize(width: textW, height: .greatestFiniteMagnitude)).height)
            headingLabel.frame = CGRect(x: textX, y: y, width: textW, height: h)
            y += h
        }
        barLayer.frame = CGRect(x: col.x, y: barStart, width: 3, height: max(y - barStart, 18))

        if spoken {
            y += 4
            let h = ceil(style.captionFont.lineHeight)
            let iw = style.waveformIcon?.size.width ?? 14
            let ih = style.waveformIcon?.size.height ?? 14
            spokenIconLayer.frame = CGRect(x: textX, y: floor(y + (h - ih) / 2), width: iw, height: ih)
            spokenLabel.frame = CGRect(x: textX + iw + 5, y: y, width: max(textW - iw - 5, 0), height: h)
            y += h
        }
        if hasMeta {
            y += 5
            let h = ceil(style.captionFont.lineHeight)
            metaLabel.frame = CGRect(x: textX, y: y, width: textW, height: h)
            y += h
        }
        if promptsOnly, let chev = peeked ? style.chevronDown : style.chevronRight {
            let midY = (contentView.bounds.height - bottomPadding) / 2
            chevronLayer.frame = CGRect(
                x: col.x + col.width - chev.size.width,
                y: floor(midY - chev.size.height / 2),
                width: chev.size.width, height: chev.size.height
            )
        }
        CATransaction.commit()
    }
}

/// Code block cell: stretchable rounded card background, language header + Copy button,
/// and horizontal `UIScrollView` containing a monospaced `UILabel`.
final class ChatCodeCell: UITableViewCell {
    static let reuseID = "ChatCode"

    private let cardView = UIImageView()
    private let languageLabel = UILabel()
    private let copyButton = UIButton(type: .system)
    private let scrollView = UIScrollView()
    private let codeLabel = UILabel()

    private var codeText = ""
    private var codeMetrics: (height: CGFloat, maxWidth: CGFloat) = (20, 100)
    private var bottomPadding: CGFloat = 12
    private var style: ChatRowStyle?
    private var copiedTask: Task<Void, Never>?

    static func height(text: String, bottomPadding: CGFloat, style: ChatRowStyle) -> CGFloat {
        let headerH = max(24, ceil(style.captionMonoFont.lineHeight)) + 12
        let (codeH, _) = style.measureCode(text)
        return headerH + codeH + 10 + bottomPadding
    }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear

        cardView.isUserInteractionEnabled = false
        contentView.addSubview(cardView)

        languageLabel.textColor = .secondaryLabel
        contentView.addSubview(languageLabel)

        var config = UIButton.Configuration.plain()
        config.imagePadding = 4
        config.contentInsets = NSDirectionalEdgeInsets(top: 2, leading: 6, bottom: 2, trailing: 6)
        copyButton.configuration = config
        copyButton.addTarget(self, action: #selector(copyCode), for: .touchUpInside)
        contentView.addSubview(copyButton)

        scrollView.showsHorizontalScrollIndicator = false
        scrollView.showsVerticalScrollIndicator = false
        scrollView.alwaysBounceHorizontal = false
        contentView.addSubview(scrollView)

        codeLabel.backgroundColor = .clear
        codeLabel.numberOfLines = 0
        codeLabel.lineBreakMode = .byClipping
        codeLabel.textColor = .label
        scrollView.addSubview(codeLabel)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(language: String?, text: String, bottomPadding: CGFloat, style: ChatRowStyle) {
        self.style = style
        self.bottomPadding = bottomPadding
        cardView.image = style.codeCardImage
        languageLabel.font = style.captionMonoFont
        languageLabel.text = language ?? "code"

        if codeText != text || codeLabel.font != style.codeFont {
            copiedTask?.cancel()
            codeText = text
            codeMetrics = style.measureCode(text)
            codeLabel.font = style.codeFont
            codeLabel.text = text
            scrollView.contentOffset = .zero
            setCopyAppearance(copied: false, font: style.captionFont)
        }
        setNeedsLayout()
    }

    private func setCopyAppearance(copied: Bool, font: UIFont) {
        var config = copyButton.configuration ?? .plain()
        config.attributedTitle = AttributedString(copied ? "Copied" : "Copy", attributes: AttributeContainer([.font: font]))
        config.image = UIImage(systemName: copied ? "checkmark" : "doc.on.doc", withConfiguration: UIImage.SymbolConfiguration(font: font))
        copyButton.configuration = config
    }

    @objc private func copyCode() {
        UIPasteboard.general.string = codeText
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        guard let font = style?.captionFont else { return }
        setCopyAppearance(copied: true, font: font)
        copiedTask?.cancel()
        copiedTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(1.5))
            guard !Task.isCancelled, let self, let font = self.style?.captionFont else { return }
            self.setCopyAppearance(copied: false, font: font)
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let style else { return }
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let cardH = max(contentView.bounds.height - bottomPadding, 0)
        cardView.frame = CGRect(x: col.x, y: 0, width: col.width, height: cardH)

        let headerH = max(24, ceil(style.captionMonoFont.lineHeight))
        let copySize = copyButton.sizeThatFits(CGSize(width: 110, height: headerH))
        copyButton.frame = CGRect(x: col.x + col.width - 10 - copySize.width, y: 6, width: copySize.width, height: headerH)
        languageLabel.frame = CGRect(x: col.x + 12, y: 6, width: max(col.width - 24 - copySize.width - 8, 40), height: headerH)

        let codeY = headerH + 10
        let codeH = max(cardH - codeY - 10, codeMetrics.height)
        scrollView.frame = CGRect(x: col.x, y: codeY, width: col.width, height: codeH)
        let contentW = max(col.width, codeMetrics.maxWidth + 24)
        scrollView.contentSize = CGSize(width: contentW, height: codeH)
        codeLabel.frame = CGRect(x: 12, y: 0, width: contentW - 24, height: codeH)
    }
}

/// Folded 1-line tool steps bar (tap toggles expansion in `ChatTableController`).
final class ChatStepsCell: UITableViewCell {
    static let reuseID = "ChatSteps"

    private let iconLayer = makeStaticLayer()
    private let titleLabel = UILabel()
    private let chevronLayer = makeStaticLayer()
    private let dividerLayer = makeStaticLayer()
    private var style: ChatRowStyle?
    private var expanded = false
    private var bottomPadding: CGFloat = 12

    static func height(bottomPadding: CGFloat, style: ChatRowStyle) -> CGFloat {
        ceil(style.subheadlineFont.lineHeight) + 17 + bottomPadding
    }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        titleLabel.textColor = .secondaryLabel
        titleLabel.lineBreakMode = .byTruncatingTail
        for layer in [iconLayer, chevronLayer, dividerLayer] { contentView.layer.addSublayer(layer) }
        contentView.addSubview(titleLabel)
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(tools: [Tool], expanded: Bool, bottomPadding: CGFloat, style: ChatRowStyle) {
        self.style = style
        self.expanded = expanded
        self.bottomPadding = bottomPadding
        let scale = traitCollection.displayScale
        for layer in [iconLayer, chevronLayer, dividerLayer] { layer.contentsScale = scale }
        iconLayer.contents = style.stepsIcon?.cgImage
        titleLabel.font = style.subheadlineFont
        let text = ChatTurn.stepsLine(tools)
        titleLabel.text = text
        chevronLayer.contents = (expanded ? style.chevronDown : style.chevronRight)?.cgImage
        dividerLayer.backgroundColor = UIColor.separator.resolvedColor(with: traitCollection).cgColor
        accessibilityLabel = text
        accessibilityHint = expanded ? "Hides steps" : "Shows steps"
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let style else { return }
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let rowH = ceil(style.subheadlineFont.lineHeight) + 8
        let midY = rowH / 2
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let isz = style.stepsIcon?.size ?? CGSize(width: 16, height: 14)
        iconLayer.frame = CGRect(x: col.x, y: floor(midY - isz.height / 2), width: isz.width, height: isz.height)
        var rightX = col.x + col.width
        if let chev = expanded ? style.chevronDown : style.chevronRight {
            rightX -= chev.size.width
            chevronLayer.frame = CGRect(x: rightX, y: floor(midY - chev.size.height / 2), width: chev.size.width, height: chev.size.height)
            rightX -= 8
        }
        let tx = col.x + isz.width + 8
        titleLabel.frame = CGRect(x: tx, y: 4, width: max(rightX - tx, 0), height: ceil(style.subheadlineFont.lineHeight))
        let hairline = 1 / max(traitCollection.displayScale, 1)
        dividerLayer.frame = CGRect(x: col.x, y: contentView.bounds.height - bottomPadding - hairline, width: col.width, height: hairline)
        CATransaction.commit()
    }
}

/// Folded 1-line file changes summary bar (tap toggles expansion in `ChatTableController`).
final class ChatChangesCollapsedCell: UITableViewCell {
    static let reuseID = "ChatChangesCollapsed"

    private let iconLayer = makeStaticLayer()
    private let titleLabel = UILabel()
    private let addedLabel = UILabel()
    private let removedLabel = UILabel()
    private let chevronLayer = makeStaticLayer()
    private var style: ChatRowStyle?
    private var bottomPadding: CGFloat = 12

    static func height(bottomPadding: CGFloat, style: ChatRowStyle) -> CGFloat {
        ceil(style.subheadlineFont.lineHeight) + 8 + bottomPadding
    }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        titleLabel.textColor = .secondaryLabel
        addedLabel.textColor = .systemGreen
        removedLabel.textColor = .systemRed
        for layer in [iconLayer, chevronLayer] { contentView.layer.addSublayer(layer) }
        for label in [titleLabel, addedLabel, removedLabel] { contentView.addSubview(label) }
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(files: [FileEdits], bottomPadding: CGFloat, style: ChatRowStyle) {
        self.style = style
        self.bottomPadding = bottomPadding
        let counts = files.reduce(into: LineCounts(added: 0, removed: 0)) {
            $0.added += $1.counts.added
            $0.removed += $1.counts.removed
        }
        let scale = traitCollection.displayScale
        iconLayer.contentsScale = scale
        chevronLayer.contentsScale = scale
        iconLayer.contents = style.filesIcon?.cgImage
        chevronLayer.contents = style.chevronRight?.cgImage
        titleLabel.font = style.subheadlineFont
        let text = "\(files.count) file\(files.count == 1 ? "" : "s") changed"
        titleLabel.text = text
        addedLabel.font = style.captionMonoFont
        addedLabel.text = "+\(counts.added)"
        addedLabel.isHidden = counts.added == 0
        removedLabel.font = style.captionMonoFont
        removedLabel.text = "−\(counts.removed)"
        removedLabel.isHidden = counts.removed == 0
        accessibilityLabel = text
        accessibilityHint = "Shows changed files"
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let style else { return }
        let col = ChatColumn.frame(in: contentView.bounds.width)
        let rowH = ceil(style.subheadlineFont.lineHeight) + 8
        let midY = rowH / 2
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let isz = style.filesIcon?.size ?? CGSize(width: 16, height: 16)
        iconLayer.frame = CGRect(x: col.x, y: floor(midY - isz.height / 2), width: isz.width, height: isz.height)
        var rightX = col.x + col.width
        if let chev = style.chevronRight {
            rightX -= chev.size.width
            chevronLayer.frame = CGRect(x: rightX, y: floor(midY - chev.size.height / 2), width: chev.size.width, height: chev.size.height)
            rightX -= 8
        }
        if !removedLabel.isHidden {
            let rw = ceil(removedLabel.sizeThatFits(CGSize(width: 80, height: rowH)).width)
            rightX -= rw
            removedLabel.frame = CGRect(x: rightX, y: 4, width: rw, height: rowH - 8)
            rightX -= 8
        }
        if !addedLabel.isHidden {
            let aw = ceil(addedLabel.sizeThatFits(CGSize(width: 80, height: rowH)).width)
            rightX -= aw
            addedLabel.frame = CGRect(x: rightX, y: 4, width: aw, height: rowH - 8)
            rightX -= 8
        }
        let tx = col.x + isz.width + 8
        titleLabel.frame = CGRect(x: tx, y: 4, width: max(rightX - tx, 0), height: ceil(style.subheadlineFont.lineHeight))
        CATransaction.commit()
    }
}
