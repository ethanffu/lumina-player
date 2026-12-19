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
