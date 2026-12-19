import Foundation
import LuminaCoreKit
import SwiftUI
import UniformTypeIdentifiers

private enum SubtitleImportTarget {
    case file
    case folder
}

/// Sidecar subtitle picker: discovers subtitles for the loaded media (using
/// actively retained security-scoped search folders for document-picker
/// media), selects a candidate or external file, picks a sidecar folder,
/// or disables the overlay.
struct SubtitlePickerView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var showImporter = false
    @State private var importTarget: SubtitleImportTarget = .file

    private var subtitleTypes: [UTType] {
        let types = ["srt", "vtt", "ass", "ssa"].compactMap { UTType(filenameExtension: $0) }
        return types.isEmpty ? [.plainText] : types
    }

    private var importerTypes: [UTType] {
        importTarget == .folder ? [.folder] : subtitleTypes
    }

    var body: some View {
        NavigationStack {
            List {
                if let error = model.errorMessage, !error.isEmpty {
                    Section {
                        Text(error)
                            .foregroundStyle(.red)
                    }
                }
                if !model.supportsExternalSubtitles {
                    Section {
                        Text(model.t("PlayerSubtitleOverlayUnavailable"))
                            .foregroundStyle(.secondary)
                    }
                } else {
                    Section {
                        Button {
                            _ = model.selectExternalSubtitle(nil)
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
                                if model.selectExternalSubtitle(candidate) {
                                    dismiss()
                                }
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
                            importTarget = .file
                            showImporter = true
                        } label: {
                            Label(model.t("LoadExternalSubtitle"), systemImage: "folder")
                        }
                        .pointerFeedback()
                        Button {
                            importTarget = .folder
                            showImporter = true
                        } label: {
                            Label(model.t("IOSChooseSubtitleFolder"), systemImage: "folder.badge.plus")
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
                        if !model.subtitleSearchFolderNames.isEmpty {
                            HStack {
                                Text(model.t("IOSSubtitleSearchFolders"))
                                Spacer()
                                Text(model.subtitleSearchFolderNames.joined(separator: ", "))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(2)
                                    .multilineTextAlignment(.trailing)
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
                allowedContentTypes: importerTypes,
                allowsMultipleSelection: false
            ) { result in
                switch result {
                case .success(let urls):
                    if let url = urls.first {
                        if importTarget == .folder {
                            model.addSubtitleSearchFolder(url)
                        } else {
                            model.importSubtitleFile(url)
                            dismiss()
                        }
                    }
                case .failure(let error):
                    model.errorMessage = error.localizedDescription
                }
            }
        }
        .shortcutKeyBridge(model: model)
    }
}
