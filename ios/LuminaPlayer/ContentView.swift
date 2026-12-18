import SwiftUI

struct ContentView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        if horizontalSizeClass == .regular {
            NavigationSplitView {
                sidebar
            } detail: {
                detailView
            }
        } else {
            NavigationStack {
                compactList
                    .navigationTitle("Lumina Player")
            }
        }
    }

    private var sidebar: some View {
        List {
            ForEach(AppSection.allCases) { section in
                Button {
                    model.select(section)
                } label: {
                    Label(section.title, systemImage: section.systemImage)
                }
                .listRowBackground(
                    model.selectedSection == section
                        ? Color.accentColor.opacity(0.15)
                        : Color.clear
                )
            }
        }
        .listStyle(.sidebar)
        .navigationTitle("Lumina Player")
    }

    private var compactList: some View {
        List {
            Section("Browse") {
                NavigationLink {
                    LibraryView()
                } label: {
                    Label("Library", systemImage: "music.note.list")
                }
                NavigationLink {
                    PlayerView()
                } label: {
                    Label("Now Playing", systemImage: "play.circle")
                }
                NavigationLink {
                    SettingsView()
                } label: {
                    Label("Settings", systemImage: "gear")
                }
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
