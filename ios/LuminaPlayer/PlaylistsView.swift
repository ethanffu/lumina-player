import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

private enum PlaylistDialog {
    case create
    case rename(SavedPlaylist)
    case saveQueue
}

struct PlaylistsView: View {
    @Environment(AppModel.self) private var model
    @State private var expandedSmart: SmartPlaylistKind?
    @State private var activeDialog: PlaylistDialog?
    @State private var dialogName = ""
    @State private var playlistPendingDelete: SavedPlaylist?
    @State private var pendingOverwriteName: String?
    @State private var showOverwriteConfirm = false
    @State private var showM3uImporter = false
    @State private var m3uImportEnqueue = false
    @State private var showExporter = false
    @State private var pendingExport: M3UDocument?
    @State private var exportFilename = "playlist.m3u"

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                P2ErrorBanner(message: error) {
                    model.dismissError()
                }
            }
            if !model.supportsPlaylists {
                ContentUnavailableView {
                    Label(model.t("ExemptActionUnavailable"), systemImage: "list.bullet.rectangle")
                } description: {
                    Text(model.t("IOSPlaylistsUnsupported"))
                }
            } else {
                playlistContent
            }
        }
        .navigationTitle(model.t("IOSPlaylistsTitle"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button {
                        dialogName = ""
                        activeDialog = .create
                    } label: {
                        Label(model.t("SavedNewPlaylist"), systemImage: "plus")
                    }
                    Button {
                        dialogName = ""
                        activeDialog = .saveQueue
                    } label: {
                        Label(model.t("SavedSaveQueue"), systemImage: "square.and.arrow.down")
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
                        Label(model.t("IOSEnqueueM3u"), systemImage: "text.badge.plus")
                    }
                    Button {
                        if let data = model.prepareM3UExport(playlistId: nil) {
                            pendingExport = M3UDocument(data: data)
                            exportFilename = "queue.m3u"
                            showExporter = true
                        }
                    } label: {
                        Label(model.t("PlaylistExport"), systemImage: "square.and.arrow.up")
                    }
                } label: {
                    Label(model.t("Add"), systemImage: "plus")
                }
                .pointerFeedback()
            }
        }
        .alert(
            dialogTitle,
            isPresented: Binding(
                get: { activeDialog != nil },
                set: { if !$0 { activeDialog = nil } }
            )
        ) {
            TextField(model.t("PlaylistNamePlaceholder"), text: $dialogName)
            Button(dialogConfirmKey) {
                confirmDialog()
            }
            Button(model.t("Cancel"), role: .cancel) {
                activeDialog = nil
            }
        } message: {
            Text(dialogMessage)
        }
        .fileImporter(
            isPresented: $showM3uImporter,
            allowedContentTypes: m3uContentTypes,
            allowsMultipleSelection: false
        ) { result in
            switch result {
            case .success(let urls):
                if let url = urls.first {
                    model.importM3uFile(url, enqueue: m3uImportEnqueue)
                }
            case .failure(let error):
                model.errorMessage = error.localizedDescription
            }
        }
        .fileExporter(
            isPresented: $showExporter,
            document: pendingExport,
            contentType: m3uContentType,
            defaultFilename: exportFilename
        ) { result in
            if case .failure(let error) = result {
                model.errorMessage = error.localizedDescription
            }
        }
        .confirmationDialog(
            model.t("PlaylistOverwriteTitle"),
            isPresented: $showOverwriteConfirm,
            titleVisibility: .visible
        ) {
            Button(model.t("Overwrite"), role: .destructive) {
                if let name = pendingOverwriteName {
                    model.saveQueueAsPlaylist(name: name, overwrite: true)
                }
                pendingOverwriteName = nil
            }
            Button(model.t("Cancel"), role: .cancel) {
                pendingOverwriteName = nil
            }
        } message: {
            Text(model.t("PlaylistOverwriteHint"))
        }
        .confirmationDialog(
            model.t("IOSDeletePlaylistTitle"),
            isPresented: Binding(
                get: { playlistPendingDelete != nil },
                set: { if !$0 { playlistPendingDelete = nil } }
            ),
            titleVisibility: .visible,
            presenting: playlistPendingDelete
        ) { playlist in
            Button(model.t("IOSDelete"), role: .destructive) {
                model.deleteSavedPlaylist(playlist)
                playlistPendingDelete = nil
            }
            Button(model.t("Cancel"), role: .cancel) {
                playlistPendingDelete = nil
            }
        } message: { playlist in
            Text(model.tf("IOSDeletePlaylistMessage", playlist.name))
        }
        .onAppear {
            model.refreshSavedPlaylists()
        }
    }

    private var dialogTitle: String {
        switch activeDialog {
        case .create: return model.t("PlaylistCreateTitle")
        case .rename: return model.t("PlaylistRenameTitle")
        case .saveQueue: return model.t("PlaylistSaveTitle")
        case .none: return model.t("Playlist")
        }
    }

    private var dialogMessage: String {
        switch activeDialog {
        case .create: return model.t("PlaylistCreateHint")
        case .rename: return model.t("PlaylistRenameHint")
        case .saveQueue: return model.t("PlaylistSaveHint")
        case .none: return ""
        }
    }

    private var dialogConfirmKey: String {
        switch activeDialog {
        case .create: return model.t("Create")
        case .rename: return model.t("Rename")
        case .saveQueue: return model.t("Save")
        case .none: return model.t("Save")
        }
    }

    private func confirmDialog() {
        let name = dialogName
        let dialog = activeDialog
        activeDialog = nil
        switch dialog {
        case .create:
            model.createSavedPlaylist(name)
        case .rename(let playlist):
            model.renameSavedPlaylist(playlist, to: name)
        case .saveQueue:
            let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else {
                model.errorMessage = model.t("PlaylistNameEmpty")
                return
            }
            if model.savedPlaylists.contains(where: { $0.name == trimmed }) {
                pendingOverwriteName = trimmed
                showOverwriteConfirm = true
            } else {
                model.saveQueueAsPlaylist(name: trimmed, overwrite: false)
            }
        case .none:
            break
        }
    }

    private var playlistContent: some View {
        List {
            smartPlaylistsSection
            savedPlaylistsSection
        }
        .listStyle(.insetGrouped)
    }

    private var smartPlaylistsSection: some View {
        Section {
            ForEach(SmartPlaylistKind.allCases) { kind in
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 8) {
                        Button {
                            if expandedSmart == kind {
                                expandedSmart = nil
                            } else {
                                expandedSmart = kind
                                model.loadSmartPlaylist(kind)
                            }
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: expandedSmart == kind ? "chevron.down" : "chevron.right")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Text(model.t(kind.titleKey))
                                    .foregroundStyle(.primary)
                                Spacer()
                                if expandedSmart == kind {
                                    Text("\(model.smartPlaylistItems[kind]?.count ?? 0)")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        Button {
                            model.playSmartPlaylist(kind)
                        } label: {
                            Image(systemName: "play.fill")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text(model.t("PlayAll")))
                        .pointerFeedback()
                        Button {
                            model.enqueueSmartPlaylist(kind)
                        } label: {
                            Image(systemName: "text.badge.plus")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text(model.t("Enqueue")))
                        .pointerFeedback()
                    }
                    if expandedSmart == kind {
                        let items = model.smartPlaylistItems[kind] ?? []
                        if items.isEmpty {
                            Text(model.t("SmartPlaylistEmpty"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        } else {
                            ForEach(items) { item in
                                HStack(spacing: 8) {
                                    Button {
                                        model.playLibraryItem(item)
                                    } label: {
                                        Text(item.title)
                                            .font(.footnote)
                                            .foregroundStyle(.primary)
                                            .lineLimit(1)
                                    }
                                    .buttonStyle(.plain)
                                    Spacer()
                                    P2DurationText(seconds: item.durationSecs)
                                }
                            }
                        }
                    }
                }
            }
        } header: {
            Text(model.t("SmartPlaylists"))
        }
    }

    private var savedPlaylistsSection: some View {
        Section {
            if model.savedPlaylists.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text(model.t("SavedEmpty"))
                    Text(model.t("SavedEmptyHint"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            } else {
                ForEach(model.savedPlaylists) { playlist in
                    VStack(alignment: .leading, spacing: 6) {
                        playlistHeader(playlist)
                        if model.selectedPlaylistID == playlist.id {
                            playlistItemsList(playlist)
                        }
                    }
                }
            }
        } header: {
            Text(model.t("Saved"))
        }
    }

    private func playlistHeader(_ playlist: SavedPlaylist) -> some View {
        HStack(spacing: 8) {
            Button {
                model.refreshPlaylistItems(playlist.id)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(playlist.name)
                        .foregroundStyle(.primary)
                    Text(
                        model.tf(
                            playlist.itemCount == 1 ? "ItemCountOne" : "ItemCountMany",
                            "\(playlist.itemCount)"
                        )
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Menu {
                Button {
                    model.playSavedPlaylistTrack(playlist.id, position: 0)
                } label: {
                    Label(model.t("PlayAll"), systemImage: "play.fill")
                }
                Button {
                    model.enqueueSavedPlaylist(playlist.id)
                } label: {
                    Label(model.t("Enqueue"), systemImage: "text.badge.plus")
                }
                Button {
                    model.appendCurrentToPlaylist(playlist)
                } label: {
                    Label(model.t("IOSAddCurrentToPlaylist"), systemImage: "plus.circle")
                }
                Divider()
                Button {
                    dialogName = playlist.name
                    activeDialog = .rename(playlist)
                } label: {
                    Label(model.t("PlaylistRenameTitle"), systemImage: "pencil")
                }
                Button {
                    if let data = model.prepareM3UExport(playlistId: playlist.id) {
                        pendingExport = M3UDocument(data: data)
                        exportFilename = "\(playlist.name).m3u"
                        showExporter = true
                    }
                } label: {
                    Label(model.t("PlaylistExport"), systemImage: "square.and.arrow.up")
                }
                Divider()
                Button(role: .destructive) {
                    playlistPendingDelete = playlist
                } label: {
                    Label(model.t("IOSDelete"), systemImage: "trash")
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .foregroundStyle(.secondary)
            }
            .pointerFeedback()
        }
    }

    @ViewBuilder
    private func playlistItemsList(_ playlist: SavedPlaylist) -> some View {
        if model.selectedPlaylistItems.isEmpty {
            Text(model.t("EmptyPlaylist"))
                .font(.caption)
                .foregroundStyle(.secondary)
        } else {
            ForEach(Array(model.selectedPlaylistItems.enumerated()), id: \.offset) { index, item in
                HStack(spacing: 8) {
                    Button {
                        model.playSavedPlaylistTrack(playlist.id, position: index)
                    } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(item.displayTitle)
                                .font(.footnote)
                                .foregroundStyle(.primary)
                                .lineLimit(2)
                            sourceText(item.source)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    P2DurationText(seconds: item.durationSecs)
                    Button {
                        model.removeSavedPlaylistItem(playlist.id, position: index)
                    } label: {
                        Image(systemName: "trash")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(Text(model.t("IOSDelete")))
                    .pointerFeedback()
                }
            }
        }
    }

    private func sourceText(_ source: MediaSource) -> Text {
        switch source {
        case .localPath(let path):
            return Text(path)
        case .uri(let uri):
            return Text(uri)
        case .fileDescriptor(let fd, _):
            return Text(model.tf("IOSFileDescriptor", "\(fd)"))
        }
    }
}
