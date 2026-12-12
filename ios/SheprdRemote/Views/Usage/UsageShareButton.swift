import LinkPresentation
import SheprdRemoteCore
import SwiftUI
import UIKit

/// The Usage screen's Share on X button: opens the design picker at once
/// with what the tab shows, which reads the summary and the cards it still
/// lacks. Disabled while nothing can draw the card.
struct UsageShareButton<Sheet: View>: View {
    let enabled: Bool
    /// What the card shows, for VoiceOver.
    let hint: String
    @ViewBuilder let sheet: () -> Sheet

    @State private var picking = false

    var body: some View {
        Button {
            picking = true
        } label: {
            Image(systemName: "square.and.arrow.up")
        }
        .disabled(!enabled)
        .accessibilityLabel("Share on X")
        .accessibilityHint(hint)
        .task(id: enabled) { await followLaunchArgument() }
        .sheet(isPresented: $picking) { sheet() }
    }

    /// `-usageShare YES` opens the picker once it can, for screenshots,
    /// after the screen's own presentation settles: presenting while it
    /// still animates in would dismiss it.
    private func followLaunchArgument() async {
        #if DEBUG
        guard !UsageShareLaunch.followed, enabled, UserDefaults.standard.bool(forKey: "usageShare") else { return }
        try? await Task.sleep(for: .seconds(1))
        guard !Task.isCancelled, !UsageShareLaunch.followed else { return }
        UsageShareLaunch.followed = true
        picking = true
        #endif
    }
}

#if DEBUG
/// Whether `-usageShare YES` has opened the picker yet.
@MainActor
private enum UsageShareLaunch {
    static var followed = false
}
#endif

/// The button's view, for the share sheet to present from and, on iPad, to
/// point its popover at.
@MainActor
final class ShareAnchor {
    fileprivate weak var view: UIView?

    /// Presents the share sheet over whatever shows; `completed` runs once
    /// the person shared, not when they cancel.
    func present(items: [Any], completed: (@MainActor () -> Void)? = nil) {
        guard let view, var top = view.window?.rootViewController else { return }
        while let presented = top.presentedViewController, !presented.isBeingDismissed { top = presented }
        let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
        sheet.completionWithItemsHandler = { _, done, _, _ in
            if done { MainActor.assumeIsolated { completed?() } }
        }
        if let popover = sheet.popoverPresentationController {
            popover.sourceView = view
            popover.sourceRect = view.bounds
        }
        top.present(sheet, animated: true)
    }
}

struct ShareAnchorView: UIViewRepresentable {
    let anchor: ShareAnchor

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        anchor.view = view
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        anchor.view = view
    }
}

/// The card as a share item, previewed at the top of the sheet as the card
/// rather than as the text that goes with it.
final class ShareCardItem: NSObject, UIActivityItemSource {
    let image: UIImage

    init(image: UIImage) {
        self.image = image
    }

    func activityViewControllerPlaceholderItem(_ controller: UIActivityViewController) -> Any { image }

    func activityViewController(_ controller: UIActivityViewController, itemForActivityType type: UIActivity.ActivityType?) -> Any? {
        image
    }

    func activityViewControllerLinkMetadata(_ controller: UIActivityViewController) -> LPLinkMetadata? {
        let metadata = LPLinkMetadata()
        metadata.title = "My Sheprd card"
        metadata.imageProvider = NSItemProvider(object: image)
        return metadata
    }
}
