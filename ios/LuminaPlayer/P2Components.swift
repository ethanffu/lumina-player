import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

let m3uContentType: UTType = UTType(filenameExtension: "m3u") ?? .plainText

let m3uContentTypes: [UTType] = {
    var types: [UTType] = []
    if let m3u = UTType(filenameExtension: "m3u") { types.append(m3u) }
    if let m3u8 = UTType(filenameExtension: "m3u8") { types.append(m3u8) }
    types.append(.plainText)
    return types
}()

/// Simple FileDocument wrapper so SwiftUI's file exporter writes M3U bytes
/// produced by the Rust core formatter to the user-chosen destination.
struct M3UDocument: FileDocument {
    static var readableContentTypes: [UTType] { [m3uContentType, .plainText] }

    var data: Data

    init(data: Data) {
        self.data = data
    }

    init(configuration: ReadConfiguration) throws {
        data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

/// Shared inline error banner used by the P2 screens.
struct P2ErrorBanner: View {
    let message: String
    let onDismiss: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
            Text(message)
                .font(.footnote)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.caption)
            }
            .buttonStyle(.borderless)
            .pointerFeedback()
        }
        .padding(10)
        .background(Color.orange.opacity(0.12))
    }
}

/// Shared inline notice banner used by the root shell for localized P2
/// status/confirmation feedback (scan complete, save/rename, queue ops, M3U).
struct P2NoticeBanner: View {
    let message: String
    let onDismiss: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "info.circle.fill")
                .foregroundStyle(.blue)
            Text(message)
                .font(.footnote)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.caption)
            }
            .buttonStyle(.borderless)
            .pointerFeedback()
        }
        .padding(10)
        .background(Color.blue.opacity(0.12))
    }
}

/// Placeholder artwork tile used by library grid/list rows. iOS does not
/// implement seek-thumbnail/artwork extraction, so tiles stay placeholder-only
/// (capability honesty: no `seek_thumbnails` claim).
struct MediaArtworkPlaceholder: View {
    let item: LibraryMediaItem
    let accent: Color

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [accent.opacity(0.45), Color.secondary.opacity(0.18)],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                )
            Image(systemName: item.isAudio ? "music.note" : "film")
                .font(.title2)
                .foregroundStyle(.white.opacity(0.9))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            if item.progressFraction > 0 {
                GeometryReader { geometry in
                    Capsule()
                        .fill(Color.white.opacity(0.9))
                        .frame(
                            width: max(2, geometry.size.width * CGFloat(item.progressFraction)),
                            height: 3
                        )
                }
                .frame(height: 3)
                .padding(6)
            }
        }
        .aspectRatio(16.0 / 9.0, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

struct P2DurationText: View {
    let seconds: Double?

    var body: some View {
        if let seconds, seconds.isFinite, seconds > 0 {
            Text(DurationFormatter.format(seconds))
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }
}

struct FavoriteHeartButton: View {
    @Environment(AppModel.self) private var model
    let isFavorite: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: isFavorite ? "heart.fill" : "heart")
                .foregroundStyle(isFavorite ? Color.red : Color.secondary)
        }
        .buttonStyle(.borderless)
        .accessibilityLabel(Text(model.t(isFavorite ? "Unfavorite" : "AddToFavorites")))
        .pointerFeedback()
    }
}
