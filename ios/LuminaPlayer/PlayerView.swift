import Foundation
import LuminaCoreKit
import SwiftUI

struct PlayerView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.colorScheme) private var colorScheme
    @State private var isScrubbing = false
    @State private var scrubPosition = 0.0

    private var snapshot: BridgeSnapshot? {
        model.snapshot
    }

    private var status: String {
        snapshot?.status ?? "idle"
    }

    private var isPlaying: Bool {
        status == "playing"
    }

    private var duration: Double {
        max(snapshot?.duration ?? 0.0, 0.0)
    }

    private var currentPosition: Double {
        guard let position = snapshot?.position, position.isFinite else { return 0.0 }
        if duration > 0 {
            return min(max(position, 0.0), duration)
        }
        return max(position, 0.0)
    }

    private var hasMedia: Bool {
        snapshot?.source != nil
    }

    private var currentSpeed: Double {
        snapshot?.speed ?? model.defaultSpeed
    }

    private var currentVolume: Double {
        snapshot?.volume ?? model.defaultVolume
    }

    private var speedOptions: [Double] {
        let range = model.effectiveSpeedRange
        let presets = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0]
        var values = presets.filter { $0 >= range.min && $0 <= range.max }
        if values.isEmpty {
            values = [range.clamp(1.0)]
        }
        if !values.contains(where: { abs($0 - currentSpeed) < 0.001 }) {
            values.append(currentSpeed)
            values.sort()
        }
        return values
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                playerSurface
                if let error = model.errorMessage, !error.isEmpty {
                    errorBanner(error)
                }
                if hasMedia {
                    scrubber
                    transportControls
                    volumeAndSpeedControls
                    trackControls
                } else {
                    Text(model.t("PlaylistEmptyHint"))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
            }
            .padding()
        }
        .navigationTitle(navigationTitle)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                if model.isPictureInPictureAvailable {
                    Button {
                        model.togglePictureInPicture()
                    } label: {
                        Label(model.t("P2PictureInPicture"), systemImage: "pip")
                    }
                    .accessibilityLabel(Text(model.t("P2PictureInPicture")))
                }
            }
            ToolbarItem(placement: .primaryAction) {
                if model.supportsFavorites && hasMedia {
                    FavoriteHeartButton(isFavorite: model.isCurrentFavorite) {
                        model.toggleCurrentFavorite()
                    }
                }
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.isFullScreenPlayerPresented = true
                } label: {
                    Label(model.t("ActionFullscreen"), systemImage: "arrow.up.left.and.arrow.down.right")
                }
                .disabled(!hasMedia)
            }
        }
        .fullScreenCover(
            isPresented: Binding(
                get: { model.isFullScreenPlayerPresented },
                set: { model.isFullScreenPlayerPresented = $0 }
            )
        ) {
            FullScreenPlayerView()
        }
        .sheet(
            isPresented: Binding(
                get: { model.isSubtitlePickerPresented },
                set: { model.isSubtitlePickerPresented = $0 }
            )
        ) {
            SubtitlePickerView()
        }
        .sheet(
            isPresented: Binding(
                get: { model.isSubtitleStyleSheetPresented },
                set: { model.isSubtitleStyleSheetPresented = $0 }
            )
        ) {
            NavigationStack {
                Form {
                    SubtitleStyleControls()
                }
                .navigationTitle(model.t("PlayerSubtitleStyleButton"))
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(model.t("Close")) {
                            model.isSubtitleStyleSheetPresented = false
                        }
                    }
                }
            }
            .shortcutKeyBridge(model: model)
        }
    }

    private var navigationTitle: String {
        if let title = snapshot?.title, !title.isEmpty {
            return title
        }
        return model.t("NowPlaying")
    }

    private var playerSurface: some View {
        ZStack {
            Color.black
            if hasMedia {
                PlayerSurfaceView(
                    player: model.host.player,
                    onLayerReady: { layer in
                        model.registerPlayerLayer(layer)
                    }
                )
                if let cue = model.currentSubtitleCue {
                    SubtitleOverlayView(cue: cue, style: model.subtitleStyle)
                }
            } else {
                VStack(spacing: 8) {
                    Image(systemName: "play.rectangle.on.rectangle")
                        .font(.system(size: 44))
                    Text(model.t("OsdNoMediaLoaded"))
                        .font(.footnote)
                }
                .foregroundStyle(.secondary)
            }
            if hasMedia && (status == "loading" || snapshot?.buffering == true) {
                ProgressView()
                    .tint(.white)
            }
        }
        .aspectRatio(16.0 / 9.0, contentMode: .fit)
        .frame(maxWidth: .infinity)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
    }

    private var scrubber: some View {
        VStack(spacing: 6) {
            Slider(
                value: Binding(
                    get: { isScrubbing ? scrubPosition : currentPosition },
                    set: { newValue in
                        if !isScrubbing {
                            scrubPosition = currentPosition
                            isScrubbing = true
                        }
                        scrubPosition = newValue
                    }
                ),
                in: 0...max(duration, 1.0),
                onEditingChanged: { editing in
                    if editing {
                        scrubPosition = currentPosition
                        isScrubbing = true
                    } else {
                        isScrubbing = false
                        model.seek(to: scrubPosition)
                    }
                }
            )
            .disabled(duration <= 0)

            HStack {
                Text(LibraryView.formatTime(isScrubbing ? scrubPosition : currentPosition))
                Spacer()
                Text(LibraryView.formatTime(duration))
            }
            .font(.caption.monospacedDigit())
            .foregroundStyle(.secondary)
        }
    }

    private var transportControls: some View {
        HStack(spacing: 22) {
            Button {
                model.previousTrack()
            } label: {
                Image(systemName: "backward.end.fill")
            }
            .accessibilityLabel(Text(model.t("Previous")))
            .pointerFeedback()

            Button {
                model.seek(by: -10.0)
            } label: {
                Image(systemName: "gobackward.10")
            }
            .accessibilityLabel(Text(model.t("ShortcutActionSeekBackward10")))
            .pointerFeedback()

            Button {
                model.togglePlayPause()
            } label: {
                Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                    .font(.title)
            }
            .accessibilityLabel(Text(model.t(isPlaying ? "Pause" : "Play")))
            .pointerFeedback()

            Button {
                model.seek(by: 10.0)
            } label: {
                Image(systemName: "goforward.10")
            }
            .accessibilityLabel(Text(model.t("ShortcutActionSeekForward10")))
            .pointerFeedback()

            Button {
                model.stopPlayback()
            } label: {
                Image(systemName: "stop.fill")
            }
            .accessibilityLabel(Text(model.t("StatusStopped")))
            .pointerFeedback()

            Button {
                model.nextTrack()
            } label: {
                Image(systemName: "forward.end.fill")
            }
            .accessibilityLabel(Text(model.t("Next")))
            .pointerFeedback()
        }
        .font(.title3)
        .buttonStyle(.borderless)
    }

    private var volumeAndSpeedControls: some View {
        VStack(spacing: 12) {
            HStack(spacing: 12) {
                Button {
                    model.toggleMute()
                } label: {
                    Image(systemName: (snapshot?.muted ?? false) ? "speaker.slash.fill" : "speaker.wave.2.fill")
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text(model.t("ActionMute")))
                .pointerFeedback()

                Slider(
                    value: Binding(
                        get: { currentVolume },
                        set: { model.setVolume($0) }
                    ),
                    in: 0...max(model.maxVolume, 1.0)
                )
                .disabled(model.maxVolume <= 0)

                Text("\(Int(currentVolume.rounded()))%")
                    .font(.caption.monospacedDigit())
                    .frame(width: 44, alignment: .trailing)
            }

            HStack(spacing: 12) {
                Menu {
                    ForEach(speedOptions, id: \.self) { speed in
                        Button {
                            model.setPlaybackSpeed(speed)
                        } label: {
                            HStack {
                                Text(speedLabel(speed))
                                if abs(currentSpeed - speed) < 0.001 {
                                    Image(systemName: "checkmark")
                                }
                            }
                        }
                    }
                } label: {
                    Label(speedLabel(currentSpeed), systemImage: "speedometer")
                }

                Spacer()

                if let repeatLabel = repeatModeLabel {
                    Text(repeatLabel)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private var trackControls: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(model.t("PlayerTracks"))
                .font(.headline)
            trackMenu(
                title: model.t("Audio"),
                systemImage: "waveform",
                supported: model.supportsAudioTrackSelection,
                tracks: snapshot?.audioTracks ?? [],
                selected: snapshot?.activeAudioTrack,
                includeOff: false
            ) { id in
                model.selectAudioTrack(id)
            }
            trackMenu(
                title: model.t("TabSubtitles"),
                systemImage: "captions.bubble",
                supported: model.supportsSubtitleTrackSelection,
                tracks: snapshot?.subtitleTracks ?? [],
                selected: snapshot?.activeSubtitleTrack,
                includeOff: true
            ) { id in
                model.selectSubtitleTrack(id)
            }
            externalSubtitleRows
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private var externalSubtitleRows: some View {
        if model.supportsExternalSubtitles {
            Button {
                model.discoverSubtitles()
                model.isSubtitlePickerPresented = true
            } label: {
                HStack {
                    Label(model.t("P2SubtitleDiscovery"), systemImage: "captions.bubble")
                    Spacer()
                    if let active = model.activeExternalSubtitlePath, !active.isEmpty {
                        Text(URL(fileURLWithPath: active).lastPathComponent)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    } else {
                        Text(model.t("Off"))
                            .foregroundStyle(.secondary)
                    }
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .pointerFeedback()

            if model.supportsSubtitleStyle {
                Button {
                    model.isSubtitleStyleSheetPresented = true
                } label: {
                    HStack {
                        Label(model.t("PlayerSubtitleStyleButton"), systemImage: "textformat.size")
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .pointerFeedback()
            } else {
                HStack {
                    Label(model.t("PlayerSubtitleStyleButton"), systemImage: "textformat.size")
                    Spacer()
                    Text(model.t("PlayerUnavailableOnBuild"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        } else {
            HStack {
                Label(model.t("SettingsExternalSubtitles"), systemImage: "captions.bubble")
                Spacer()
                Text(model.t("PlayerSubtitleOverlayUnavailable"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.trailing)
            }
        }
    }

    @ViewBuilder
    private func trackMenu(
        title: String,
        systemImage: String,
        supported: Bool,
        tracks: [BridgeTrack],
        selected: Int64?,
        includeOff: Bool,
        onSelect: @escaping (Int64?) -> Void
    ) -> some View {
        if !supported {
            HStack {
                Label(title, systemImage: systemImage)
                Spacer()
                Text(model.t("PlayerUnavailableOnBuild"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        } else if tracks.isEmpty {
            HStack {
                Label(title, systemImage: systemImage)
                Spacer()
                Text(model.t("PlayerNoSelectableTracks"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        } else {
            Menu {
                if includeOff {
                    Button {
                        onSelect(nil)
                    } label: {
                        HStack {
                            Text(model.t("Off"))
                            if selected == nil {
                                Image(systemName: "checkmark")
                            }
                        }
                    }
                }
                ForEach(tracks, id: \.id) { track in
                    Button {
                        onSelect(track.id)
                    } label: {
                        HStack {
                            Text(trackLabel(track))
                            if selected == track.id {
                                Image(systemName: "checkmark")
                            }
                        }
                    }
                }
            } label: {
                HStack {
                    Label(title, systemImage: systemImage)
                    Spacer()
                    Text(selectedTrackLabel(tracks: tracks, selected: selected, includeOff: includeOff))
                        .foregroundStyle(.secondary)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func errorBanner(_ message: String) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
            Text(message)
                .font(.footnote)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button {
                model.dismissError()
            } label: {
                Image(systemName: "xmark")
                    .font(.caption)
            }
            .buttonStyle(.borderless)
        }
        .padding(10)
        .background(
            Color(rgba: model.surfaceTokens(for: colorScheme).menuBg),
            in: RoundedRectangle(cornerRadius: 8, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .stroke(Color.orange.opacity(0.5), lineWidth: 1)
        )
    }

    private func speedLabel(_ speed: Double) -> String {
        if abs(speed - speed.rounded()) < 0.001 {
            return String(format: "%.0fx", speed)
        }
        return String(format: "%.2gx", speed)
    }

    private var repeatModeLabel: String? {
        switch model.repeatMode {
        case "repeat_all":
            return model.t("RepeatAll")
        case "repeat_one":
            return model.t("RepeatOne")
        case "shuffle":
            return model.t("Shuffle")
        default:
            return nil
        }
    }

    private func trackLabel(_ track: BridgeTrack) -> String {
        var parts: [String] = []
        if let title = track.title, !title.isEmpty {
            parts.append(title)
        }
        if let lang = track.lang, !lang.isEmpty, !parts.contains(lang) {
            parts.append(lang)
        }
        if parts.isEmpty {
            parts.append(model.tf("TrackFallback", "\(track.id)"))
        }
        return parts.joined(separator: " · ")
    }

    private func selectedTrackLabel(
        tracks: [BridgeTrack],
        selected: Int64?,
        includeOff: Bool
    ) -> String {
        guard let selected else {
            return includeOff ? model.t("Off") : model.t("AutoLabel")
        }
        if let track = tracks.first(where: { $0.id == selected }) {
            return trackLabel(track)
        }
        return model.tf("TrackFallback", "\(selected)")
    }
}

struct FullScreenPlayerView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var colorScheme
    @State private var isScrubbing = false
    @State private var scrubPosition = 0.0

    private var snapshot: BridgeSnapshot? {
        model.snapshot
    }

    private var duration: Double {
        max(snapshot?.duration ?? 0.0, 0.0)
    }

    private var currentPosition: Double {
        guard let position = snapshot?.position, position.isFinite else { return 0.0 }
        if duration > 0 {
            return min(max(position, 0.0), duration)
        }
        return max(position, 0.0)
    }

    private var isPlaying: Bool {
        snapshot?.status == "playing"
    }

    var body: some View {
        GeometryReader { geometry in
            ZStack {
                Color.black
                PlayerSurfaceView(
                    player: model.host.player,
                    onLayerReady: { layer in
                        model.registerPlayerLayer(layer)
                    }
                )
                .frame(width: geometry.size.width, height: geometry.size.height)
                if let cue = model.currentSubtitleCue {
                    SubtitleOverlayView(cue: cue, style: model.subtitleStyle)
                        .frame(width: geometry.size.width, height: geometry.size.height)
                }
                VStack(spacing: 12) {
                    HStack {
                        Button {
                            model.isFullScreenPlayerPresented = false
                            dismiss()
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.title)
                                .foregroundStyle(.white.opacity(0.85))
                        }
                        Spacer()
                        if let title = snapshot?.title, !title.isEmpty {
                            Text(title)
                                .foregroundStyle(.white)
                                .lineLimit(1)
                        }
                        Spacer()
                        if model.isPictureInPictureAvailable {
                            Button {
                                model.togglePictureInPicture()
                            } label: {
                                Image(systemName: "pip")
                                    .font(.title2)
                                    .foregroundStyle(.white.opacity(0.85))
                            }
                            .accessibilityLabel(Text(model.t("P2PictureInPicture")))
                        }
                        Button {
                            model.isFullScreenPlayerPresented = false
                            dismiss()
                        } label: {
                            Image(systemName: "arrow.down.right.and.arrow.up.left")
                                .font(.title2)
                                .foregroundStyle(.white.opacity(0.85))
                        }
                    }
                    .padding(.horizontal)
                    .padding(.top, geometry.safeAreaInsets.top + 4)

                    Spacer()

                    VStack(spacing: 10) {
                        Slider(
                            value: Binding(
                                get: { isScrubbing ? scrubPosition : currentPosition },
                                set: { newValue in
                                    if !isScrubbing {
                                        scrubPosition = currentPosition
                                        isScrubbing = true
                                    }
                                    scrubPosition = newValue
                                }
                            ),
                            in: 0...max(duration, 1.0),
                            onEditingChanged: { editing in
                                if editing {
                                    scrubPosition = currentPosition
                                    isScrubbing = true
                                } else {
                                    isScrubbing = false
                                    model.seek(to: scrubPosition)
                                }
                            }
                        )
                        .tint(.white)
                        .disabled(duration <= 0)

                        HStack(spacing: 20) {
                            Text(LibraryView.formatTime(isScrubbing ? scrubPosition : currentPosition))
                                .foregroundStyle(.white)
                                .font(.caption.monospacedDigit())
                            Spacer()
                            Button {
                                model.seek(by: -10.0)
                            } label: {
                                Image(systemName: "gobackward.10")
                            }
                            Button {
                                model.togglePlayPause()
                            } label: {
                                Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                                    .font(.title)
                            }
                            Button {
                                model.seek(by: 10.0)
                            } label: {
                                Image(systemName: "goforward.10")
                            }
                            Button {
                                model.stopPlayback()
                            } label: {
                                Image(systemName: "stop.fill")
                            }
                            Spacer()
                            Text(LibraryView.formatTime(duration))
                                .foregroundStyle(.white)
                                .font(.caption.monospacedDigit())
                        }
                        .foregroundStyle(.white)
                        .font(.title3)
                    }
                    .padding(.horizontal)
                    .padding(.bottom, geometry.safeAreaInsets.bottom + 12)
                    .background(
                        LinearGradient(
                            colors: [
                                Color.clear,
                                Color(rgba: model.surfaceTokens(for: colorScheme).osdBg),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )
                }
            }
            .ignoresSafeArea()
        }
        .shortcutKeyBridge(model: model)
    }
}
