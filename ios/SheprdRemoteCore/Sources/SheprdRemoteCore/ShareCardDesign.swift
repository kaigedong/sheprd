import Foundation

/// The looks a share card comes in, as the computer's card routes take
/// them in `design`. An older computer draws Classic whatever is asked.
public protocol ShareCardDesign: RawRepresentable, CaseIterable, Codable, Hashable, Identifiable, Sendable
where RawValue == String, AllCases: RandomAccessCollection {
    /// The design a person sees first, before picking one.
    static var preferred: Self { get }
    /// The design an older computer draws whatever is asked.
    static var classic: Self { get }
    var title: String { get }
    /// One short line on what the card shows.
    var blurb: String { get }
    /// The card's size in pixels, as the computer draws it.
    var pixelSize: (width: Int, height: Int) { get }
    /// The bundled sample card's resource name, for demo computers.
    var demoResource: String { get }
}

extension ShareCardDesign {
    public var id: String { rawValue }

    /// Width over height, for a placeholder while the card is read.
    public var aspectRatio: Double {
        let size = pixelSize
        return Double(size.width) / Double(size.height)
    }

    /// The response header naming the design the computer drew.
    public static var drawnHeader: String { "X-Sheprd-Card-Design" }

    /// The design a card was drawn in, from its `drawnHeader` value. A
    /// computer from before the designs sends none and draws Classic
    /// whatever was asked.
    public static func drawn(_ header: String?) -> Self {
        header.flatMap(Self.init(rawValue:)) ?? .classic
    }

    /// The design stored under `raw`, else the preferred one.
    public static func stored(_ raw: String?) -> Self {
        raw.flatMap(Self.init(rawValue:)) ?? preferred
    }
}

/// The looks of the cost card, as `POST /api/v2/usage/activity/card`
/// takes them in `design`.
public enum CostCardDesign: String, ShareCardDesign {
    case classic
    case receipt

    public static let preferred: CostCardDesign = .classic

    public var title: String {
        switch self {
        case .classic: "Classic"
        case .receipt: "Receipt"
        }
    }

    public var blurb: String {
        switch self {
        case .classic: "The total, tiles, a bar per day"
        case .receipt: "A token receipt by model"
        }
    }

    public var pixelSize: (width: Int, height: Int) {
        switch self {
        case .classic: (1200, 675)
        case .receipt: (1080, 1350)
        }
    }

    public var demoResource: String { "cost-card-demo-\(rawValue)" }
}
