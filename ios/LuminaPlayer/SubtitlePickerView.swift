import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

/// Sidecar subtitle picker: discovers subtitles for the loaded media, selects a
/// candidate or external file, or disables the overlay.
struct SubtitlePickerView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var showImporter = false

    private var subtitleTypes: [UTType] {
        let types = ["srt", "vtt", "ass", "ssa"].compactMap { UTType(filenameExtension: $0) }
        return types.isEmpty ? [.plainText] : types
    }

    var body: some View {
        NavigationStack {
            List {
                if !model.supportsExternalSubtitles {
                    Section {
                        Text(model.t("PlayerSubtitleOverlayUnavailable"))
                            .foregroundStyle(.secondary)
                    }
                } else {
                    Section {
                        Button {
                            model.selectExternalSubtitle(nil)
                            dismiss()
                        } label: {
                            HStack {
                                Text(model.t("Off"))
                                Spacer()
                                if model.activeExternalSubtitlePath == nil {
                                    Image(systemName: "checkmark")
                                        .foregroundStyle(model.accentColor)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .pointerFeedback()

                        ForEach(model.subtitleCandidates) { candidate in
                            Button {
                                model.selectExternalSubtitle(candidate)
                                dismiss()
                            } label: {
                                HStack(spacing: 10) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(candidate.displayName)
                                            .foregroundStyle(.primary)
                                        HStack(spacing: 6) {
                                            if !candidate.language.isEmpty {
                                                Text(candidate.language.uppercased())
                                            }
                                            Text(candidate.format.uppercased())
                                            Text("\(candidate.matchScore)%")
                                        }
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    if model.activeExternalSubtitlePath == candidate.uri {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(model.accentColor)
                                    }
                                }
                                .contentShape(Rectangle())
                            }
                            .pointerFeedback()
                        }
                    } header: {
                        Text(model.t("P2SubtitleDiscovery"))
                    } footer: {
                        Text(model.t("P2SubtitleDiscoveryHint"))
                    }

                    if model.subtitleCandidates.isEmpty {
                        Section {
                            Text(model.t("P2SubtitlesNotFound"))
                                .foregroundStyle(.secondary)
                        }
                    }

                    Section {
                        Button {
                            showImporter = true
                        } label: {
                            Label(model.t("LoadExternalSubtitle"), systemImage: "folder")
                        }
                        .pointerFeedback()
                        if let active = model.activeExternalSubtitlePath, !active.isEmpty {
                            HStack {
                                Text(model.t("SettingsExternalSubtitles"))
                                Spacer()
                                Text(URL(fileURLWithPath: active).lastPathComponent)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            .navigationTitle(model.t("SubtitlesTitle"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button {
                        dismiss()
                    } label: {
                        Text(model.t("Close"))
                    }
                }
            }
            .refreshable {
                model.discoverSubtitles()
            }
            .onAppear {
                model.discoverSubtitles()
            }
            .fileImporter(
                isPresented: $showImporter,
                allowedContentTypes: subtitleTypes,
                allowsMultipleSelection: false
            ) { result in
                switch result {
                case .success(let urls):
                    if let url = urls.first {
                        model.importSubtitleFile(url)
                        dismiss()
                    }
                case .failure(let error):
                    model.errorMessage = error.localizedDescription
                }
            }
        }
    }
}
