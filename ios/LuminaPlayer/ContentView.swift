import Foundation
import LuminaCoreKit
import SwiftUI

struct ContentView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        Group {
            if horizontalSizeClass == .regular {
                NavigationSplitView {
                    sidebar
                } detail: {
                    detailView
                }
            } else {
                NavigationStack {
                    compactList
                        .navigationTitle(model.t("AppName"))
                }
            }
        }
        .tint(model.accentColor)
        .preferredColorScheme(model.preferredColorScheme)
        .environment(\.locale, Locale(identifier: model.appLocale.localeIdentifier))
        .safeAreaInset(edge: .top, spacing: 0) {
            if let notice = model.noticeText, !notice.isEmpty {
                P2NoticeBanner(message: notice) {
                    model.dismissNotice()
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if model.showsMiniPlayer {
                MiniPlayerBar {
                    if horizontalSizeClass == .regular {
                        model.select(.player)
                    } else {
                        model.expandMiniPlayer()
                    }
                }
            }
        }
        .sheet(
            isPresented: Binding(
                get: {
                    model.isMiniPlayerExpanded && horizontalSizeClass != .regular
                },
                set: { presented in
                    if !presented {
                        model.collapseMiniPlayer()
                    }
                }
            )
        ) {
            NavigationStack {
                PlayerView()
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(model.t("Close")) {
                                model.collapseMiniPlayer()
                            }
                        }
                    }
            }
            .shortcutKeyBridge(model: model)
        }
        .shortcutKeyBridge(model: model)
    }

    private func localizedTitle(_ section: AppSection) -> String {
        switch section {
        case .library: return model.t("Library")
        case .queue: return model.t("Queue")
        case .history: return model.t("History")
        case .playlists: return model.t(AppKeyAliases.playlistsTitle)
        case .favorites: return model.t("Favorites")
        case .search: return model.t("Search")
        case .player: return model.t("NowPlaying")
        case .settings: return model.t("SettingsTitle")
        }
    }

    private var sidebar: some View {
        List {
            ForEach(AppSection.allCases) { section in
                Button {
                    model.select(section)
                } label: {
                    Label(localizedTitle(section), systemImage: section.systemImage)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .pointerFeedback()
                .listRowBackground(
                    model.selectedSection == section
                        ? model.accentColor.opacity(0.18)
                        : Color.clear
                )
            }
        }
        .listStyle(.sidebar)
        .navigationTitle(model.t("AppName"))
    }

    private var compactList: some View {
        List {
            Section {
                ForEach(AppSection.allCases) { section in
                    NavigationLink {
                        destinationView(section)
                    } label: {
                        Label(localizedTitle(section), systemImage: section.systemImage)
                    }
                }
            } header: {
                Text(model.t("Library"))
            }
        }
    }

    @ViewBuilder
    private func destinationView(_ section: AppSection) -> some View {
        switch section {
        case .library:
            MediaLibraryView()
        case .queue:
            LibraryView()
        case .history:
            HistoryView()
        case .playlists:
            PlaylistsView()
        case .favorites:
            FavoritesView()
        case .search:
            GlobalSearchView()
        case .player:
            PlayerView()
        case .settings:
            SettingsView()
        }
    }

    @ViewBuilder
    private var detailView: some View {
        destinationView(model.selectedSection)
    }
}
