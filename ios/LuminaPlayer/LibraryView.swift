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
    @State private var urlMode: QueueImportMode = .open
    @State private var showM3uImporter = false
    @State private var m3uImportEnqueue = false
    @State private var showExporter = false
    @State private var pendingExport: M3UDocument?
    @State private var exportFilename = "queue.m3u"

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
                    .pointerFeedback()
                }
                .padding(10)
                .background(Color.orange.opacity(0.12))
            }
            content
        }
        .navigationTitle(model.t("Queue"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                queueMenu
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button {
                        importMode = .open
                        showImporter = true
                    } label: {
                        Label(model.t("IOSOpenFiles"), systemImage: "folder")
                    }
                    Button {
                        importMode = .enqueue
                        showImporter = true
                    } label: {
                        Label(model.t("IOSAddFilesToQueue"), systemImage: "text.badge.plus")
                    }
                    Button {
                        urlMode = .open
                        model.isURLSheetPresented = true
                    } label: {
                        Label(model.t("OpenUrlTitle"), systemImage: "link")
                    }
                    Button {
                        urlMode = .enqueue
                        model.isURLSheetPresented = true
                    } label: {
                        Label(model.t("IOSAddUrlToQueue"), systemImage: "link.badge.plus")
                    }
                    if !items.isEmpty {
                        Divider()
                        Button(role: .destructive) {
                            model.clearPlaylist()
                        } label: {
                            Label(model.t("IOSClearQueue"), systemImage: "trash")
                        }
                    }
                } label: {
                    Label(model.t("Add"), systemImage: "plus")
                }
                .pointerFeedback()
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
        .sheet(
            isPresented: Binding(
                get: { model.isURLSheetPresented },
                set: { model.isURLSheetPresented = $0 }
            )
        ) {
            URLInputSheet(enqueue: urlMode == .enqueue)
        }
    }

    private var queueMenu: some View {
        Menu {
            Button {
                model.sortQueue("title_asc")
            } label: {
                Text(model.t("OsdQueueSortTitleAsc"))
            }
            Button {
                model.sortQueue("title_desc")
            } label: {
                Text(model.t("OsdQueueSortTitleDesc"))
            }
            Button {
                model.sortQueue("duration_asc")
            } label: {
                Text(model.t("OsdQueueSortDurationAsc"))
            }
            Button {
                model.sortQueue("duration_desc")
            } label: {
                Text(model.t("OsdQueueSortDurationDesc"))
            }
            Divider()
            Button {
                model.reverseQueue()
            } label: {
                Label(model.t("QueueReverse"), systemImage: "arrow.up.arrow.down")
            }
            Button {
                model.deduplicateQueue()
            } label: {
                Label(model.t("QueueDeduplicate"), systemImage: "square.on.square")
            }
            Divider()
            Button {
                m3uImportEnqueue = false
                showM3uImporter = true
            } label: {
                Label(model.t("PlaylistImport"), systemImage: "square.and.arrow.down")
            }
            Button {
                m3uImportEnqueue = true
                showM3uImporter = true
            } label: {
                Label(model.t("IOSEnqueueM3u"), systemImage: "square.and.arrow.down.on.square")
            }
            if !items.isEmpty {
                Button {
                    if let data = model.prepareM3UExport(playlistId: nil) {
                        pendingExport = M3UDocument(data: data)
                        exportFilename = "queue.m3u"
                        showExporter = true
                    }
                } label: {
                    Label(model.t("PlaylistExport"), systemImage: "square.and.arrow.up")
                }
            }
        } label: {
            Label(model.t("Queue"), systemImage: "arrow.up.arrow.down.circle")
        }
        .pointerFeedback()
    }

    @ViewBuilder
    private var content: some View {
        Group {
            if items.isEmpty {
                ContentUnavailableView {
                    Label(model.t("IOSNoMediaInQueue"), systemImage: "music.note.list")
                } description: {
                    Text(model.t("IOSOpenLocalOrUrlHint"))
                } actions: {
                    Button {
                        importMode = .open
                        showImporter = true
                    } label: {
                        Text(model.t("IOSOpenFiles"))
                    }
                    Button {
                        urlMode = .open
                        model.isURLSheetPresented = true
                    } label: {
                        Text(model.t("OpenUrlTitle"))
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
                                    .foregroundStyle(cursor == index ? model.accentColor : Color.secondary)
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
                        .pointerFeedback()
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
            return model.tf("IOSFileDescriptor", "\(fd)")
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
                Section(model.t("IOSDirectUrlSection")) {
                    TextField(model.t("OpenUrlPlaceholder"), text: $urlText)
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
                    Button {
                        if model.openURLText(urlText, enqueue: enqueue) {
                            dismiss()
                        } else {
                            validationText = model.errorMessage ?? model.t("IOSInvalidHttpUrl")
                        }
                    } label: {
                        Text(model.t(enqueue ? "IOSAddToQueue" : "CtxOpen"))
                    }
                }
            }
            .navigationTitle(model.t(enqueue ? "IOSAddUrlTitle" : "OpenUrlTitle"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button {
                        dismiss()
                    } label: {
                        Text(model.t("Cancel"))
                    }
                }
            }
        }
        .shortcutKeyBridge(model: model)
    }
}
