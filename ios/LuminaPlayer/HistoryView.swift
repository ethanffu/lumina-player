import Foundation
import LuminaCoreKit
import SwiftUI

struct HistoryView: View {
    @Environment(AppModel.self) private var model
    @State private var showClearConfirmation = false
    @State private var entryPendingDelete: HistoryEntry?

    private var filteredEntries: [HistoryEntry] {
        let needle = model.historyQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return model.historyEntries }
        return model.historyEntries.filter { entry in
            entry.title.localizedCaseInsensitiveContains(needle)
                || entry.uri.localizedCaseInsensitiveContains(needle)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                P2ErrorBanner(message: error) {
                    model.dismissError()
                }
            }
            if !model.supportsHistory {
                ContentUnavailableView {
                    Label(model.t("ExemptActionUnavailable"), systemImage: "clock.arrow.circlepath")
                } description: {
                    Text(model.t("IOSHistoryUnsupported"))
                }
            } else {
                searchField
                historyContent
            }
        }
        .navigationTitle(model.t("History"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    showClearConfirmation = true
                } label: {
                    Label(model.t("P2ClearHistory"), systemImage: "trash")
                }
                .disabled(model.historyEntries.isEmpty)
                .pointerFeedback()
            }
        }
        .confirmationDialog(
            model.t("P2ClearHistory"),
            isPresented: $showClearConfirmation,
            titleVisibility: .visible
        ) {
            Button(model.t("IOSDelete"), role: .destructive) {
                model.clearHistory()
            }
            Button(model.t("Cancel"), role: .cancel) {}
        } message: {
            Text(model.t("P2ClearHistoryConfirm"))
        }
        .confirmationDialog(
            model.t("P2RemoveFromHistory"),
            isPresented: Binding(
                get: { entryPendingDelete != nil },
                set: { if !$0 { entryPendingDelete = nil } }
            ),
            titleVisibility: .visible,
            presenting: entryPendingDelete
        ) { entry in
            Button(model.t("IOSDelete"), role: .destructive) {
                model.deleteHistoryEntry(entry)
                entryPendingDelete = nil
            }
            Button(model.t("Cancel"), role: .cancel) {
                entryPendingDelete = nil
            }
        }
        .onAppear {
            model.refreshHistory()
        }
    }

    private var searchField: some View {
        TextField(
            model.t("SearchHistoryPlaceholder"),
            text: Binding(
                get: { model.historyQuery },
                set: { model.historyQuery = $0 }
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
    private var historyContent: some View {
        if model.historyEntries.isEmpty {
            ContentUnavailableView {
                Label(model.t("HistoryEmpty"), systemImage: "clock")
            } description: {
                Text(model.t("HistoryEmptyHint"))
            }
        } else if filteredEntries.isEmpty {
            ContentUnavailableView {
                Label(model.t("HistoryNoMatches"), systemImage: "magnifyingglass")
            } description: {
                Text(model.t("HistoryNoMatchesHint"))
            }
        } else {
            List {
                ForEach(filteredEntries) { entry in
                    historyRow(entry)
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button(role: .destructive) {
                                entryPendingDelete = entry
                            } label: {
                                Label(model.t("IOSDelete"), systemImage: "trash")
                            }
                        }
                }
            }
            .listStyle(.plain)
        }
    }

    private func historyRow(_ entry: HistoryEntry) -> some View {
        HStack(spacing: 12) {
            Button {
                model.playHistoryEntry(entry)
            } label: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(displayTitle(entry))
                        .font(.body)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    Text(detailText(entry))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    if entry.progressFraction > 0 {
                        ProgressView(value: entry.progressFraction)
                            .tint(model.accentColor)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if entry.resumable {
                Image(systemName: "play.circle.fill")
                    .foregroundStyle(model.accentColor)
            }
            Button {
                model.enqueueHistoryEntry(entry)
            } label: {
                Image(systemName: "text.badge.plus")
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(Text(model.t("Enqueue")))
            .pointerFeedback()
        }
        .contextMenu {
            Button {
                model.playHistoryEntry(entry)
            } label: {
                Label(model.t("PlayNow"), systemImage: "play.fill")
            }
            Button {
                model.enqueueHistoryEntry(entry)
            } label: {
                Label(model.t("Enqueue"), systemImage: "text.badge.plus")
            }
            Button(role: .destructive) {
                entryPendingDelete = entry
            } label: {
                Label(model.t("P2RemoveFromHistory"), systemImage: "trash")
            }
        }
        .pointerFeedback()
    }

    private func displayTitle(_ entry: HistoryEntry) -> String {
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

    private func detailText(_ entry: HistoryEntry) -> String {
        let playsKey = entry.playCount == 1 ? "PlayCountOne" : "PlayCountMany"
        let plays = model.tf(playsKey, "\(entry.playCount)")
        let position = DurationFormatter.format(max(0, entry.positionSecs))
        if entry.durationSecs > 0 {
            let percent = Int((entry.progressFraction * 100).rounded())
            let duration = DurationFormatter.format(entry.durationSecs)
            return model.tf("HistoryDetailWithDuration", "\(percent)", position, duration, plays)
        }
        return model.tf("HistoryDetailNoDuration", position, plays)
    }
}
