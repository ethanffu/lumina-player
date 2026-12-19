import SwiftUI

@main
struct LuminaPlayerApp: App {
    @State private var model = AppModel()

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environment(model)
        }
        .commands {
            ShortcutCommands(model: model)
        }
    }
}
