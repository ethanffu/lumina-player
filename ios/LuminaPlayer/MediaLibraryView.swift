import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

struct MediaLibraryView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    @State private var showFolderImporter = false
    @State private var folderPendingRemoval: LibraryFolder?

    private var columns: [GridItem] {
        let minimum: CGFloat = horizontalSizeClass == .regular ? 180 : 148
        return [GridItem(.adaptive(minimum: minimum), spacing: 12)]
    }

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                P2ErrorBanner(message: error) {
                    model.dismissError()
                }
            }
            if let scanError = model.libraryScanError, !scanError.isEmpty {
                P2ErrorBanner(message: scanError) {
                    model.dismissLibraryScanError()
                }
            }
            if let scanMessage = model.libraryScanMessage {
                HStack(spacing: 8) {
                    if model.mediaLibraryScanning {
                        ProgressView(value: model.libraryScanProgress)
                            .frame(width: 60)
                    }
                    Text(scanMessage)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    Spacer()
                    if model.mediaLibraryScanning {
                        Button(model.t("Cancel")) {
                            model.cancelLibraryScan()
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .pointerFeedback()
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
            }
            if !model.supportsMediaLibrary {
                ContentUnavailableView {
                    Label(model.t("ExemptActionUnavailable"), systemImage: "books.vertical")
                } description: {
                    Text(model.t("IOSLibraryUnsupported"))
                }
            } else {
                filters
                libraryContent
            }
        }
        .navigationTitle(model.t("Library"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    showFolderImporter = true
                } label: {
                    Label(model.t("ChooseFolder"), systemImage: "folder.badge.plus")
                }
                .disabled(!model.supportsLibraryScan)
                .pointerFeedback()
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button {
                        model.scanLibrary(folderId: nil, refreshMetadata: false)
                    } label: {
                        Label(model.t("Rescan"), systemImage: "arrow.clockwise")
                    }
                    Button {
                        model.scanLibrary(folderId: nil, refreshMetadata: true)
                    } label: {
                        Label(model.t("IOSRescanMetadata"), systemImage: "arrow.clockwise.circle")
                    }
                } label: {
                    Label(model.t("Scanning"), systemImage: "arrow.triangle.2.circlepath")
                }
                .disabled(model.libraryFolders.isEmpty || model.mediaLibraryScanning)
                .pointerFeedback()
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.setLibraryGridView(!model.libraryGridView)
                } label: {
                    Image(systemName: model.libraryGridView ? "list.bullet" : "square.grid.2x2")
                }
                .accessibilityLabel(
                    Text(model.t(model.libraryGridView ? "LibraryViewList" : "LibraryViewGrid"))
                )
                .pointerFeedback()
            }
        }
        .fileImporter(
            isPresented: $showFolderImporter,
            allowedContentTypes: [.folder],
            allowsMultipleSelection: false
        ) { result in
            switch result {
            case .success(let urls):
                if let url = urls.first {
                    model.addLibraryFolder(url)
                }
            case .failure(let error):
                model.errorMessage = error.localizedDescription
            }
        }
        .confirmationDialog(
            model.t("IOSRemoveFolderTitle"),
            isPresented: Binding(
                get: { folderPendingRemoval != nil },
                set: { if !$0 { folderPendingRemoval = nil } }
            ),
            titleVisibility: .visible,
            presenting: folderPendingRemoval
        ) { folder in
            Button(model.t("Remove"), role: .destructive) {
                model.removeLibraryFolder(folder)
                folderPendingRemoval = nil
            }
            Button(model.t("Cancel"), role: .cancel) {
                folderPendingRemoval = nil
            }
        } message: { folder in
            Text(model.tf("IOSRemoveFolderMessage", folder.displayName))
        }
        .onAppear {
            model.refreshLibraryFolders()
            model.refreshLibrary()
        }
    }

    private var filters: some View {
        VStack(spacing: 8) {
            HStack(spacing: 8) {
                TextField(
                    model.t("SearchLibraryPlaceholder"),
                    text: Binding(
                        get: { model.libraryQuery },
                        set: { newValue in
                            model.libraryQuery = newValue
                            model.refreshLibrary()
                        }
                    )
                )
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(8)
                .background(Color.secondary.opacity(0.12))
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    Picker(
                        "",
                        selection: Binding(
                            get: { model.libraryMediaFilter },
                            set: { newValue in
                                model.libraryMediaFilter = newValue
                                model.refreshLibrary()
                            }
                        )
                    ) {
                        ForEach(LibraryMediaFilter.allCases, id: \.self) { filter in
                            Text(model.t(filter.labelKey)).tag(filter)
                        }
                    }
                    .pickerStyle(.segmented)
                    .frame(width: 220)

                    Menu {
                        ForEach(LibraryWatchedFilter.allCases, id: \.self) { option in
                            Button {
                                model.libraryWatchedFilter = option
                                model.refreshLibrary()
                            } label: {
                                if model.libraryWatchedFilter == option {
                                    Label(model.t(option.labelKey), systemImage: "checkmark")
                                } else {
                                    Text(model.t(option.labelKey))
                                }
                            }
                        }
                    } label: {
                        Label(model.t(model.libraryWatchedFilter.labelKey), systemImage: "eye")
                    }
                    .pointerFeedback()

                    Menu {
                        ForEach(LibrarySortOption.allCases, id: \.self) { option in
                            Button {
                                model.librarySort = option
                                model.refreshLibrary()
                            } label: {
                                let label = option.localizedLabel(locale: model.appLocale)
                                if model.librarySort == option {
                                    Label(label, systemImage: "checkmark")
                                } else {
                                    Text(label)
                                }
                            }
                        }
                    } label: {
                        Label(
                            model.librarySort.localizedLabel(locale: model.appLocale),
                            systemImage: "arrow.up.arrow.down"
                        )
                    }
                    .pointerFeedback()

                    if !model.mediaLibraryTags.isEmpty || model.libraryTagFilter != nil {
                        Menu {
                            Button {
                                model.libraryTagFilter = nil
                                model.refreshLibrary()
                            } label: {
                                if model.libraryTagFilter == nil {
                                    Label(model.t("AllTags"), systemImage: "checkmark")
                                } else {
                                    Text(model.t("AllTags"))
                                }
                            }
                            ForEach(model.mediaLibraryTags, id: \.self) { tag in
                                Button {
                                    model.libraryTagFilter = tag
                                    model.refreshLibrary()
                                } label: {
                                    if model.libraryTagFilter == tag {
                                        Label(tag, systemImage: "checkmark")
                                    } else {
                                        Text(tag)
                                    }
                                }
                            }
                        } label: {
                            Label(model.libraryTagFilter ?? model.t("AllTags"), systemImage: "tag")
                        }
                        .pointerFeedback()
                    }
                }
                .padding(.horizontal, 12)
            }
            if !model.libraryFolders.isEmpty {
                foldersStrip
            }
        }
        .padding(.top, 8)
        .padding(.bottom, 4)
    }

    private var foldersStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(model.libraryFolders) { folder in
                    HStack(spacing: 6) {
                        Image(systemName: "folder")
                            .foregroundStyle(model.accentColor)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(folder.displayName)
                                .font(.caption)
                                .lineLimit(1)
                            Text(
                                model.tf(
                                    folder.itemCount == 1 ? "ItemCountOne" : "ItemCountMany",
                                    "\(folder.itemCount)"
                                )
                            )
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                        }
                        Button {
                            folderPendingRemoval = folder
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text(model.t("Remove")))
                        .pointerFeedback()
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 5)
                    .background(Color.secondary.opacity(0.12))
                    .clipShape(Capsule())
                }
            }
            .padding(.horizontal, 12)
        }
    }

    @ViewBuilder
    private var libraryContent: some View {
        if model.mediaLibraryLoading && model.mediaLibraryItems.isEmpty {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if model.libraryFolders.isEmpty {
            ContentUnavailableView {
                Label(model.t("LibraryNoFolders"), systemImage: "folder")
            } description: {
                Text(model.t("LibraryNoFoldersHint"))
            } actions: {
                Button {
                    showFolderImporter = true
                } label: {
                    Text(model.t("ChooseFolder"))
                }
            }
        } else if model.mediaLibraryItems.isEmpty {
            ContentUnavailableView {
                Label(model.t("LibraryNoItems"), systemImage: "books.vertical")
            } description: {
                Text(model.t("LibraryNoItemsHint"))
            }
        } else if model.libraryGridView {
            gridContent
        } else {
            listContent
        }
    }

    private var gridContent: some View {
        ScrollView {
            LazyVGrid(columns: columns, spacing: 12) {
                ForEach(model.mediaLibraryItems) { item in
                    gridCell(item)
                }
            }
            .padding(12)
            loadMoreButton
        }
    }

    private func gridCell(_ item: LibraryMediaItem) -> some View {
        ZStack(alignment: .topTrailing) {
            Button {
                model.playLibraryItem(item)
            } label: {
                VStack(alignment: .leading, spacing: 6) {
                    MediaArtworkPlaceholder(item: item, accent: model.accentColor)
                    Text(item.title)
                        .font(.footnote)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                    HStack(spacing: 4) {
                        Image(systemName: item.isAudio ? "music.note" : "film")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                        P2DurationText(seconds: item.durationSecs)
                        Spacer()
                        if item.watched {
                            Image(systemName: "checkmark.circle.fill")
                                .font(.caption2)
                                .foregroundStyle(model.accentColor)
                        }
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            FavoriteHeartButton(isFavorite: item.favorite) {
                model.toggleLibraryFavorite(item)
            }
            .padding(4)
        }
        .contextMenu {
            Button {
                model.playLibraryItem(item)
            } label: {
                Label(model.t("PlayNow"), systemImage: "play.fill")
            }
            Button {
                model.enqueueLibraryItem(item)
            } label: {
                Label(model.t("Enqueue"), systemImage: "text.badge.plus")
            }
            Button {
                model.toggleLibraryFavorite(item)
            } label: {
                Label(
                    model.t(item.favorite ? "RemoveFromFavorites" : "AddToFavorites"),
                    systemImage: item.favorite ? "heart.slash" : "heart"
                )
            }
        }
        .pointerFeedback()
    }

    private var listContent: some View {
        List {
            ForEach(model.mediaLibraryItems) { item in
                HStack(spacing: 12) {
                    MediaArtworkPlaceholder(item: item, accent: model.accentColor)
                        .frame(width: 84)
                    Button {
                        model.playLibraryItem(item)
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(item.title)
                                .font(.body)
                                .foregroundStyle(.primary)
                                .lineLimit(2)
                            HStack(spacing: 6) {
                                if let artist = item.artist, !artist.isEmpty {
                                    Text(artist)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                } else if let album = item.album, !album.isEmpty {
                                    Text(album)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                                P2DurationText(seconds: item.durationSecs)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    FavoriteHeartButton(isFavorite: item.favorite) {
                        model.toggleLibraryFavorite(item)
                    }
                }
                .contextMenu {
                    Button {
                        model.playLibraryItem(item)
                    } label: {
                        Label(model.t("PlayNow"), systemImage: "play.fill")
                    }
                    Button {
                        model.enqueueLibraryItem(item)
                    } label: {
                        Label(model.t("Enqueue"), systemImage: "text.badge.plus")
                    }
                }
                .pointerFeedback()
            }
            if model.mediaLibraryItems.count < model.mediaLibraryTotal {
                loadMoreButton
            }
        }
        .listStyle(.plain)
    }

    @ViewBuilder
    private var loadMoreButton: some View {
        if model.mediaLibraryItems.count < model.mediaLibraryTotal {
            Button {
                model.loadMoreLibrary()
            } label: {
                Text(model.t("LibraryLoadMore"))
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
            .padding(.vertical, 8)
            .pointerFeedback()
        }
    }
}
