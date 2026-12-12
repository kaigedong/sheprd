import Foundation

/// The looks of the You share card, as `GET /api/v2/usage/you/card`
/// takes them in `design`. An older computer ignores the parameter and
/// draws Classic.
public enum YouCardDesign: String, ShareCardDesign {
    case classic
    case receipt
    case story
    case grid

    /// The design a person sees first, before picking one.
    public static let preferred: YouCardDesign = .classic

    public var title: String {
        switch self {
        case .classic: "Classic"
        case .receipt: "Receipt"
        case .story: "Story"
        case .grid: "Grid"
        }
    }

    /// One short line on what the card shows.
    public var blurb: String {
        switch self {
        case .classic: "Leverage, tiles, a bar per day"
        case .receipt: "A till receipt of your span"
        case .story: "Portrait, for stories"
        case .grid: "A square per day"
        }
    }

    /// The card's size in pixels, as the computer draws it.
    public var pixelSize: (width: Int, height: Int) {
        switch self {
        case .classic, .grid: (1200, 675)
        case .receipt: (1080, 1350)
        case .story: (1080, 1920)
        }
    }

    /// The bundled sample card's resource name, for demo computers.
    public var demoResource: String { "you-card-demo-\(rawValue)" }
}
