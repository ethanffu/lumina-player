import SwiftUI

struct LibraryView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Group {
            if model.libraryItems.isEmpty {
                ContentUnavailableView(
                    "No Media Yet",
                    systemImage: "music.note.list",
                    description: Text("The library scanner lands with the C3 AVFoundation host. This P0 shell has no media wired.")
                )
            } else {
                List(model.libraryItems) { item in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(item.title)
                            .font(.headline)
                        Text(item.subtitle)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        .navigationTitle("Library")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.select(.player)
                } label: {
                    Label("Play", systemImage: "play.fill")
                }
            }
        }
    }
}
