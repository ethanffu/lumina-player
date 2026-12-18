import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

private enum QueueImportMode {
    case open
    case enqueue
}

struct LibraryView: View {
    @Environment(AppModel.self) private var model
    @State private var showImporter = false
    @State private var importMode: QueueImportMode = .open
    @State private var showURLSheet = false
    @State private var urlMode: QueueImportMode = .open

    private var items: [BridgePlaylistItem] {
        model.snapshot?.playlist.items ?? []
    }

    private var cursor: Int? {
        model.snapshot?.playlist.cursor
    }

    private var mediaTypes: [UTType] {
        var types: [UTType] = [.movie, .audio, .audiovisualContent]
        if let mkv = UTType(filenameExtension: "mkv") {
            types.append(mkv)
        }
        if let m4v = UTType(filenameExtension: "m4v") {
            types.append(m4v)
        }
        return types
    }

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(error)
                        .font(.footnote)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button {
                        model.dismissError()
                    } label: {
                        Image(systemName: "xmark")
                            .font(.caption)
                    }
                    .buttonStyle(.borderless)
                }
                .padding(10)
                .background(Color.orange.opacity(0.12))
            }
            content
        }
        .navigationTitle("Library")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button {
                        importMode = .open
                        showImporter = true
                    } label: {
                        Label("Open Files", systemImage: "folder")
                    }
                    Button {
                        importMode = .enqueue
                        showImporter = true
                    } label: {
                        Label("Add Files to Queue", systemImage: "text.badge.plus")
                    }
                    Button {
                        urlMode = .open
                        showURLSheet = true
                    } label: {
                        Label("Open URL", systemImage: "link")
                    }
                    Button {
                        urlMode = .enqueue
                        showURLSheet = true
                    } label: {
                        Label("Add URL to Queue", systemImage: "link.badge.plus")
                    }
                    if !items.isEmpty {
                        Divider()
                        Button(role: .destructive) {
                            model.clearPlaylist()
                        } label: {
                            Label("Clear Queue", systemImage: "trash")
                        }
                    }
                } label: {
                    Label("Add", systemImage: "plus")
                }
            }
        }
        .fileImporter(
            isPresented: $showImporter,
            allowedContentTypes: mediaTypes,
            allowsMultipleSelection: true
        ) { result in
            switch result {
            case .success(let urls):
                model.importFiles(urls, enqueue: importMode == .enqueue)
            case .failure(let error):
                model.errorMessage = error.localizedDescription
            }
        }
        .sheet(isPresented: $showURLSheet) {
            URLInputSheet(enqueue: urlMode == .enqueue)
        }
    }

    @ViewBuilder
    private var content: some View {
        Group {
            if items.isEmpty {
                ContentUnavailableView {
                    Label("No Media in Queue", systemImage: "music.note.list")
                } description: {
                    Text("Open local files or add a direct http(s)/HLS URL to start playing.")
                } actions: {
                    Button("Open Files") {
                        importMode = .open
                        showImporter = true
                    }
                    Button("Open URL") {
                        urlMode = .open
                        showURLSheet = true
                    }
                }
            } else {
                List {
                    ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                        Button {
                            model.playPlaylistIndex(index)
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: cursor == index ? "play.circle.fill" : "film")
                                    .foregroundStyle(cursor == index ? Color.accentColor : Color.secondary)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(displayTitle(for: item))
                                        .font(.body)
                                        .foregroundStyle(.primary)
                                    Text(sourceDescription(item.source))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                                Spacer()
                                if let duration = item.duration, duration > 0 {
                                    Text(Self.formatTime(duration))
                                        .font(.caption.monospacedDigit())
                                        .foregroundStyle(.secondary)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    .onDelete { offsets in
                        for index in offsets.sorted(by: >) {
                            model.removePlaylistItem(at: index)
                        }
                    }
                }
                .listStyle(.plain)
            }
        }
    }

    private func displayTitle(for item: BridgePlaylistItem) -> String {
        if !item.title.isEmpty {
            return item.title
        }
        switch item.source {
        case .localPath(let path):
            return URL(fileURLWithPath: path).lastPathComponent
        case .uri(let uri):
            return uri
        case .fileDescriptor(_, let displayName):
            return displayName
        }
    }

    private func sourceDescription(_ source: MediaSource) -> String {
        switch source {
        case .localPath(let path):
            return path
        case .uri(let uri):
            return uri
        case .fileDescriptor(let fd, _):
            return "File descriptor \(fd)"
        }
    }

    static func formatTime(_ seconds: Double) -> String {
        guard seconds.isFinite, seconds >= 0 else { return "0:00" }
        let total = Int(seconds.rounded(.down))
        let hours = total / 3600
        let minutes = (total % 3600) / 60
        let secs = total % 60
        if hours > 0 {
            return String(format: "%d:%02d:%02d", hours, minutes, secs)
        }
        return String(format: "%d:%02d", minutes, secs)
    }
}

private struct URLInputSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let enqueue: Bool
    @State private var urlText = ""
    @State private var validationText: String?

    var body: some View {
        NavigationStack {
            Form {
                Section("Direct URL / HLS") {
                    TextField("https://example.com/stream.m3u8", text: $urlText)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.URL)
                }
                if let validationText {
                    Section {
                        Text(validationText)
                            .foregroundStyle(.red)
                    }
                }
                Section {
                    Button(enqueue ? "Add to Queue" : "Open") {
                        if model.openURLText(urlText, enqueue: enqueue) {
                            dismiss()
                        } else {
                            validationText = model.errorMessage ?? "Enter a valid URL."
                        }
                    }
                }
            }
            .navigationTitle(enqueue ? "Add URL" : "Open URL")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                }
            }
        }
    }
}
