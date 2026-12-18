import SwiftUI

struct PlayerView: View {
    @Environment(AppModel.self) private var model
    @State private var scrubPosition: Double = 0.0

    var body: some View {
        VStack(spacing: 20) {
            ZStack {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(Color.black)
                VStack(spacing: 8) {
                    Image(systemName: "play.rectangle.on.rectangle")
                        .font(.system(size: 44))
                        .foregroundStyle(.secondary)
                    Text("AVPlayer host lands in C3")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
            }
            .aspectRatio(16.0 / 9.0, contentMode: .fit)
            .frame(maxWidth: .infinity)

            Slider(value: $scrubPosition, in: 0...1)
                .disabled(true)

            HStack(spacing: 28) {
                Button {
                } label: {
                    Image(systemName: "backward.fill")
                }
                .accessibilityLabel(Text("Previous"))

                Button {
                    model.togglePlayback()
                } label: {
                    Image(systemName: model.isPlaying ? "pause.fill" : "play.fill")
                        .font(.title)
                }
                .accessibilityLabel(Text(model.isPlaying ? "Pause" : "Play"))

                Button {
                } label: {
                    Image(systemName: "forward.fill")
                }
                .accessibilityLabel(Text("Next"))
            }

            Spacer()
        }
        .padding()
        .navigationTitle("Now Playing")
    }
}
