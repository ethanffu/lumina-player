import Foundation
import LuminaCoreKit
import SwiftUI

struct GlobalSearchView: View {
    @Environment(AppModel.self) private var model

    private var groups: [GlobalSearchGroup] {
        model.searchResult?.orderedGroups ?? []
    }

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                P2ErrorBanner(message: error) {
                    model.dismissError()
                }
            }
            if !model.supportsSearch {
                ContentUnavailableView {
                    Label(model.t("ExemptActionUnavailable"), systemImage: "magnifyingglass")
                } description: {
                    Text(model.t("IOSSearchUnsupported"))
                }
            } else {
                searchField
                searchContent
            }
        }
        .navigationTitle(model.t("GlobalSearchTitle"))
        .onAppear {
            model.performGlobalSearch()
        }
    }

    private var searchField: some View {
        VStack(alignment: .leading, spacing: 4) {
            TextField(
                model.t("GlobalSearchPlaceholder"),
                text: Binding(
                    get: { model.searchQuery },
                    set: { model.searchQuery = $0 }
                )
            )
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .onSubmit {
                model.performGlobalSearch()
            }
            .onChange(of: model.searchQuery) { _, _ in
                model.performGlobalSearch()
            }
            .padding(8)
            .background(Color.secondary.opacity(0.12))
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            if let result = model.searchResult, !result.isEmpty {
                Text(model.tf("GlobalSearchResults", "\(result.total)"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    @ViewBuilder
    private var searchContent: some View {
        if model.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            ContentUnavailableView {
                Label(model.t("GlobalSearchTitle"), systemImage: "magnifyingglass")
            } description: {
                Text(model.t("GlobalSearchSubtitle"))
            }
        } else if groups.isEmpty {
            ContentUnavailableView {
                Label(model.t("GlobalSearchNoResults"), systemImage: "magnifyingglass")
            } description: {
                Text(model.t("GlobalSearchNoResultsHint"))
            }
        } else {
            List {
                ForEach(groups, id: \.kind) { group in
                    Section {
                        ForEach(group.indexedHits) { row in
                            searchRow(row.hit)
                        }
                    } header: {
                        HStack(spacing: 6) {
                            Image(systemName: group.category.systemImage)
                            Text(model.t(group.category.titleKey))
                            Spacer()
                            Text("\(group.hits.count)")
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .listStyle(.insetGrouped)
        }
    }

    private func searchRow(_ hit: GlobalSearchHit) -> some View {
        let detail = hit.localizedSubtitle(locale: model.appLocale)
        return HStack(spacing: 12) {
            Button {
                model.playSearchHit(hit)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(displayTitle(hit))
                        .font(.body)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    if !detail.isEmpty {
                        Text(detail)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if let duration = hit.durationSecs {
                P2DurationText(seconds: duration)
            }
            Button {
                model.enqueueSearchHit(hit)
            } label: {
                Image(systemName: "text.badge.plus")
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(Text(model.t("GlobalSearchEnqueue")))
            .pointerFeedback()
        }
        .contextMenu {
            Button {
                model.playSearchHit(hit)
            } label: {
                Label(model.t("PlayNow"), systemImage: "play.fill")
            }
            Button {
                model.enqueueSearchHit(hit)
            } label: {
                Label(model.t("Enqueue"), systemImage: "text.badge.plus")
            }
        }
        .pointerFeedback()
    }

    private func displayTitle(_ hit: GlobalSearchHit) -> String {
        if !hit.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return hit.title
        }
        if !hit.uri.isEmpty {
            return hit.uri
        }
        return model.t("Unknown")
    }
}
