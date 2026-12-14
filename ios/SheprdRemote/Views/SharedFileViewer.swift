import AVKit
import QuickLook
import SheprdRemoteCore
import SwiftUI
import UniformTypeIdentifiers

/// Own the downloaded copy for exactly as long as the viewer needs it.
final class PreviewFile: Sendable {
    let url: URL

    init(temporary: URL, filename: String) throws {
        let fs = FileManager.default
        let dir = fs.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fs.createDirectory(at: dir, withIntermediateDirectories: false)
        url = dir.appendingPathComponent(filename)
        do {
            try fs.moveItem(at: temporary, to: url)
        } catch {
            try? fs.removeItem(at: dir)
            throw error
        }
    }

    deinit { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
}

struct SharedFileViewer: View {
    let file: SharedFileLink
    let device: String
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var download: PreviewFile?
    @State private var problem: String?
    @State private var attempt = 0

    var body: some View {
        NavigationStack {
            Group {
                if file.isApp {
                    AppInstallView(file: file, device: device)
                } else if let download {
                    if UTType(filenameExtension: download.url.pathExtension)?.conforms(to: .movie) == true {
                        MoviePreview(url: download.url)
                    } else if FilePreview.canShow(download) {
                        FilePreview(file: download)
                    } else {
                        ContentUnavailableView("Preview Unavailable", systemImage: "doc",
                                               description: Text("Use Share to save or open this file."))
                    }
                } else if let problem {
                    ContentUnavailableView {
                        Label("Couldn’t Open File", systemImage: "doc")
                    } description: {
                        Text(problem)
                    } actions: {
                        Button("Try Again") { attempt += 1 }
                    }
                } else {
                    ProgressView("Downloading file…")
                }
            }
            .navigationTitle(file.isApp ? "Install App" : file.filename)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                if let download {
                    ToolbarItem(placement: .primaryAction) { ShareLink(item: download.url) }
                }
            }
        }
        .task(id: attempt) {
            // An app is installed, not downloaded and previewed.
            guard !file.isApp else { return }
            problem = nil
            do {
                let copy = try await model.fleet.call(device) { [file] client, token in
                    let url = try await client.download(file, bearer: token)
                    defer { try? FileManager.default.removeItem(at: url) }
                    return try PreviewFile(temporary: url, filename: file.filename)
                }
                try Task.checkCancellation()
                download = copy
            } catch {
                if !Task.isCancelled { problem = error.localizedDescription }
            }
        }
    }
}

struct MoviePreview: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = AVPlayer(url: url)
        controller.player?.play()
        return controller
    }

    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {}

    static func dismantleUIViewController(_ controller: AVPlayerViewController, coordinator: ()) {
        controller.player?.pause()
        controller.player = nil
    }
}

struct FilePreview: UIViewControllerRepresentable {
    let file: PreviewFile

    static func canShow(_ file: PreviewFile) -> Bool { QLPreviewController.canPreview(file.url as NSURL) }

    func makeCoordinator() -> Source { Source(file: file) }
    func makeUIViewController(context: Context) -> QLPreviewController {
        let controller = QLPreviewController()
        controller.dataSource = context.coordinator
        return controller
    }
    func updateUIViewController(_ controller: QLPreviewController, context: Context) {}

    final class Source: NSObject, QLPreviewControllerDataSource {
        let file: PreviewFile
        init(file: PreviewFile) { self.file = file }
        func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }
        func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> any QLPreviewItem {
            file.url as NSURL
        }
    }
}
