import SheprdRemoteCore
import UIKit

/// The fonts, line limits, and art Home's rows share, for one text size
/// and appearance. A change to either, or to the line settings, makes a
/// new style, and with it new layouts: each row's layout is cached per
/// style (`HomeRowContent.layout`).
@MainActor
final class HomeRowStyle {
    let art: HomeRowArt
    let titleLines: Int
    let detailLines: Int
    let differentiateWithoutColor: Bool
    let title: UIFont
    let titleBold: UIFont
    let detail: UIFont
    /// A chat's status line, with digits that hold still as they count.
    let status: UIFont
    /// The side of the status line's glyph, which grows with the text.
    let glyphSide: CGFloat
    let time: UIFont
    let timeBold: UIFont
    let pill: UIFont
    let tag: UIFont
    let chevron: UIImage?
    /// The chevron painted in its color, for a layer.
    let chevronImage: UIImage?
    /// A question card's title, place, status, and problem.
    let cardTitle: UIFont
    let caption: UIFont
    let captionSemibold: UIFont
    let footnote: UIFont
    /// Card buttons measured so far (`buttonSize`).
    var buttonSizes: [String: CGSize] = [:]
    let measuringButton = UIButton(type: .system)
    private let category: UIContentSizeCategory
    private let appearance: UIUserInterfaceStyle
    private let scale: CGFloat

    /// Room above and below a row's text, as a list row leaves it.
    nonisolated static let verticalPadding: CGFloat = 11
    /// The shortest a row may be, a list row's.
    nonisolated static let minimumHeight: CGFloat = 44
    /// Width of the leading status rail capsule.
    nonisolated static let railWidth: CGFloat = Tokens.Size.statusRail
    /// Offset from the row's leading text edge to the rail's leading edge.
    nonisolated static let railInset: CGFloat = 11
    /// Side of the status symbol shown in place of the capsule when
    /// Differentiate Without Color is enabled.
    nonisolated static let railSymbolSide: CGFloat = Tokens.Icon.xs
    /// Offset from the row's leading text edge to the status symbol's leading edge.
    nonisolated static let railSymbolInset: CGFloat = 16
    /// Diameter of the unread dot paired before the trailing timestamp.
    nonisolated static let dotSide: CGFloat = Tokens.Size.unreadDot
    /// Space between the unread dot and its paired timestamp.
    nonisolated static let dotGap: CGFloat = 4
    /// Between items on a line.
    nonisolated static let itemGap: CGFloat = 6
    /// Between the title, preview, footer, and tag lines.
    nonisolated static let lineGap: CGFloat = 3
    /// Between the status line's glyph and its words.
    nonisolated static let glyphGap: CGFloat = Tokens.Space.s
    /// Above the button under a row.
    nonisolated static let buttonGap: CGFloat = Tokens.Space.m
    /// Between the text and the disclosure chevron.
    nonisolated static let chevronGap: CGFloat = 10
    /// Between tag pills, across and down.
    nonisolated static let tagGap: CGFloat = 4

    init(
        traits: UITraitCollection,
        titleLines: Int,
        detailLines: Int,
        differentiateWithoutColor: Bool = UIAccessibility.shouldDifferentiateWithoutColor
    ) {
        art = HomeRowArt(traits: traits)
        self.titleLines = RowLines.clamped(titleLines)
        self.detailLines = RowLines.clamped(detailLines)
        self.differentiateWithoutColor = differentiateWithoutColor
        category = traits.preferredContentSizeCategory
        appearance = traits.userInterfaceStyle
        scale = traits.displayScale
        title = .preferredFont(forTextStyle: .body, compatibleWith: traits)
        titleBold = Self.weighted(title, .semibold)
        detail = .preferredFont(forTextStyle: .subheadline, compatibleWith: traits)
        glyphSide = max(round(UIFontMetrics(forTextStyle: .caption1).scaledValue(for: Tokens.Icon.xs, compatibleWith: traits)), Tokens.Icon.xs)
        let footnote = UIFont.preferredFont(forTextStyle: .footnote, compatibleWith: traits)
        time = .monospacedDigitSystemFont(ofSize: footnote.pointSize, weight: .regular)
        timeBold = .monospacedDigitSystemFont(ofSize: footnote.pointSize, weight: .semibold)
        let caption = UIFont.preferredFont(forTextStyle: .caption1, compatibleWith: traits)
        status = .monospacedDigitSystemFont(ofSize: caption.pointSize, weight: .medium)
        pill = .monospacedDigitSystemFont(ofSize: caption.pointSize, weight: .semibold)
        tag = Self.weighted(caption, .semibold)
        chevron = art.symbol("chevron.right", font: footnote, weight: .semibold)
        chevronImage = art.painted("chevron.right", font: footnote, color: .tertiaryLabel, weight: .semibold)
        cardTitle = Self.weighted(.preferredFont(forTextStyle: .subheadline, compatibleWith: traits), .semibold)
        self.caption = caption
        captionSemibold = Self.weighted(caption, .semibold)
        self.footnote = footnote
    }

    /// Whether this style still serves `traits` and those line settings.
    func serves(_ traits: UITraitCollection, titleLines: Int, detailLines: Int) -> Bool {
        category == traits.preferredContentSizeCategory && appearance == traits.userInterfaceStyle
            && scale == traits.displayScale
            && differentiateWithoutColor == UIAccessibility.shouldDifferentiateWithoutColor
            && self.titleLines == RowLines.clamped(titleLines) && self.detailLines == RowLines.clamped(detailLines)
    }

    private static func weighted(_ font: UIFont, _ weight: UIFont.Weight) -> UIFont {
        let descriptor = font.fontDescriptor.addingAttributes([.traits: [UIFontDescriptor.TraitKey.weight: weight]])
        return UIFont(descriptor: descriptor, size: font.pointSize)
    }
}

/// Measures text as a label draws it, without a label on screen.
@MainActor
enum TextMeasure {
    private static let label: UILabel = {
        let label = UILabel()
        label.lineBreakMode = .byTruncatingTail
        return label
    }()

    /// The height `text` takes in `lines` lines at most, `width` wide.
    static func height(_ text: NSAttributedString, width: CGFloat, lines: Int) -> CGFloat {
        guard width > 0, text.length > 0 else { return 0 }
        label.numberOfLines = lines
        label.attributedText = text
        let bounds = CGRect(x: 0, y: 0, width: width, height: .greatestFiniteMagnitude)
        return ceil(label.textRect(forBounds: bounds, limitedToNumberOfLines: lines).height)
    }

    /// The width `text` takes on one line.
    static func width(_ text: String, font: UIFont) -> CGFloat {
        ceil((text as NSString).size(withAttributes: [.font: font]).width)
    }
}
