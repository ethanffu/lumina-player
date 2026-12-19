import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

private enum PlaylistDialog {
    case create
    case rename(SavedPlaylist)
    case saveQueue
}

private struct SmartPlaylistEditorContext: Identifiable {
    let id = UUID()
    let editingId: Int64?
    let initialDraft: CustomSmartPlaylistDraft
}

struct PlaylistsView: View {
    @Environment(AppModel.self) private var model
    @State private var expandedSmart: SmartPlaylistKind?
    @State private var expandedCustomSmart: Int64?
    @State private var smartPlaylistEditor: SmartPlaylistEditorContext?
    @State private var smartPlaylistPendingDelete: CustomSmartPlaylist?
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
        .navigationTitle(model.t(AppKeyAliases.playlistsTitle))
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
                        smartPlaylistEditor = SmartPlaylistEditorContext(
                            editingId: nil,
                            initialDraft: CustomSmartPlaylistDraft()
                        )
                    } label: {
                        Label(model.t("SmartPlaylistNew"), systemImage: "sparkles")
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
            Button(model.t("Delete"), role: .destructive) {
                model.deleteSavedPlaylist(playlist)
                playlistPendingDelete = nil
            }
            Button(model.t("Cancel"), role: .cancel) {
                playlistPendingDelete = nil
            }
        } message: { playlist in
            Text(model.tf("IOSDeletePlaylistMessage", playlist.name))
        }
        .confirmationDialog(
            model.t("IOSDeleteSmartPlaylistTitle"),
            isPresented: Binding(
                get: { smartPlaylistPendingDelete != nil },
                set: { if !$0 { smartPlaylistPendingDelete = nil } }
            ),
            titleVisibility: .visible,
            presenting: smartPlaylistPendingDelete
        ) { playlist in
            Button(model.t("Delete"), role: .destructive) {
                _ = model.deleteCustomSmartPlaylist(playlist)
                if expandedCustomSmart == playlist.id { expandedCustomSmart = nil }
                smartPlaylistPendingDelete = nil
            }
            Button(model.t("Cancel"), role: .cancel) {
                smartPlaylistPendingDelete = nil
            }
        } message: { playlist in
            Text(model.tf("IOSDeleteSmartPlaylistMessage", playlist.name))
        }
        .sheet(item: $smartPlaylistEditor) { context in
            SmartPlaylistEditorView(
                editingId: context.editingId,
                initialDraft: context.initialDraft
            )
        }
        .onAppear {
            model.refreshLibraryFolders()
            model.refreshSavedPlaylists()
            model.refreshCustomSmartPlaylists()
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
            customSmartPlaylistsSection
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

    private var customSmartPlaylistsSection: some View {
        Section {
            Button {
                smartPlaylistEditor = SmartPlaylistEditorContext(
                    editingId: nil,
                    initialDraft: CustomSmartPlaylistDraft()
                )
            } label: {
                Label(model.t("SmartPlaylistNew"), systemImage: "plus.circle")
            }
            .pointerFeedback()
            ForEach(model.customSmartPlaylists) { playlist in
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 8) {
                        Button {
                            if expandedCustomSmart == playlist.id {
                                expandedCustomSmart = nil
                            } else {
                                expandedCustomSmart = playlist.id
                                model.loadCustomSmartPlaylist(playlist.id)
                            }
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: expandedCustomSmart == playlist.id ? "chevron.down" : "chevron.right")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Text(playlist.name)
                                    .foregroundStyle(.primary)
                                Spacer()
                                Text(
                                    model.tf(
                                        (playlist.itemCount ?? 0) == 1 ? "ItemCountOne" : "ItemCountMany",
                                        "\(playlist.itemCount ?? 0)"
                                    )
                                )
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        Button {
                            model.playCustomSmartPlaylist(playlist.id)
                        } label: {
                            Image(systemName: "play.fill")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text(model.t("PlayAll")))
                        .pointerFeedback()
                        Button {
                            model.enqueueCustomSmartPlaylist(playlist.id)
                        } label: {
                            Image(systemName: "text.badge.plus")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text(model.t("Enqueue")))
                        .pointerFeedback()
                        Menu {
                            Button {
                                smartPlaylistEditor = SmartPlaylistEditorContext(
                                    editingId: playlist.id,
                                    initialDraft: playlist.draft
                                )
                            } label: {
                                Label(model.t("SmartPlaylistEditTitle"), systemImage: "pencil")
                            }
                            Button {
                                let existingNames = model.customSmartPlaylists.map(\.name)
                                var draft = playlist.draft
                                draft.name = SmartPlaylistNaming.duplicateName(
                                    locale: model.appLocale,
                                    existing: existingNames,
                                    base: playlist.name
                                )
                                smartPlaylistEditor = SmartPlaylistEditorContext(
                                    editingId: nil,
                                    initialDraft: draft
                                )
                            } label: {
                                Label(model.t("IOSDuplicate"), systemImage: "plus.square.on.square")
                            }
                            Divider()
                            Button(role: .destructive) {
                                smartPlaylistPendingDelete = playlist
                            } label: {
                                Label(model.t("Delete"), systemImage: "trash")
                            }
                        } label: {
                            Image(systemName: "ellipsis.circle")
                                .foregroundStyle(.secondary)
                        }
                        .pointerFeedback()
                    }
                    if expandedCustomSmart == playlist.id {
                        let items = model.customSmartPlaylistItems[playlist.id] ?? []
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
                    Label(model.t("AddCurrent"), systemImage: "plus.circle")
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
                    Label(model.t("Delete"), systemImage: "trash")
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
                    .accessibilityLabel(Text(model.t("Delete")))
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

private struct SmartPlaylistEditorView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let editingId: Int64?
    @State private var form: CustomSmartPlaylistFormValues
    @State private var previewItems: [LibraryMediaItem]?
    @State private var validationMessage: String?

    init(editingId: Int64?, initialDraft: CustomSmartPlaylistDraft) {
        self.editingId = editingId
        _form = State(initialValue: CustomSmartPlaylistFormValues(draft: initialDraft))
    }

    private var isEditing: Bool { editingId != nil }

    private var missingFolderSelection: Bool {
        form.folderIds.contains { id in
            !model.libraryFolders.contains { $0.id == id }
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(model.t(isEditing ? "SmartPlaylistEditHint" : "SmartPlaylistCreateHint"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    fieldCaption("SmartPlaylistNamePlaceholder")
                    TextField(model.t("SmartPlaylistNamePlaceholder"), text: $form.name)
                }
                Section {
                    fieldCaption("SmartPlaylistQueryLabel")
                    TextField(model.t("SmartPlaylistQueryPlaceholder"), text: $form.query)
                    fieldCaption("SmartPlaylistTagLabel")
                    TextField(model.t("SmartPlaylistTagPlaceholder"), text: $form.tag)
                    fieldCaption("SmartPlaylistExcludedTagsLabel")
                    TextField(model.t("SmartPlaylistExcludedTagsPlaceholder"), text: $form.excludedTags)
                    Picker(selection: $form.requireAllTags) {
                        Text(model.t("SmartPlaylistTagMatchAll")).tag(true)
                        Text(model.t("SmartPlaylistTagMatchAny")).tag(false)
                    } label: {
                        Text(model.t("SmartPlaylistTagMatchLabel"))
                    }
                    .pickerStyle(.segmented)
                }
                Section {
                    fieldCaption("SmartPlaylistFolderScopeLabel")
                    Text(model.t("SmartPlaylistFolderScopeHint"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if model.libraryFolders.isEmpty {
                        Text(model.t("LibraryNoFolders"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(model.libraryFolders) { folder in
                            Button {
                                toggleFolder(folder.id)
                            } label: {
                                HStack(spacing: 8) {
                                    Image(systemName: form.folderIds.contains(folder.id) ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(model.accentColor)
                                    Text(folder.displayName)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .pointerFeedback()
                        }
                    }
                    if missingFolderSelection {
                        Text(model.t("SmartPlaylistFolderMissingHint"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    if !form.folderIds.isEmpty {
                        Picker(selection: $form.folderScope) {
                            ForEach(SmartPlaylistFolderScope.allCases, id: \.self) { scope in
                                Text(model.t(scope.labelKey)).tag(scope)
                            }
                        } label: {
                            Text(model.t("SmartPlaylistFolderScopeLabel"))
                        }
                        .pickerStyle(.segmented)
                        Button(model.t("SmartPlaylistFoldersClear")) {
                            form.folderIds = []
                            previewItems = nil
                        }
                        .pointerFeedback()
                    }
                }
                Section {
                    Picker(selection: $form.mediaKind) {
                        ForEach(SmartPlaylistMediaKind.allCases, id: \.self) { kind in
                            Text(model.t(kind.labelKey)).tag(kind)
                        }
                    } label: {
                        Text(model.t("SmartPlaylistMediaKindLabel"))
                    }
                    Picker(selection: $form.watched) {
                        ForEach(SmartPlaylistWatched.allCases, id: \.self) { watched in
                            Text(model.t(watched.labelKey)).tag(watched)
                        }
                    } label: {
                        Text(model.t("SmartPlaylistWatchedLabel"))
                    }
                    Picker(selection: $form.resume) {
                        ForEach(SmartPlaylistResume.allCases, id: \.self) { resume in
                            Text(model.t(resume.labelKey)).tag(resume)
                        }
                    } label: {
                        Text(model.t("SmartPlaylistResumeLabel"))
                    }
                    Picker(selection: $form.sort) {
                        ForEach(SmartPlaylistSort.allCases, id: \.self) { sort in
                            Text(model.t(sort.labelKey)).tag(sort)
                        }
                    } label: {
                        Text(model.t("SmartPlaylistSortLabel"))
                    }
                }
                Section {
                    numericField("SmartPlaylistLimitLabel", placeholder: "SmartPlaylistLimitLabel", text: $form.limit)
                    numericField("SmartPlaylistMinPlayCountLabel", placeholder: "SmartPlaylistMinPlayCountPlaceholder", text: $form.minPlayCount)
                    numericField("SmartPlaylistMinDurationLabel", placeholder: "SmartPlaylistDurationPlaceholder", text: $form.minDurationSecs)
                    numericField("SmartPlaylistMaxDurationLabel", placeholder: "SmartPlaylistDurationPlaceholder", text: $form.maxDurationSecs)
                    numericField("SmartPlaylistAddedWithinLabel", placeholder: "SmartPlaylistAddedWithinPlaceholder", text: $form.addedWithinDays)
                }
                if let validationMessage {
                    Section {
                        Text(validationMessage)
                            .foregroundStyle(.red)
                    }
                }
                Section {
                    Button(model.t("SmartPlaylistPreview")) {
                        runPreview()
                    }
                    .pointerFeedback()
                    if let previewItems {
                        if previewItems.isEmpty {
                            Text(model.t("SmartPlaylistEmpty"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        } else {
                            previewSummary(previewItems)
                            ForEach(previewItems) { item in
                                HStack(spacing: 8) {
                                    Text(item.title)
                                        .font(.footnote)
                                        .lineLimit(1)
                                    Spacer()
                                    P2DurationText(seconds: item.durationSecs)
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle(model.t(isEditing ? "SmartPlaylistEditTitle" : "SmartPlaylistNew"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(model.t("Cancel")) {
                        dismiss()
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(model.t(isEditing ? "Save" : "Create")) {
                        save()
                    }
                }
            }
            .onChange(of: form) { _, _ in
                validationMessage = nil
                previewItems = nil
            }
        }
    }

    private func fieldCaption(_ key: String) -> some View {
        Text(model.t(key))
            .font(.caption)
            .foregroundStyle(.secondary)
    }

    private func numericField(_ labelKey: String, placeholder: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            fieldCaption(labelKey)
            TextField(model.t(placeholder), text: text)
                .keyboardType(.numberPad)
        }
    }

    @ViewBuilder
    private func previewSummary(_ items: [LibraryMediaItem]) -> some View {
        let countText = model.tf("SmartPlaylistPreviewCount", "\(items.count)")
        let sample = items.prefix(5).map(\.title).joined(separator: " · ")
        Text(model.tf("SmartPlaylistPreviewList", countText, sample))
            .font(.caption)
            .foregroundStyle(.secondary)
        if items.count > 5 {
            Text(model.tf("SmartPlaylistPreviewMore", "\(items.count - 5)"))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private func toggleFolder(_ id: Int64) {
        if let index = form.folderIds.firstIndex(of: id) {
            form.folderIds.remove(at: index)
        } else {
            form.folderIds.append(id)
            form.folderIds.sort()
        }
        previewItems = nil
    }

    private func buildDraft() -> CustomSmartPlaylistDraft? {
        do {
            let draft = try form.buildDraft()
            validationMessage = nil
            return draft
        } catch let error as SmartPlaylistValidationError {
            validationMessage = model.t(error.messageKey)
            return nil
        } catch {
            validationMessage = model.t("IOSSmartPlaylistSaveFailed")
            return nil
        }
    }

    private func runPreview() {
        guard let draft = buildDraft() else { return }
        guard let items = model.previewCustomSmartPlaylist(draft) else {
            validationMessage = model.errorMessage ?? model.t("IOSSmartPlaylistPreviewFailed")
            return
        }
        validationMessage = nil
        previewItems = items
    }

    private func save() {
        guard let draft = buildDraft() else { return }
        let existingNames = model.customSmartPlaylists
            .filter { $0.id != editingId }
            .map(\.name)
        if existingNames.contains(draft.name) {
            validationMessage = model.tf("OsdSmartPlaylistAlreadyExists", draft.name)
            return
        }
        let succeeded: Bool
        if let editingId {
            succeeded = model.updateCustomSmartPlaylist(editingId, draft: draft)
        } else {
            succeeded = model.createCustomSmartPlaylist(draft)
        }
        if succeeded {
            dismiss()
        } else {
            validationMessage = model.errorMessage ?? model.t("IOSSmartPlaylistSaveFailed")
        }
    }
}
