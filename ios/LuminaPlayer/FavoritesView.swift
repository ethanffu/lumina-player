import Foundation
import LuminaCoreKit
import SwiftUI

struct FavoritesView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                P2ErrorBanner(message: error) {
                    model.dismissError()
                }
            }
            if !model.supportsFavorites {
                ContentUnavailableView {
                    Label(model.t("ExemptActionUnavailable"), systemImage: "heart")
                } description: {
                    Text(model.t("IOSFavoritesUnsupported"))
                }
            } else {
                favoritesSearch
                favoritesContent
            }
        }
        .navigationTitle(model.t("Favorites"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.playAllFavorites()
                } label: {
                    Label(model.t("PlayAll"), systemImage: "play.fill")
                }
                .disabled(model.favorites.isEmpty)
                .pointerFeedback()
            }
        }
        .onAppear {
            model.refreshFavorites()
        }
    }

    private var favoritesSearch: some View {
        TextField(
            model.t("SearchFavoritesPlaceholder"),
            text: Binding(
                get: { model.favoriteQuery },
                set: { newValue in
                    model.favoriteQuery = newValue
                    model.refreshFavorites()
                }
            )
        )
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .padding(8)
        .background(Color.secondary.opacity(0.12))
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    @ViewBuilder
    private var favoritesContent: some View {
        if model.favorites.isEmpty {
            if model.favoriteQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                ContentUnavailableView {
                    Label(model.t("FavoritesEmpty"), systemImage: "heart")
                } description: {
                    Text(model.t("FavoritesEmptyHint"))
                }
            } else {
                ContentUnavailableView {
                    Label(model.t("FavoritesNoMatches"), systemImage: "heart.slash")
                } description: {
                    Text(model.t("FavoritesNoMatchesHint"))
                }
            }
        } else {
            List {
                ForEach(model.favorites) { entry in
                    HStack(spacing: 12) {
                        Image(systemName: entry.mediaKind == "audio" ? "music.note" : "film")
                            .foregroundStyle(model.accentColor)
                        Button {
                            model.playFavorite(entry)
                        } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(displayTitle(entry))
                                    .font(.body)
                                    .foregroundStyle(.primary)
                                    .lineLimit(2)
                                Text(sourceDescription(entry.source))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        Button {
                            model.enqueueFavorite(entry)
                        } label: {
                            Image(systemName: "text.badge.plus")
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text(model.t("Enqueue")))
                        .pointerFeedback()
                        FavoriteHeartButton(isFavorite: true) {
                            model.removeFavorite(entry)
                        }
                    }
                    .contextMenu {
                        Button {
                            model.playFavorite(entry)
                        } label: {
                            Label(model.t("PlayNow"), systemImage: "play.fill")
                        }
                        Button {
                            model.enqueueFavorite(entry)
                        } label: {
                            Label(model.t("Enqueue"), systemImage: "text.badge.plus")
                        }
                        Button(role: .destructive) {
                            model.removeFavorite(entry)
                        } label: {
                            Label(model.t("RemoveFromFavorites"), systemImage: "heart.slash")
                        }
                    }
                    .pointerFeedback()
                }
            }
            .listStyle(.plain)
        }
    }

    private func displayTitle(_ entry: FavoriteEntry) -> String {
        if !entry.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return entry.title
        }
        switch entry.source {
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
        case .localPath(let path): return path
        case .uri(let uri): return uri
        case .fileDescriptor(let fd, _): return model.tf("IOSFileDescriptor", "\(fd)")
        }
    }
}
