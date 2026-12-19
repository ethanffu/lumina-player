import Foundation

// MARK: - P2 content wire DTOs (library / history / playlists / favorites / search)

/// Resume-rule boundaries shared with Rust `lumina_core::state::resume_decision`
/// (ignore the first 5 seconds and last 10 seconds of known-duration media).
public enum ResumeRules {
    public static let minResumeSeconds: Double = 5.0
    public static let endMarginSeconds: Double = 10.0

    /// Returns the position to resume at, or `nil` when playback should start
    /// from zero. Unknown durations (`<= 0`) resume from any position >= 5 s.
    public static func decision(positionSecs: Double, durationSecs: Double) -> Double? {
        guard positionSecs.isFinite, positionSecs >= minResumeSeconds else { return nil }
        if durationSecs.isFinite, durationSecs > 0 {
            let endMarginStart = durationSecs - endMarginSeconds
            if positionSecs > endMarginStart || positionSecs >= durationSecs {
                return nil
            }
        }
        return positionSecs
    }

    public static func isResumable(positionSecs: Double, durationSecs: Double) -> Bool {
        decision(positionSecs: positionSecs, durationSecs: durationSecs) != nil
    }

    public static func isCompleted(positionSecs: Double, durationSecs: Double) -> Bool {
        durationSecs.isFinite && durationSecs > 0 && positionSecs >= durationSecs
    }
}

extension MediaSource {
    /// Inverse of Rust `MediaSource::from_storage_uri`: URI schemes (`scheme://`)
    /// become `.uri`, everything else is a local sandbox path.
    public static func fromStoredURI(_ uri: String) -> MediaSource {
        if let range = uri.range(of: "://") {
            let scheme = uri[..<range.lowerBound]
            if let first = scheme.first, first.isASCII, first.isLetter,
               scheme.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "+-.".contains($0)) }) {
                return .uri(uri)
            }
        }
        return .localPath(uri)
    }

    /// Storage key matching Rust `MediaSource::storage_uri` for local paths and
    /// URIs (`file_descriptor` is session-only).
    public var storageURI: String {
        switch self {
        case .localPath(let path): return path
        case .uri(let uri): return uri
        case .fileDescriptor(_, let displayName): return "fd://\(displayName)"
        }
    }
}

/// Monitored library folder with indexed item count.
public struct LibraryFolder: Codable, Equatable, Identifiable, Sendable {
    public let id: Int64
    public let path: String
    public let addedAt: Int64
    public let lastScannedAt: Int64?
    public let itemCount: Int

    public init(id: Int64, path: String, addedAt: Int64 = 0, lastScannedAt: Int64? = nil, itemCount: Int = 0) {
        self.id = id
        self.path = path
        self.addedAt = addedAt
        self.lastScannedAt = lastScannedAt
        self.itemCount = itemCount
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decodeIfPresent(Int64.self, forKey: .id) ?? 0
        path = try container.decodeIfPresent(String.self, forKey: .path) ?? ""
        addedAt = try container.decodeIfPresent(Int64.self, forKey: .addedAt) ?? 0
        lastScannedAt = try container.decodeIfPresent(Int64.self, forKey: .lastScannedAt)
        itemCount = try container.decodeIfPresent(Int.self, forKey: .itemCount) ?? 0
    }

    public var displayName: String {
        let trimmed = path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        return URL(fileURLWithPath: path).lastPathComponent.isEmpty
            ? (trimmed.isEmpty ? path : trimmed)
            : URL(fileURLWithPath: path).lastPathComponent
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case path
        case addedAt = "added_at"
        case lastScannedAt = "last_scanned_at"
        case itemCount = "item_count"
    }
}

/// One indexed library item enriched with watched/tags/favorite/progress.
public struct LibraryMediaItem: Codable, Equatable, Identifiable, Sendable {
    public let id: Int64
    public let folderId: Int64
    public let uri: String
    public let title: String
    public let artist: String?
    public let album: String?
    public let mediaKind: String
    public let durationSecs: Double?
    public let videoWidth: Int?
    public let videoHeight: Int?
    public let fileSize: UInt64?
    public let modifiedAt: Int64?
    public let scannedAt: Int64
    public let watched: Bool
    public let tags: [String]
    public let favorite: Bool
    public let progress: Double

    public init(
        id: Int64,
        folderId: Int64 = 0,
        uri: String,
        title: String,
        artist: String? = nil,
        album: String? = nil,
        mediaKind: String = "video",
        durationSecs: Double? = nil,
        videoWidth: Int? = nil,
        videoHeight: Int? = nil,
        fileSize: UInt64? = nil,
        modifiedAt: Int64? = nil,
        scannedAt: Int64 = 0,
        watched: Bool = false,
        tags: [String] = [],
        favorite: Bool = false,
        progress: Double = 0.0
    ) {
        self.id = id
        self.folderId = folderId
        self.uri = uri
        self.title = title
        self.artist = artist
        self.album = album
        self.mediaKind = mediaKind
        self.durationSecs = durationSecs
        self.videoWidth = videoWidth
        self.videoHeight = videoHeight
        self.fileSize = fileSize
        self.modifiedAt = modifiedAt
        self.scannedAt = scannedAt
        self.watched = watched
        self.tags = tags
        self.favorite = favorite
        self.progress = progress
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decodeIfPresent(Int64.self, forKey: .id) ?? 0
        folderId = try container.decodeIfPresent(Int64.self, forKey: .folderId) ?? 0
        uri = try container.decodeIfPresent(String.self, forKey: .uri) ?? ""
        title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        artist = try container.decodeIfPresent(String.self, forKey: .artist)
        album = try container.decodeIfPresent(String.self, forKey: .album)
        mediaKind = try container.decodeIfPresent(String.self, forKey: .mediaKind) ?? "video"
        durationSecs = try container.decodeIfPresent(Double.self, forKey: .durationSecs)
        videoWidth = try container.decodeIfPresent(Int.self, forKey: .videoWidth)
        videoHeight = try container.decodeIfPresent(Int.self, forKey: .videoHeight)
        fileSize = try container.decodeIfPresent(UInt64.self, forKey: .fileSize)
        modifiedAt = try container.decodeIfPresent(Int64.self, forKey: .modifiedAt)
        scannedAt = try container.decodeIfPresent(Int64.self, forKey: .scannedAt) ?? 0
        watched = try container.decodeIfPresent(Bool.self, forKey: .watched) ?? false
        tags = try container.decodeIfPresent([String].self, forKey: .tags) ?? []
        favorite = try container.decodeIfPresent(Bool.self, forKey: .favorite) ?? false
        progress = try container.decodeIfPresent(Double.self, forKey: .progress) ?? 0.0
    }

    public var isVideo: Bool { mediaKind.lowercased() == "video" }
    public var isAudio: Bool { mediaKind.lowercased() == "audio" }
    public var source: MediaSource { MediaSource.fromStoredURI(uri) }
    public var progressFraction: Double {
        guard progress.isFinite else { return 0 }
        return min(max(progress, 0.0), 1.0)
    }
    public var fileExistsInSandbox: Bool { !uri.isEmpty }

    private enum CodingKeys: String, CodingKey {
        case id
        case folderId = "folder_id"
        case uri
        case title
        case artist
        case album
        case mediaKind = "media_kind"
        case durationSecs = "duration_secs"
        case videoWidth = "video_width"
        case videoHeight = "video_height"
        case fileSize = "file_size"
        case modifiedAt = "modified_at"
        case scannedAt = "scanned_at"
        case watched
        case tags
        case favorite
        case progress
    }
}

/// One filtered page of library items plus available tags.
public struct LibraryPage: Codable, Equatable, Sendable {
    public let items: [LibraryMediaItem]
    public let total: Int
    public let offset: Int
    public let limit: Int
    public let tags: [String]
    public let missingMetadata: Bool

    public init(
        items: [LibraryMediaItem] = [],
        total: Int = 0,
        offset: Int = 0,
        limit: Int = 100,
        tags: [String] = [],
        missingMetadata: Bool = false
    ) {
        self.items = items
        self.total = total
        self.offset = offset
        self.limit = limit
        self.tags = tags
        self.missingMetadata = missingMetadata
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        items = try container.decodeIfPresent([LibraryMediaItem].self, forKey: .items) ?? []
        total = try container.decodeIfPresent(Int.self, forKey: .total) ?? 0
        offset = try container.decodeIfPresent(Int.self, forKey: .offset) ?? 0
        limit = try container.decodeIfPresent(Int.self, forKey: .limit) ?? 100
        tags = try container.decodeIfPresent([String].self, forKey: .tags) ?? []
        missingMetadata = try container.decodeIfPresent(Bool.self, forKey: .missingMetadata) ?? false
    }

    private enum CodingKeys: String, CodingKey {
        case items
        case total
        case offset
        case limit
        case tags
        case missingMetadata = "missing_metadata"
    }
}

/// Reconciles the selected library tag filter with the tags returned by the
/// latest page so a filter whose tag vanished clears instead of hiding the tag
/// menu and stranding an empty result set.
public enum LibraryTagFilter {
    public static func reconciled(current: String?, tags: [String]) -> String? {
        guard let current else { return nil }
        return tags.first { $0.caseInsensitiveCompare(current) == .orderedSame }
    }
}

public enum LibrarySortOption: String, CaseIterable, Codable, Sendable {
    case titleAsc = "title_asc"
    case titleDesc = "title_desc"
    case recentlyAdded = "recently_added"
    case durationDesc = "duration_desc"
    case durationAsc = "duration_asc"

    public var labelKey: String {
        switch self {
        case .titleAsc, .titleDesc: return "LibrarySortName"
        case .recentlyAdded: return "LibrarySortRecent"
        case .durationDesc, .durationAsc: return "LibrarySortDuration"
        }
    }

    public var sortDirectionKey: String {
        switch self {
        case .titleAsc, .durationAsc: return AppKeyAliases.sortAscending
        case .titleDesc, .durationDesc: return AppKeyAliases.sortDescending
        case .recentlyAdded: return ""
        }
    }

    /// Localized sort label combining the field and direction (for example
    /// "Name · Ascending") so ascending/descending menu rows are distinct.
    public func localizedLabel(locale: AppLocale) -> String {
        let base = L10n.string(labelKey, locale: locale)
        guard !sortDirectionKey.isEmpty else { return base }
        return "\(base) · \(L10n.string(sortDirectionKey, locale: locale))"
    }
}

public enum LibraryWatchedFilter: String, CaseIterable, Codable, Sendable {
    case all
    case watched
    case unwatched

    public var labelKey: String {
        switch self {
        case .all: return "LibraryWatchedAll"
        case .watched: return "LibraryWatched"
        case .unwatched: return "LibraryUnwatched"
        }
    }
}

/// Local media-kind filter (`all` omits the Rust `kind` field).
public enum LibraryMediaFilter: String, CaseIterable, Codable, Sendable {
    case all
    case video
    case audio

    public var labelKey: String {
        switch self {
        case .all: return "All"
        case .video: return "Video"
        case .audio: return "Audio"
        }
    }

    public var wireValue: String? {
        self == .all ? nil : rawValue
    }
}

public enum SmartPlaylistKind: String, CaseIterable, Codable, Identifiable, Sendable {
    case recentlyAdded = "recently_added"
    case mostPlayed = "most_played"
    case unwatchedVideos = "unwatched_videos"
    case inProgress = "in_progress"

    public var id: String { rawValue }

    public var titleKey: String {
        switch self {
        case .recentlyAdded: return "SmartPlaylistRecentlyAdded"
        case .mostPlayed: return "SmartPlaylistMostPlayed"
        case .unwatchedVideos: return "SmartPlaylistUnwatchedVideos"
        case .inProgress: return "SmartPlaylistInProgress"
        }
    }
}

/// Media-kind rule filter for a custom dynamic smart playlist.
public enum SmartPlaylistMediaKind: String, CaseIterable, Codable, Sendable {
    case any
    case video
    case audio

    public var labelKey: String {
        switch self {
        case .any: return "SmartPlaylistMediaAny"
        case .video: return "SmartPlaylistMediaVideo"
        case .audio: return "SmartPlaylistMediaAudio"
        }
    }
}

/// Watched-state rule filter for a custom dynamic smart playlist.
public enum SmartPlaylistWatched: String, CaseIterable, Codable, Sendable {
    case any
    case watched
    case unwatched

    public var labelKey: String {
        switch self {
        case .any: return "SmartPlaylistWatchedAny"
        case .watched: return "SmartPlaylistWatchedWatched"
        case .unwatched: return "SmartPlaylistWatchedUnwatched"
        }
    }
}

/// Resume/in-progress rule filter for a custom dynamic smart playlist.
public enum SmartPlaylistResume: String, CaseIterable, Codable, Sendable {
    case any
    case inProgress = "in_progress"
    case notInProgress = "not_in_progress"

    public var labelKey: String {
        switch self {
        case .any: return "SmartPlaylistResumeAny"
        case .inProgress: return "SmartPlaylistResumeInProgress"
        case .notInProgress: return "SmartPlaylistResumeNotInProgress"
        }
    }
}

/// Allowlisted sort order for a custom dynamic smart playlist.
public enum SmartPlaylistSort: String, CaseIterable, Codable, Sendable {
    case recentlyAdded = "recently_added"
    case mostPlayed = "most_played"
    case title
    case duration

    public var labelKey: String {
        switch self {
        case .recentlyAdded: return "SmartPlaylistSortRecentlyAdded"
        case .mostPlayed: return "SmartPlaylistSortMostPlayed"
        case .title: return "SmartPlaylistSortTitle"
        case .duration: return "SmartPlaylistSortDuration"
        }
    }
}

/// How multiple selected library folders scope a custom smart playlist.
public enum SmartPlaylistFolderScope: String, CaseIterable, Codable, Sendable {
    case any
    case all

    public var labelKey: String {
        switch self {
        case .any: return "SmartPlaylistFolderAny"
        case .all: return "SmartPlaylistFolderAll"
        }
    }
}

/// Editable rule draft sent to the shared core smart-playlist actions.
public struct CustomSmartPlaylistDraft: Codable, Equatable, Sendable {
    public var name: String
    public var mediaKind: SmartPlaylistMediaKind
    public var query: String
    public var tag: String
    public var excludedTags: String
    public var requireAllTags: Bool
    public var watched: SmartPlaylistWatched
    public var resume: SmartPlaylistResume
    public var minPlayCount: Int?
    public var minDurationSecs: Int?
    public var maxDurationSecs: Int?
    public var addedWithinDays: Int?
    public var sort: SmartPlaylistSort
    public var limit: Int
    public var folderIds: [Int64]
    public var folderScope: SmartPlaylistFolderScope

    public init(
        name: String = "",
        mediaKind: SmartPlaylistMediaKind = .any,
        query: String = "",
        tag: String = "",
        excludedTags: String = "",
        requireAllTags: Bool = true,
        watched: SmartPlaylistWatched = .any,
        resume: SmartPlaylistResume = .any,
        minPlayCount: Int? = nil,
        minDurationSecs: Int? = nil,
        maxDurationSecs: Int? = nil,
        addedWithinDays: Int? = nil,
        sort: SmartPlaylistSort = .recentlyAdded,
        limit: Int = 50,
        folderIds: [Int64] = [],
        folderScope: SmartPlaylistFolderScope = .any
    ) {
        self.name = name
        self.mediaKind = mediaKind
        self.query = query
        self.tag = tag
        self.excludedTags = excludedTags
        self.requireAllTags = requireAllTags
        self.watched = watched
        self.resume = resume
        self.minPlayCount = minPlayCount
        self.minDurationSecs = minDurationSecs
        self.maxDurationSecs = maxDurationSecs
        self.addedWithinDays = addedWithinDays
        self.sort = sort
        self.limit = limit
        self.folderIds = folderIds
        self.folderScope = folderScope
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let defaults = CustomSmartPlaylistDraft()
        name = try container.decodeIfPresent(String.self, forKey: .name) ?? defaults.name
        mediaKind = try container.decodeIfPresent(SmartPlaylistMediaKind.self, forKey: .mediaKind) ?? defaults.mediaKind
        query = try container.decodeIfPresent(String.self, forKey: .query) ?? defaults.query
        tag = try container.decodeIfPresent(String.self, forKey: .tag) ?? defaults.tag
        excludedTags = try container.decodeIfPresent(String.self, forKey: .excludedTags) ?? defaults.excludedTags
        requireAllTags = try container.decodeIfPresent(Bool.self, forKey: .requireAllTags) ?? defaults.requireAllTags
        watched = try container.decodeIfPresent(SmartPlaylistWatched.self, forKey: .watched) ?? defaults.watched
        resume = try container.decodeIfPresent(SmartPlaylistResume.self, forKey: .resume) ?? defaults.resume
        minPlayCount = try container.decodeIfPresent(Int.self, forKey: .minPlayCount)
        minDurationSecs = try container.decodeIfPresent(Int.self, forKey: .minDurationSecs)
        maxDurationSecs = try container.decodeIfPresent(Int.self, forKey: .maxDurationSecs)
        addedWithinDays = try container.decodeIfPresent(Int.self, forKey: .addedWithinDays)
        sort = try container.decodeIfPresent(SmartPlaylistSort.self, forKey: .sort) ?? defaults.sort
        limit = try container.decodeIfPresent(Int.self, forKey: .limit) ?? defaults.limit
        folderIds = try container.decodeIfPresent([Int64].self, forKey: .folderIds) ?? defaults.folderIds
        folderScope = try container.decodeIfPresent(SmartPlaylistFolderScope.self, forKey: .folderScope) ?? defaults.folderScope
    }

    private enum CodingKeys: String, CodingKey {
        case name
        case mediaKind = "media_kind"
        case query
        case tag
        case excludedTags = "excluded_tags"
        case requireAllTags = "require_all_tags"
        case watched
        case resume
        case minPlayCount = "min_play_count"
        case minDurationSecs = "min_duration_secs"
        case maxDurationSecs = "max_duration_secs"
        case addedWithinDays = "added_within_days"
        case sort
        case limit
        case folderIds = "folder_ids"
        case folderScope = "folder_scope"
    }
}

/// Persisted custom dynamic smart-playlist rule plus its current match count.
public struct CustomSmartPlaylist: Codable, Equatable, Identifiable, Sendable {
    public let id: Int64
    public let name: String
    public let mediaKind: SmartPlaylistMediaKind
    public let query: String
    public let tag: String
    public let excludedTags: String
    public let requireAllTags: Bool
    public let watched: SmartPlaylistWatched
    public let resume: SmartPlaylistResume
    public let minPlayCount: Int?
    public let minDurationSecs: Int?
    public let maxDurationSecs: Int?
    public let addedWithinDays: Int?
    public let sort: SmartPlaylistSort
    public let limit: Int
    public let folderIds: [Int64]
    public let folderScope: SmartPlaylistFolderScope
    public let createdAt: Int64
    public let updatedAt: Int64
    public let itemCount: Int?

    public init(
        id: Int64,
        name: String,
        mediaKind: SmartPlaylistMediaKind = .any,
        query: String = "",
        tag: String = "",
        excludedTags: String = "",
        requireAllTags: Bool = true,
        watched: SmartPlaylistWatched = .any,
        resume: SmartPlaylistResume = .any,
        minPlayCount: Int? = nil,
        minDurationSecs: Int? = nil,
        maxDurationSecs: Int? = nil,
        addedWithinDays: Int? = nil,
        sort: SmartPlaylistSort = .recentlyAdded,
        limit: Int = 50,
        folderIds: [Int64] = [],
        folderScope: SmartPlaylistFolderScope = .any,
        createdAt: Int64 = 0,
        updatedAt: Int64 = 0,
        itemCount: Int? = nil
    ) {
        self.id = id
        self.name = name
        self.mediaKind = mediaKind
        self.query = query
        self.tag = tag
        self.excludedTags = excludedTags
        self.requireAllTags = requireAllTags
        self.watched = watched
        self.resume = resume
        self.minPlayCount = minPlayCount
        self.minDurationSecs = minDurationSecs
        self.maxDurationSecs = maxDurationSecs
        self.addedWithinDays = addedWithinDays
        self.sort = sort
        self.limit = limit
        self.folderIds = folderIds
        self.folderScope = folderScope
        self.createdAt = createdAt
        self.updatedAt = updatedAt
        self.itemCount = itemCount
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let defaults = CustomSmartPlaylistDraft()
        id = try container.decodeIfPresent(Int64.self, forKey: .id) ?? 0
        name = try container.decodeIfPresent(String.self, forKey: .name) ?? ""
        mediaKind = try container.decodeIfPresent(SmartPlaylistMediaKind.self, forKey: .mediaKind) ?? defaults.mediaKind
        query = try container.decodeIfPresent(String.self, forKey: .query) ?? defaults.query
        tag = try container.decodeIfPresent(String.self, forKey: .tag) ?? defaults.tag
        excludedTags = try container.decodeIfPresent(String.self, forKey: .excludedTags) ?? defaults.excludedTags
        requireAllTags = try container.decodeIfPresent(Bool.self, forKey: .requireAllTags) ?? defaults.requireAllTags
        watched = try container.decodeIfPresent(SmartPlaylistWatched.self, forKey: .watched) ?? defaults.watched
        resume = try container.decodeIfPresent(SmartPlaylistResume.self, forKey: .resume) ?? defaults.resume
        minPlayCount = try container.decodeIfPresent(Int.self, forKey: .minPlayCount)
        minDurationSecs = try container.decodeIfPresent(Int.self, forKey: .minDurationSecs)
        maxDurationSecs = try container.decodeIfPresent(Int.self, forKey: .maxDurationSecs)
        addedWithinDays = try container.decodeIfPresent(Int.self, forKey: .addedWithinDays)
        sort = try container.decodeIfPresent(SmartPlaylistSort.self, forKey: .sort) ?? defaults.sort
        limit = try container.decodeIfPresent(Int.self, forKey: .limit) ?? defaults.limit
        folderIds = try container.decodeIfPresent([Int64].self, forKey: .folderIds) ?? defaults.folderIds
        folderScope = try container.decodeIfPresent(SmartPlaylistFolderScope.self, forKey: .folderScope) ?? defaults.folderScope
        createdAt = try container.decodeIfPresent(Int64.self, forKey: .createdAt) ?? 0
        updatedAt = try container.decodeIfPresent(Int64.self, forKey: .updatedAt) ?? 0
        itemCount = try container.decodeIfPresent(Int.self, forKey: .itemCount)
    }

    public var draft: CustomSmartPlaylistDraft {
        CustomSmartPlaylistDraft(
            name: name,
            mediaKind: mediaKind,
            query: query,
            tag: tag,
            excludedTags: excludedTags,
            requireAllTags: requireAllTags,
            watched: watched,
            resume: resume,
            minPlayCount: minPlayCount,
            minDurationSecs: minDurationSecs,
            maxDurationSecs: maxDurationSecs,
            addedWithinDays: addedWithinDays,
            sort: sort,
            limit: limit,
            folderIds: folderIds,
            folderScope: folderScope
        )
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case name
        case mediaKind = "media_kind"
        case query
        case tag
        case excludedTags = "excluded_tags"
        case requireAllTags = "require_all_tags"
        case watched
        case resume
        case minPlayCount = "min_play_count"
        case minDurationSecs = "min_duration_secs"
        case maxDurationSecs = "max_duration_secs"
        case addedWithinDays = "added_within_days"
        case sort
        case limit
        case folderIds = "folder_ids"
        case folderScope = "folder_scope"
        case createdAt = "created_at"
        case updatedAt = "updated_at"
        case itemCount = "item_count"
    }
}

/// Validation errors mirroring the Linux custom smart-playlist editor and
/// core normalization rules, each mapped to a localized Prism catalog key.
public enum SmartPlaylistValidationError: Error, Equatable, Sendable {
    case emptyName
    case invalidLimit
    case invalidMinPlayCount
    case invalidMinDuration
    case invalidMaxDuration
    case invalidDurationRange
    case invalidAddedWithin

    public var messageKey: String {
        switch self {
        case .emptyName: return "SmartPlaylistNameEmpty"
        case .invalidLimit: return "OsdSmartPlaylistInvalidLimit"
        case .invalidMinPlayCount: return "SmartPlaylistInvalidMinPlayCount"
        case .invalidMinDuration: return "SmartPlaylistInvalidMinDuration"
        case .invalidMaxDuration: return "SmartPlaylistInvalidMaxDuration"
        case .invalidDurationRange: return "SmartPlaylistInvalidDurationRange"
        case .invalidAddedWithin: return "SmartPlaylistInvalidAddedWithin"
        }
    }
}

public enum MediaTagList {
    /// Canonical comma-separated tag list matching `lumina_core::normalize_media_tag_list`.
    public static func normalize(_ raw: String) -> String {
        var seen: [String] = []
        for part in raw.split(separator: ",", omittingEmptySubsequences: false) {
            let trimmed = part.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { continue }
            if seen.contains(where: { $0.caseInsensitiveCompare(trimmed) == .orderedSame }) {
                continue
            }
            seen.append(trimmed)
        }
        return seen.joined(separator: ", ")
    }
}

/// Raw string field values captured by the SwiftUI smart-playlist editor.
public struct CustomSmartPlaylistFormValues: Equatable, Sendable {
    public var name: String
    public var query: String
    public var tag: String
    public var excludedTags: String
    public var requireAllTags: Bool
    public var mediaKind: SmartPlaylistMediaKind
    public var watched: SmartPlaylistWatched
    public var resume: SmartPlaylistResume
    public var sort: SmartPlaylistSort
    public var minPlayCount: String
    public var minDurationSecs: String
    public var maxDurationSecs: String
    public var addedWithinDays: String
    public var limit: String
    public var folderIds: [Int64]
    public var folderScope: SmartPlaylistFolderScope

    public init(draft: CustomSmartPlaylistDraft) {
        name = draft.name
        query = draft.query
        tag = draft.tag
        excludedTags = draft.excludedTags
        requireAllTags = draft.requireAllTags
        mediaKind = draft.mediaKind
        watched = draft.watched
        resume = draft.resume
        sort = draft.sort
        minPlayCount = draft.minPlayCount.map(String.init) ?? ""
        minDurationSecs = draft.minDurationSecs.map(String.init) ?? ""
        maxDurationSecs = draft.maxDurationSecs.map(String.init) ?? ""
        addedWithinDays = draft.addedWithinDays.map(String.init) ?? ""
        limit = String(draft.limit)
        folderIds = draft.folderIds
        folderScope = draft.folderScope
    }

    private static func optionalUInt(_ raw: String, error: SmartPlaylistValidationError) throws -> Int? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return nil }
        guard let value = Int(trimmed), value >= 0,
              value <= Int(UInt32.max) else { throw error }
        return value
    }

    public func buildDraft() throws -> CustomSmartPlaylistDraft {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else { throw SmartPlaylistValidationError.emptyName }
        let trimmedLimit = limit.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let limitValue = Int(trimmedLimit), (1...500).contains(limitValue) else {
            throw SmartPlaylistValidationError.invalidLimit
        }
        let minPlay = try Self.optionalUInt(minPlayCount, error: .invalidMinPlayCount)
        let minDuration = try Self.optionalUInt(minDurationSecs, error: .invalidMinDuration)
        let maxDuration = try Self.optionalUInt(maxDurationSecs, error: .invalidMaxDuration)
        if let minDuration, let maxDuration, minDuration > maxDuration {
            throw SmartPlaylistValidationError.invalidDurationRange
        }
        let addedWithin = try Self.optionalUInt(addedWithinDays, error: .invalidAddedWithin)
        if addedWithin == 0 {
            throw SmartPlaylistValidationError.invalidAddedWithin
        }
        let normalizedFolders = Array(Set(folderIds.filter { $0 > 0 })).sorted()
        return CustomSmartPlaylistDraft(
            name: trimmedName,
            mediaKind: mediaKind,
            query: query.trimmingCharacters(in: .whitespacesAndNewlines),
            tag: MediaTagList.normalize(tag),
            excludedTags: MediaTagList.normalize(excludedTags),
            requireAllTags: requireAllTags,
            watched: watched,
            resume: resume,
            minPlayCount: minPlay,
            minDurationSecs: minDuration,
            maxDurationSecs: maxDuration,
            addedWithinDays: addedWithin,
            sort: sort,
            limit: limitValue,
            folderIds: normalizedFolders,
            folderScope: folderScope
        )
    }
}

public enum SmartPlaylistNaming {
    /// Pick an unused localized duplicate name matching Linux semantics.
    public static func duplicateName(locale: AppLocale, existing: [String], base: String) -> String {
        let trimmed = base.trimmingCharacters(in: .whitespacesAndNewlines)
        let first = L10n.format("SmartPlaylistCopyName", locale: locale, [trimmed])
        if !existing.contains(first) { return first }
        for suffix in 2...(existing.count + 2) {
            let candidate = L10n.format(
                "SmartPlaylistCopyNameNumbered",
                locale: locale,
                [trimmed, String(suffix)]
            )
            if !existing.contains(candidate) { return candidate }
        }
        return first
    }
}

/// One playback-history entry with resume-rule annotations.
public struct HistoryEntry: Codable, Equatable, Identifiable, Sendable {
    public let uri: String
    public let title: String
    public let durationSecs: Double
    public let positionSecs: Double
    public let audioTrack: Int64?
    public let subtitleTrack: Int64?
    public let secondarySubtitleTrack: Int64?
    public let playCount: Int
    public let updatedAt: Int64
    public let progress: Double
    public let resumable: Bool
    public let completed: Bool

    public init(
        uri: String,
        title: String,
        durationSecs: Double = 0,
        positionSecs: Double = 0,
        audioTrack: Int64? = nil,
        subtitleTrack: Int64? = nil,
        secondarySubtitleTrack: Int64? = nil,
        playCount: Int = 0,
        updatedAt: Int64 = 0,
        progress: Double = 0,
        resumable: Bool? = nil,
        completed: Bool? = nil
    ) {
        self.uri = uri
        self.title = title
        self.durationSecs = durationSecs
        self.positionSecs = positionSecs
        self.audioTrack = audioTrack
        self.subtitleTrack = subtitleTrack
        self.secondarySubtitleTrack = secondarySubtitleTrack
        self.playCount = playCount
        self.updatedAt = updatedAt
        self.progress = progress
        self.resumable = resumable ?? ResumeRules.isResumable(positionSecs: positionSecs, durationSecs: durationSecs)
        self.completed = completed ?? ResumeRules.isCompleted(positionSecs: positionSecs, durationSecs: durationSecs)
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        uri = try container.decodeIfPresent(String.self, forKey: .uri) ?? ""
        title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        durationSecs = try container.decodeIfPresent(Double.self, forKey: .durationSecs) ?? 0
        positionSecs = try container.decodeIfPresent(Double.self, forKey: .positionSecs) ?? 0
        audioTrack = try container.decodeIfPresent(Int64.self, forKey: .audioTrack)
        subtitleTrack = try container.decodeIfPresent(Int64.self, forKey: .subtitleTrack)
        secondarySubtitleTrack = try container.decodeIfPresent(Int64.self, forKey: .secondarySubtitleTrack)
        playCount = try container.decodeIfPresent(Int.self, forKey: .playCount) ?? 0
        updatedAt = try container.decodeIfPresent(Int64.self, forKey: .updatedAt) ?? 0
        progress = try container.decodeIfPresent(Double.self, forKey: .progress) ?? 0
        resumable = try container.decodeIfPresent(Bool.self, forKey: .resumable)
            ?? ResumeRules.isResumable(positionSecs: positionSecs, durationSecs: durationSecs)
        completed = try container.decodeIfPresent(Bool.self, forKey: .completed)
            ?? ResumeRules.isCompleted(positionSecs: positionSecs, durationSecs: durationSecs)
    }

    public var id: String { uri }
    public var source: MediaSource { MediaSource.fromStoredURI(uri) }
    public var progressFraction: Double {
        if progress.isFinite, progress > 0 { return min(max(progress, 0.0), 1.0) }
        guard durationSecs > 0, positionSecs > 0 else { return 0 }
        return min(max(positionSecs / durationSecs, 0.0), 1.0)
    }
    public var positionMs: Int { max(0, Int((positionSecs * 1000.0).rounded())) }
    public var durationMs: Int { max(0, Int((durationSecs * 1000.0).rounded())) }
    public var playedUnixMs: Int64 { max(0, updatedAt) }

    private enum CodingKeys: String, CodingKey {
        case uri
        case title
        case durationSecs = "duration_secs"
        case positionSecs = "position_secs"
        case audioTrack = "audio_track"
        case subtitleTrack = "subtitle_track"
        case secondarySubtitleTrack = "secondary_subtitle_track"
        case playCount = "play_count"
        case updatedAt = "updated_at"
        case progress
        case resumable
        case completed
    }
}

/// Saved user playlist summary.
public struct SavedPlaylist: Codable, Equatable, Identifiable, Sendable {
    public let id: Int64
    public let name: String
    public let itemCount: Int
    public let updatedAt: Int64

    public init(id: Int64, name: String, itemCount: Int = 0, updatedAt: Int64 = 0) {
        self.id = id
        self.name = name
        self.itemCount = itemCount
        self.updatedAt = updatedAt
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decodeIfPresent(Int64.self, forKey: .id) ?? 0
        name = try container.decodeIfPresent(String.self, forKey: .name) ?? ""
        itemCount = try container.decodeIfPresent(Int.self, forKey: .itemCount) ?? 0
        updatedAt = try container.decodeIfPresent(Int64.self, forKey: .updatedAt) ?? 0
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case name
        case itemCount = "item_count"
        case updatedAt = "updated_at"
    }
}

/// One saved-playlist entry.
public struct SavedPlaylistItem: Codable, Equatable, Sendable {
    public let source: MediaSource
    public let title: String
    public let durationSecs: Double?
    public let startSecs: Double?
    public let endSecs: Double?

    public init(
        source: MediaSource,
        title: String,
        durationSecs: Double? = nil,
        startSecs: Double? = nil,
        endSecs: Double? = nil
    ) {
        self.source = source
        self.title = title
        self.durationSecs = durationSecs
        self.startSecs = startSecs
        self.endSecs = endSecs
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        source = try container.decode(MediaSource.self, forKey: .source)
        title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        durationSecs = try container.decodeIfPresent(Double.self, forKey: .durationSecs)
        startSecs = try container.decodeIfPresent(Double.self, forKey: .startSecs)
        endSecs = try container.decodeIfPresent(Double.self, forKey: .endSecs)
    }

    public var displayTitle: String {
        if !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return title }
        switch source {
        case .localPath(let path):
            return URL(fileURLWithPath: path).lastPathComponent
        case .uri(let uri):
            return uri
        case .fileDescriptor(_, let displayName):
            return displayName
        }
    }

    private enum CodingKeys: String, CodingKey {
        case source
        case title
        case durationSecs = "duration_secs"
        case startSecs = "start_secs"
        case endSecs = "end_secs"
    }
}

/// One favorited media item.
public struct FavoriteEntry: Codable, Equatable, Identifiable, Sendable {
    public let uri: String
    public let title: String
    public let mediaKind: String
    public let addedAt: Int64

    public init(uri: String, title: String, mediaKind: String = "video", addedAt: Int64 = 0) {
        self.uri = uri
        self.title = title
        self.mediaKind = mediaKind
        self.addedAt = addedAt
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        uri = try container.decodeIfPresent(String.self, forKey: .uri) ?? ""
        title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        mediaKind = try container.decodeIfPresent(String.self, forKey: .mediaKind) ?? "video"
        addedAt = try container.decodeIfPresent(Int64.self, forKey: .addedAt) ?? 0
    }

    public var id: String { uri }
    public var source: MediaSource { MediaSource.fromStoredURI(uri) }

    private enum CodingKeys: String, CodingKey {
        case uri
        case title
        case mediaKind = "media_kind"
        case addedAt = "added_at"
    }
}

/// Unfiltered favorites membership retained independently from the Favorites
/// screen search filter so library hearts and toggle labels stay truthful.
public struct FavoriteMembership: Equatable, Sendable {
    public private(set) var uris: Set<String>

    public init(uris: Set<String> = []) {
        self.uris = uris
    }

    public mutating func replace(entries: [FavoriteEntry]) {
        uris = Set(entries.map(\.uri))
    }

    public mutating func set(_ uri: String, favorite: Bool) {
        if favorite {
            uris.insert(uri)
        } else {
            uris.remove(uri)
        }
    }

    public func contains(_ uri: String) -> Bool {
        uris.contains(uri)
    }

    public var isEmpty: Bool { uris.isEmpty }
}

/// Local search filter for the Favorites screen (case-insensitive title/URI).
public enum FavoritesFilter {
    public static func filtered(_ entries: [FavoriteEntry], query: String) -> [FavoriteEntry] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return entries }
        return entries.filter { entry in
            entry.title.localizedCaseInsensitiveContains(needle)
                || entry.uri.localizedCaseInsensitiveContains(needle)
        }
    }
}

/// Canonical global-search categories in display order.
public enum GlobalSearchCategory: String, CaseIterable, Codable, Hashable, Sendable {
    case queue
    case library
    case favorite
    case history
    case savedPlaylist = "saved_playlist"

    public var titleKey: String {
        switch self {
        case .queue: return "GlobalSearchQueue"
        case .library: return "GlobalSearchLibrary"
        case .favorite: return "GlobalSearchFavorites"
        case .history: return "GlobalSearchHistory"
        case .savedPlaylist: return "GlobalSearchSaved"
        }
    }

    public var systemImage: String {
        switch self {
        case .queue: return "list.bullet"
        case .library: return "books.vertical"
        case .favorite: return "heart"
        case .history: return "clock.arrow.circlepath"
        case .savedPlaylist: return "music.note.list"
        }
    }
}

/// One merged global-search hit.
public struct GlobalSearchHit: Codable, Equatable, Identifiable, Sendable {
    public let kind: String
    public let title: String
    public let uri: String
    public let subtitle: String
    public let source: MediaSource?
    public let playlistId: Int64?
    public let playlistItemCount: Int?
    public let mediaKind: String?
    public let durationSecs: Double?

    public init(
        kind: String,
        title: String,
        uri: String = "",
        subtitle: String = "",
        source: MediaSource? = nil,
        playlistId: Int64? = nil,
        playlistItemCount: Int? = nil,
        mediaKind: String? = nil,
        durationSecs: Double? = nil
    ) {
        self.kind = kind
        self.title = title
        self.uri = uri
        self.subtitle = subtitle
        self.source = source
        self.playlistId = playlistId
        self.playlistItemCount = playlistItemCount
        self.mediaKind = mediaKind
        self.durationSecs = durationSecs
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        kind = try container.decodeIfPresent(String.self, forKey: .kind) ?? "queue"
        title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        uri = try container.decodeIfPresent(String.self, forKey: .uri) ?? ""
        subtitle = try container.decodeIfPresent(String.self, forKey: .subtitle) ?? ""
        source = try container.decodeIfPresent(MediaSource.self, forKey: .source)
        playlistId = try container.decodeIfPresent(Int64.self, forKey: .playlistId)
        playlistItemCount = try container.decodeIfPresent(Int.self, forKey: .playlistItemCount)
        mediaKind = try container.decodeIfPresent(String.self, forKey: .mediaKind)
        durationSecs = try container.decodeIfPresent(Double.self, forKey: .durationSecs)
    }

    public var category: GlobalSearchCategory {
        GlobalSearchCategory(rawValue: kind) ?? .library
    }

    /// Stable-ish wire identity; duplicate queue tracks can share this value.
    /// SwiftUI lists must use `GlobalSearchGroup.indexedHits` (or index-based
    /// ids) instead of iterating `id` directly.
    public var id: String {
        "\(kind)|\(playlistId.map(String.init) ?? "")|\(uri)|\(title)"
    }

    public var playableSource: MediaSource {
        if let source { return source }
        if let playlistId {
            return .uri("playlist://\(playlistId)")
        }
        return MediaSource.fromStoredURI(uri)
    }

    public var isPlaylistReference: Bool {
        category == .savedPlaylist && playlistId != nil
    }

    /// Localized row detail text. Library/favorite rows use structured
    /// `mediaKind` (Video/Audio keys) and saved-playlist rows use the
    /// structured `playlistItemCount` (ItemCountOne/ItemCountMany) instead of
    /// the core's English subtitle strings; queue/history details already carry
    /// names or formatted durations.
    public func localizedSubtitle(locale: AppLocale) -> String {
        switch category {
        case .savedPlaylist:
            if let count = playlistItemCount {
                let key = count == 1 ? "ItemCountOne" : "ItemCountMany"
                return L10n.format(key, locale: locale, ["\(count)"])
            }
            return subtitle
        case .library, .favorite:
            let normalizedKind = mediaKind?.lowercased()
                ?? (subtitle == "Audio" ? "audio" : (subtitle == "Video" ? "video" : nil))
            if normalizedKind == "audio" {
                return L10n.string("Audio", locale: locale)
            }
            if normalizedKind == "video" {
                return L10n.string("Video", locale: locale)
            }
            return subtitle
        case .queue, .history:
            return subtitle
        }
    }

    private enum CodingKeys: String, CodingKey {
        case kind
        case title
        case uri
        case subtitle
        case source
        case playlistId = "playlist_id"
        case playlistItemCount = "playlist_item_count"
        case mediaKind = "media_kind"
        case durationSecs = "duration_secs"
    }
}

/// One collision-safe row identity for a global-search hit, derived from its
/// position within the group rather than potentially-duplicate track fields.
public struct GlobalSearchHitRow: Identifiable, Equatable, Sendable {
    public let id: String
    public let index: Int
    public let hit: GlobalSearchHit

    public init(groupKind: String, index: Int, hit: GlobalSearchHit) {
        self.id = "\(groupKind)#\(index)"
        self.index = index
        self.hit = hit
    }
}

/// One category group of global-search hits.
public struct GlobalSearchGroup: Codable, Equatable, Sendable {
    public let kind: String
    public let hits: [GlobalSearchHit]

    public init(kind: String, hits: [GlobalSearchHit]) {
        self.kind = kind
        self.hits = hits
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        kind = try container.decodeIfPresent(String.self, forKey: .kind) ?? "library"
        hits = try container.decodeIfPresent([GlobalSearchHit].self, forKey: .hits) ?? []
    }

    public var category: GlobalSearchCategory {
        GlobalSearchCategory(rawValue: kind) ?? .library
    }

    /// Index-based rows with unique ids even when duplicate queue tracks share
    /// the same title/URI/kind fields.
    public var indexedHits: [GlobalSearchHitRow] {
        hits.enumerated().map { index, hit in
            GlobalSearchHitRow(groupKind: kind, index: index, hit: hit)
        }
    }

    private enum CodingKeys: String, CodingKey {
        case kind
        case hits
    }
}

/// Result of a global search grouped by source category.
public struct GlobalSearchResult: Codable, Equatable, Sendable {
    public let query: String
    public let groups: [GlobalSearchGroup]
    public let total: Int

    public init(query: String, groups: [GlobalSearchGroup] = [], total: Int? = nil) {
        self.query = query
        self.groups = groups
        self.total = total ?? groups.reduce(0) { $0 + $1.hits.count }
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        query = try container.decodeIfPresent(String.self, forKey: .query) ?? ""
        groups = try container.decodeIfPresent([GlobalSearchGroup].self, forKey: .groups) ?? []
        let decodedTotal = try container.decodeIfPresent(Int.self, forKey: .total)
        total = decodedTotal ?? groups.reduce(0) { $0 + $1.hits.count }
    }

    public var isEmpty: Bool { groups.isEmpty || total == 0 }

    /// Groups in canonical category order, dropping empty groups.
    public var orderedGroups: [GlobalSearchGroup] {
        GlobalSearchCategory.allCases.compactMap { category in
            let matching = groups.filter { $0.category == category }
            let hits = matching.flatMap(\.hits)
            return hits.isEmpty ? nil : GlobalSearchGroup(kind: category.rawValue, hits: hits)
        }
    }

    public func hits(for category: GlobalSearchCategory) -> [GlobalSearchHit] {
        groups.filter { $0.category == category }.flatMap(\.hits)
    }

    /// True when the query only returned a saved-playlist reference (the UI
    /// must open/play the playlist instead of opening a media source).
    public var playableHits: [GlobalSearchHit] {
        groups.flatMap(\.hits).filter { !$0.isPlaylistReference }
    }

    private enum CodingKeys: String, CodingKey {
        case query
        case groups
        case total
    }
}

/// Compact media duration formatting shared by the P2 content views.
public enum DurationFormatter {
    public static func format(_ seconds: Double) -> String {
        guard seconds.isFinite, seconds >= 0 else { return "0:00" }
        let total = Int(seconds.rounded(.down))
        let hours = total / 3600
        let minutes = (total % 3600) / 60
        let secs = total % 60
        if hours > 0 {
            return String(format: "%d:%02d:%02d", hours, minutes, secs)
        }
        return String(format: "%d:%02d", minutes, secs)
    }
}


/// Bounded library background worker limits shared by AppModel and tests.
public enum MediaLibraryLimits {
    /// Maximum local videos fetched per metadata-probe page (matches the Rust
    /// bridge `DEFAULT_PROBE_LIMIT`).
    public static let probeBatchLimit = 20
    /// Maximum concurrent AVFoundation probe loads within one batch.
    public static let probeConcurrencyLimit = 4
}

/// Keyset cursor for the bounded missing-video-metadata backfill query,
/// matching `lumina_core::VideoMetadataProbeCursor` / Rust bridge JSON.
public struct VideoMetadataProbeCursor: Codable, Equatable, Sendable {
    public let durationPriority: Int
    public let scannedAt: Int64
    public let id: Int64

    public init(durationPriority: Int, scannedAt: Int64, id: Int64) {
        self.durationPriority = durationPriority
        self.scannedAt = scannedAt
        self.id = id
    }

    public init(item: LibraryMediaItem) {
        let hasDuration = (item.durationSecs ?? 0) > 0
        self.durationPriority = hasDuration ? 1 : 0
        self.scannedAt = item.scannedAt
        self.id = item.id
    }

    private enum CodingKeys: String, CodingKey {
        case durationPriority = "duration_priority"
        case scannedAt = "scanned_at"
        case id
    }
}

public enum MediaProbePlan {
    /// Return the next keyset cursor only when a full batch was returned, so
    /// the worker stops on a short/empty page instead of looping forever.
    public static func nextCursor(after items: [LibraryMediaItem], limit: Int) -> VideoMetadataProbeCursor? {
        guard limit > 0, items.count >= limit, let last = items.last else { return nil }
        return VideoMetadataProbeCursor(item: last)
    }
}

/// Sanitized AVFoundation probe values used by the bounded background metadata
/// probe. Non-finite/non-positive durations and dimensions become `nil` so
/// `JSONEncoder` never rejects the bridge request (and valid dimensions are not
/// dropped because of an indefinite duration).
public struct VideoProbeResult: Equatable, Sendable {
    public let durationSecs: Double?
    public let width: Int?
    public let height: Int?

    public init(durationSecs: Double? = nil, width: Int? = nil, height: Int? = nil) {
        self.durationSecs = durationSecs
        self.width = width
        self.height = height
    }

    public var isEmpty: Bool {
        durationSecs == nil && width == nil && height == nil
    }
}

public enum MetadataProbeSanitizer {
    public static func sanitizeDuration(_ seconds: Double?) -> Double? {
        guard let seconds, seconds.isFinite, seconds > 0 else { return nil }
        return seconds
    }

    public static func sanitizeDimension(_ value: Double?) -> Int? {
        guard let value, value.isFinite, value > 0 else { return nil }
        let rounded = Int(value.rounded())
        return rounded > 0 ? rounded : nil
    }

    public static func result(
        durationSecs: Double?,
        width: Double?,
        height: Double?
    ) -> VideoProbeResult {
        VideoProbeResult(
            durationSecs: sanitizeDuration(durationSecs),
            width: sanitizeDimension(width),
            height: sanitizeDimension(height)
        )
    }
}
