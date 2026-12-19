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
        .background(
            ShortcutKeyBridge(model: model)
                .frame(width: 1, height: 1)
                .allowsHitTesting(false)
        )
    }

    private func localizedTitle(_ section: AppSection) -> String {
        switch section {
        case .library: return model.t("Library")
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
                NavigationLink {
                    LibraryView()
                } label: {
                    Label(model.t("Library"), systemImage: "music.note.list")
                }
                NavigationLink {
                    PlayerView()
                } label: {
                    Label(model.t("NowPlaying"), systemImage: "play.circle")
                }
                NavigationLink {
                    SettingsView()
                } label: {
                    Label(model.t("SettingsTitle"), systemImage: "gear")
                }
            } header: {
                Text(model.t("Library"))
            }
        }
    }

    @ViewBuilder
    private var detailView: some View {
        switch model.selectedSection {
        case .library:
            LibraryView()
        case .player:
            PlayerView()
        case .settings:
            SettingsView()
        }
    }
}
