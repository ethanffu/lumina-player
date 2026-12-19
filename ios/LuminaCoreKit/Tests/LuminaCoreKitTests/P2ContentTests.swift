import XCTest
@testable import LuminaCoreKit

final class P2ContentTests: XCTestCase {
    private let decoder = JSONDecoder()
    private let encoder = JSONEncoder()

    private func decode<T: Decodable>(_ type: T.Type, from json: String) throws -> T {
        try decoder.decode(type, from: Data(json.utf8))
    }

    private func capabilitiesJSON(extraFields: String = "") -> String {
        let fields = [
            "\"api_version\": 1",
            "\"supported_commands\": [\"load\", \"play\"]",
            "\"hwdec_modes\": [\"auto-safe\", \"videotoolbox\"]",
            "\"speed_range\": {\"min\": 0.25, \"max\": 4.0}",
            "\"volume_max_percent\": 100",
            "\"supports_local_playback\": true",
            "\"supports_network\": true",
            "\"supports_direct_url\": true",
            "\"supports_custom_headers\": false",
            "\"supports_fd\": false",
            "\"supports_surface\": true",
            "\"supports_background_audio\": false",
            "\"supports_picture_in_picture\": false",
            "\"supports_track_select\": true",
            "\"supports_external_subtitle\": true",
            "\"supports_ass_styling\": false",
            "\"supports_dual_subtitles\": false",
            "\"supports_subtitle_delay\": false",
            "\"supports_subtitle_style\": true",
            "\"supports_chapters\": false",
            "\"supports_ab_loop\": true",
            "\"supports_screenshot\": false",
            "\"supports_frame_step\": false",
            "\"supports_video_transform\": false",
            "\"supports_video_adjustments\": false",
            "\"supports_video_crop\": false",
            "\"supports_deinterlace\": false",
            "\"supports_tone_mapping_modes\": false",
            "\"supports_deband\": false",
            "\"supports_interpolation\": false",
            "\"supports_glsl_shaders\": false",
            "\"supports_audio_delay\": false",
            "\"supports_audio_eq\": false",
            "\"supports_audio_normalization\": false",
            "\"supports_replaygain\": false",
            "\"supports_gapless\": false",
            "\"supports_channel_mix\": false",
            "\"supports_visualizer\": false",
            "\"supports_audio_devices\": false",
            "\"supports_network_config\": false",
            "\"supports_ytdl\": false",
            "\"supports_ffmpeg\": false",
            "\"supports_embedded_subtitle_extraction\": false",
            "\"supports_stats\": false",
            "\"supports_hwdec_control\": false",
            "\"supports_themes\": true",
            "\"supports_locale\": true",
            "\"supports_shortcuts\": true",
        ]
        var all = fields
        if !extraFields.isEmpty { all.append(extraFields) }
        return "{ \(all.joined(separator: ", ")) }"
    }

    func testLibraryPageDecodesAndDefaultsMissingOptionalFields() throws {
        let json = """
        {
          "items": [
            {
              "id": 7,
              "folder_id": 1,
              "uri": "/sandbox/movie.mp4",
              "title": "Movie",
              "artist": "Artist",
              "album": null,
              "media_kind": "video",
              "duration_secs": 120.0,
              "video_width": 1920,
              "video_height": 1080,
              "file_size": 2048,
              "modified_at": 100,
              "scanned_at": 200,
              "watched": true,
              "tags": ["tag-a", "tag-b"],
              "favorite": true,
              "progress": 0.5
            },
            {
              "id": 8,
              "uri": "https://example.invalid/audio.mp3",
              "title": "Song",
              "media_kind": "audio"
            }
          ],
          "total": 2,
          "offset": 0,
          "limit": 100,
          "tags": ["tag-a", "tag-b"],
          "missing_metadata": false
        }
        """
        let page = try decode(LibraryPage.self, from: json)
        XCTAssertEqual(page.total, 2)
        XCTAssertEqual(page.items.count, 2)
        XCTAssertEqual(page.tags, ["tag-a", "tag-b"])
        XCTAssertEqual(page.items[0].mediaKind, "video")
        XCTAssertTrue(page.items[0].watched)
        XCTAssertTrue(page.items[0].favorite)
        XCTAssertEqual(page.items[0].tags, ["tag-a", "tag-b"])
        XCTAssertEqual(page.items[0].progressFraction, 0.5, accuracy: 0.0001)
        XCTAssertEqual(page.items[0].source, .localPath("/sandbox/movie.mp4"))
        XCTAssertEqual(page.items[1].mediaKind, "audio")
        XCTAssertTrue(page.items[1].isAudio)
        XCTAssertFalse(page.items[1].watched)
        XCTAssertEqual(page.items[1].tags, [])
        XCTAssertEqual(page.items[1].source, .uri("https://example.invalid/audio.mp3"))
        XCTAssertEqual(page.items[0].id, 7)
    }

    func testHistoryPlaylistFavoriteAndSearchDTOsDecode() throws {
        let historyJSON = """
        [
          {
            "uri": "/sandbox/a.mp4",
            "title": "A",
            "duration_secs": 100.0,
            "position_secs": 30.0,
            "play_count": 2,
            "updated_at": 1700000000000,
            "progress": 0.3,
            "resumable": true,
            "completed": false
          },
          {
            "uri": "https://example.invalid/b.m3u8",
            "title": "B",
            "duration_secs": 0.0,
            "position_secs": 4.0,
            "resumable": false
          }
        ]
        """
        let history = try decode([HistoryEntry].self, from: historyJSON)
        XCTAssertEqual(history.count, 2)
        XCTAssertTrue(history[0].resumable)
        XCTAssertFalse(history[0].completed)
        XCTAssertEqual(history[0].progressFraction, 0.3, accuracy: 0.0001)
        XCTAssertEqual(history[0].positionMs, 30_000)
        XCTAssertEqual(history[0].durationMs, 100_000)
        XCTAssertEqual(history[0].playedUnixMs, 1_700_000_000_000)
        XCTAssertFalse(history[1].resumable)
        XCTAssertEqual(history[1].source, .uri("https://example.invalid/b.m3u8"))
        XCTAssertEqual(history[1].playCount, 0)

        let playlistJSON = """
        {
          "id": 3,
          "name": "Mix",
          "item_count": 2,
          "updated_at": 55
        }
        """
        let playlist = try decode(SavedPlaylist.self, from: playlistJSON)
        XCTAssertEqual(playlist.id, 3)
        XCTAssertEqual(playlist.name, "Mix")
        XCTAssertEqual(playlist.itemCount, 2)
        XCTAssertEqual(playlist.updatedAt, 55)

        let itemJSON = """
        {
          "source": {"local_path": "/sandbox/clip.mp4"},
          "title": "Clip",
          "duration_secs": 12.5,
          "start_secs": 1.0
        }
        """
        let item = try decode(SavedPlaylistItem.self, from: itemJSON)
        XCTAssertEqual(item.displayTitle, "Clip")
        XCTAssertEqual(item.durationSecs, 12.5)
        XCTAssertEqual(item.startSecs, 1.0)
        XCTAssertEqual(item.source, .localPath("/sandbox/clip.mp4"))

        let favoritesJSON = """
        [{"uri": "/sandbox/a.mp4", "title": "A", "media_kind": "video", "added_at": 99}]
        """
        let favorites = try decode([FavoriteEntry].self, from: favoritesJSON)
        XCTAssertEqual(favorites.count, 1)
        XCTAssertEqual(favorites[0].mediaKind, "video")
        XCTAssertEqual(favorites[0].addedAt, 99)

        let searchJSON = """
        {
          "query": "clip",
          "total": 2,
          "groups": [
            {
              "kind": "saved_playlist",
              "hits": [
                {"kind": "saved_playlist", "title": "Clip Mix", "uri": "", "subtitle": "2 items", "playlist_id": 9, "playlist_item_count": 2}
              ]
            },
            {
              "kind": "library",
              "hits": [
                {"kind": "library", "title": "Clip", "uri": "/sandbox/clip.mp4", "subtitle": "Video", "source": {"local_path": "/sandbox/clip.mp4"}, "media_kind": "video", "duration_secs": 12.5}
              ]
            }
          ]
        }
        """
        let search = try decode(GlobalSearchResult.self, from: searchJSON)
        XCTAssertEqual(search.total, 2)
        XCTAssertEqual(search.orderedGroups.map(\.category), [.library, .savedPlaylist])
        XCTAssertEqual(search.hits(for: .savedPlaylist).count, 1)
        XCTAssertEqual(search.hits(for: .library).first?.title, "Clip")
        XCTAssertTrue(search.hits(for: .savedPlaylist).first?.isPlaylistReference == true)
        XCTAssertEqual(search.hits(for: .savedPlaylist).first?.playlistItemCount, 2)
        XCTAssertEqual(search.playableHits.count, 1)
        XCTAssertEqual(search.playableHits.first?.title, "Clip")
        XCTAssertEqual(
            search.hits(for: .savedPlaylist).first?.localizedSubtitle(locale: .en),
            "2 items"
        )
        XCTAssertEqual(
            search.hits(for: .savedPlaylist).first?.localizedSubtitle(locale: .zhCn),
            "2 个项目"
        )
        XCTAssertEqual(search.hits(for: .library).first?.localizedSubtitle(locale: .en), "Video")
        XCTAssertEqual(search.hits(for: .library).first?.localizedSubtitle(locale: .zhCn), "视频")
    }

    func testSnapshotEventAndResponseDecodeWithLegacyFallback() throws {
        let legacySnapshot = """
        {
          "status": "idle",
          "source": null,
          "title": "",
          "position": 0.0,
          "duration": 0.0,
          "volume": 100.0,
          "muted": false,
          "speed": 1.0,
          "buffering": false,
          "buffering_percent": null,
          "audio_tracks": [],
          "subtitle_tracks": [],
          "active_audio_track": null,
          "active_subtitle_track": null,
          "subtitle_visible": true,
          "chapters": [],
          "current_chapter": null,
          "hwdec_requested": "auto-safe",
          "hwdec_in_use": null,
          "last_error": null,
          "viewport": {"width": 1280, "height": 720},
          "playlist": {"items": [], "cursor": null, "repeat": "off"}
        }
        """
        let legacy = try decode(BridgeSnapshot.self, from: legacySnapshot)
        XCTAssertTrue(legacy.libraryFolders.isEmpty)
        XCTAssertTrue(legacy.recentInProgress.isEmpty)
        XCTAssertFalse(legacy.isFavorite)
        XCTAssertNil(legacy.appearance)

        let extendedSnapshot = """
        {
          "status": "paused",
          "source": {"local_path": "/sandbox/clip.mp4"},
          "title": "Clip",
          "position": 10.0,
          "duration": 100.0,
          "volume": 80.0,
          "muted": false,
          "speed": 1.0,
          "buffering": false,
          "buffering_percent": null,
          "audio_tracks": [],
          "subtitle_tracks": [],
          "active_audio_track": null,
          "active_subtitle_track": null,
          "subtitle_visible": true,
          "chapters": [],
          "current_chapter": null,
          "hwdec_requested": "auto-safe",
          "hwdec_in_use": null,
          "last_error": null,
          "viewport": {"width": 1280, "height": 720},
          "playlist": {"items": [], "cursor": null, "repeat": "off"},
          "library_folders": [{"id": 1, "path": "/sandbox/media", "added_at": 5, "last_scanned_at": 6, "item_count": 3}],
          "recent_in_progress": [{"uri": "/sandbox/clip.mp4", "title": "Clip", "duration_secs": 100.0, "position_secs": 30.0, "resumable": true}],
          "is_favorite": true
        }
        """
        let extended = try decode(BridgeSnapshot.self, from: extendedSnapshot)
        XCTAssertEqual(extended.libraryFolders.count, 1)
        XCTAssertEqual(extended.libraryFolders[0].itemCount, 3)
        XCTAssertEqual(extended.libraryFolders[0].displayName, "media")
        XCTAssertEqual(extended.recentInProgress.count, 1)
        XCTAssertTrue(extended.recentInProgress[0].resumable)
        XCTAssertTrue(extended.isFavorite)

        let legacyResponse = try decode(BridgeEventsResponse.self, from: #"{"events":[{"event":"library_changed"}]}"#)
        XCTAssertEqual(legacyResponse.events.count, 1)
        XCTAssertNil(legacyResponse.libraryPage)
        XCTAssertNil(legacyResponse.search)
        XCTAssertNil(legacyResponse.savedPlaylists)
        XCTAssertNil(legacyResponse.favorites)
        XCTAssertNil(legacyResponse.exportedItems)

        let osd = try decode(BridgeEvent.self, from: #"{"event":"osd","kind":"info","text":"Saved playlist: Mix","i18n_key":"OsdPlaylistSaved","i18n_args":["Mix"]}"#)
        XCTAssertEqual(osd.i18nKey, "OsdPlaylistSaved")
        XCTAssertEqual(osd.i18nArgs, ["Mix"])
        let legacyOsd = try decode(BridgeEvent.self, from: #"{"event":"osd","kind":"volume","text":"Volume 80%"}"#)
        XCTAssertNil(legacyOsd.i18nKey)
        XCTAssertNil(legacyOsd.i18nArgs)
    }

    func testBridgeActionEncodesAndDecodesP2ContentActions() throws {
        let cases: [(BridgeAction, String)] = [
            (.addLibraryFolder(path: "/sandbox/media"), "add_library_folder"),
            (.removeLibraryFolder(id: 4), "remove_library_folder"),
            (.listLibraryFolders, "list_library_folders"),
            (.scanLibrary(folderId: 4, refreshMetadata: true), "scan_library"),
            (
                .queryLibrary(kind: "video", query: "clip", sortBy: "duration_desc", watched: "unwatched", tag: "tag", offset: 20, limit: 50),
                "query_library"
            ),
            (.missingVideoMetadata(limit: 5), "missing_video_metadata"),
            (
                .updateProbedVideoMetadata(uri: "/sandbox/a.mp4", expectedModifiedAt: 10, durationSecs: 20.0, videoWidth: 640, videoHeight: 360),
                "update_probed_video_metadata"
            ),
            (.globalSearch(query: "clip"), "global_search"),
            (.listHistory(limit: 50), "list_history"),
            (.recentInProgress(limit: 20), "recent_in_progress"),
            (.deleteHistory(uri: "/sandbox/a.mp4"), "delete_history"),
            (.clearHistory, "clear_history"),
            (.listSavedPlaylists, "list_saved_playlists"),
            (.savedPlaylistItems(playlistId: 7), "saved_playlist_items"),
            (.createSavedPlaylist(name: "Mix"), "create_saved_playlist"),
            (.renameSavedPlaylist(playlistId: 7, name: "Mix 2"), "rename_saved_playlist"),
            (.deleteSavedPlaylist(playlistId: 7), "delete_saved_playlist"),
            (.appendCurrentToPlaylist(playlistId: 7), "append_current_to_playlist"),
            (.removeSavedPlaylistItem(playlistId: 7, position: 1), "remove_saved_playlist_item"),
            (.playSavedPlaylistTrack(playlistId: 7, position: 2), "play_saved_playlist_track"),
            (.enqueueSavedPlaylist(playlistId: 7), "enqueue_saved_playlist"),
            (.saveQueueAsPlaylist(name: "Mix", overwrite: true), "save_queue_as_playlist"),
            (.importM3u(path: "/sandbox/a.m3u", enqueue: true), "import_m3u"),
            (.exportQueueM3u(path: "/sandbox/out.m3u", playlistId: 7), "export_queue_m3u"),
            (.querySmartPlaylist(kind: "most_played"), "query_smart_playlist"),
            (.playSmartPlaylist(kind: "in_progress"), "play_smart_playlist"),
            (.enqueueSmartPlaylist(kind: "unwatched_videos"), "enqueue_smart_playlist"),
            (.sortQueue(sortBy: "title_asc"), "sort_queue"),
            (.reverseQueue, "reverse_queue"),
            (.deduplicateQueue, "deduplicate_queue"),
            (.toggleCurrentFavorite, "toggle_current_favorite"),
            (.toggleFavorite(uri: "/sandbox/a.mp4", title: "A", mediaKind: "video"), "toggle_favorite"),
            (.removeFavorite(uri: "/sandbox/a.mp4"), "remove_favorite"),
            (.listFavorites(query: "a"), "list_favorites"),
            (.playAllFavorites(query: ""), "play_all_favorites"),
        ]
        for (action, expectedAction) in cases {
            let data = try encoder.encode(action)
            let object = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
            XCTAssertEqual(object["action"] as? String, expectedAction)
            let roundTripped = try decoder.decode(BridgeAction.self, from: data)
            XCTAssertEqual(roundTripped, action, expectedAction)
        }

        // Omitted optional fields use the Rust bridge defaults.
        let defaults = try decode(BridgeAction.self, from: #"{"action":"query_library"}"#)
        XCTAssertEqual(
            defaults,
            .queryLibrary(kind: nil, query: "", sortBy: "title_asc", watched: "all", tag: nil, offset: 0, limit: 100)
        )
        XCTAssertEqual(
            try decode(BridgeAction.self, from: #"{"action":"scan_library"}"#),
            .scanLibrary(folderId: nil, refreshMetadata: false)
        )
        XCTAssertEqual(
            try decode(BridgeAction.self, from: #"{"action":"list_history"}"#),
            .listHistory(limit: 200)
        )
        XCTAssertEqual(
            try decode(BridgeAction.self, from: #"{"action":"play_saved_playlist_track","playlist_id":3}"#),
            .playSavedPlaylistTrack(playlistId: 3, position: 0)
        )
    }

    func testCapabilityGatingPrefersCanonicalParityAndFallsBackToLegacyAliases() throws {
        let parityExtra = """
        "parityCapabilities": {
            "features": ["subtitle_discovery", "subtitle_basic_styling", "library_scan", "library_resume", "history", "playlists", "favorites", "search", "themes", "locale", "shortcuts"]
          }
        """
        let full = try decode(BridgeCapabilities.self, from: capabilitiesJSON(extraFields: parityExtra))
        XCTAssertTrue(full.supportsLibraryScan)
        XCTAssertTrue(full.supportsLibraryResume)
        XCTAssertTrue(full.supportsHistory)
        XCTAssertTrue(full.supportsPlaylists)
        XCTAssertTrue(full.supportsFavorites)
        XCTAssertTrue(full.supportsSearch)
        XCTAssertTrue(full.supportsMediaLibrary)
        XCTAssertTrue(full.supportsHistoryPlaylistsFavoritesSearch)
        XCTAssertTrue(full.showsLibraryControls)
        XCTAssertTrue(full.supportsFeature(.themes))

        // Legacy JSON without parityCapabilities falls back to p2Capabilities aliases.
        let legacyP2 = """
        "p2Capabilities": {
            "media_library": true,
            "history_playlists_favorites_search": true,
            "themes_locale": true,
            "background_audio_mini_player": false,
            "media_session": false,
            "keyboard_pointer_shortcuts": true
          }
        """
        let legacy = try decode(BridgeCapabilities.self, from: capabilitiesJSON(extraFields: legacyP2))
        XCTAssertNil(legacy.parityCapabilities)
        XCTAssertTrue(legacy.supportsMediaLibrary)
        XCTAssertTrue(legacy.supportsHistoryPlaylistsFavoritesSearch)
        XCTAssertTrue(legacy.supportsPlaylists)

        // Legacy JSON with only the old flags reports content features unavailable.
        let old = try decode(BridgeCapabilities.self, from: capabilitiesJSON())
        XCTAssertFalse(old.supportsMediaLibrary)
        XCTAssertFalse(old.supportsHistory)
        XCTAssertFalse(old.supportsPlaylists)
        XCTAssertFalse(old.supportsFavorites)
        XCTAssertFalse(old.supportsSearch)

        // Canonical parityCapabilities wins over divergent legacy p2Capabilities.
        let divergent = """
        "parityCapabilities": {"features": ["themes", "locale", "shortcuts"]},
          "p2Capabilities": {
            "media_library": true,
            "history_playlists_favorites_search": true,
            "themes_locale": true,
            "background_audio_mini_player": false,
            "media_session": false,
            "keyboard_pointer_shortcuts": true
          }
        """
        let canonical = try decode(BridgeCapabilities.self, from: capabilitiesJSON(extraFields: divergent))
        XCTAssertFalse(canonical.supportsMediaLibrary)
        XCTAssertFalse(canonical.supportsHistoryPlaylistsFavoritesSearch)
        XCTAssertTrue(canonical.supportsFeature(.themes))
    }

    func testResumeRulesMatchCoreBoundaries() {
        XCTAssertNil(ResumeRules.decision(positionSecs: 4.99, durationSecs: 100.0))
        XCTAssertEqual(ResumeRules.decision(positionSecs: 5.0, durationSecs: 100.0), 5.0)
        XCTAssertEqual(ResumeRules.decision(positionSecs: 90.0, durationSecs: 100.0), 90.0)
        XCTAssertNil(ResumeRules.decision(positionSecs: 90.01, durationSecs: 100.0))
        XCTAssertNil(ResumeRules.decision(positionSecs: 100.0, durationSecs: 100.0))
        XCTAssertEqual(ResumeRules.decision(positionSecs: 10.0, durationSecs: 0.0), 10.0)
        XCTAssertNil(ResumeRules.decision(positionSecs: 15.0, durationSecs: 10.0))
        XCTAssertNil(ResumeRules.decision(positionSecs: .nan, durationSecs: 100.0))
        XCTAssertTrue(ResumeRules.isResumable(positionSecs: 30.0, durationSecs: 100.0))
        XCTAssertFalse(ResumeRules.isResumable(positionSecs: 95.0, durationSecs: 100.0))
        XCTAssertTrue(ResumeRules.isCompleted(positionSecs: 100.0, durationSecs: 100.0))
        XCTAssertFalse(ResumeRules.isCompleted(positionSecs: 99.0, durationSecs: 100.0))
    }

    func testContentHelpersAndLocalizationKeysCoverP2Features() {
        XCTAssertEqual(MediaSource.fromStoredURI("/sandbox/a.mp4"), .localPath("/sandbox/a.mp4"))
        XCTAssertEqual(MediaSource.fromStoredURI("https://example.invalid/a.m3u8"), .uri("https://example.invalid/a.m3u8"))
        XCTAssertEqual(MediaSource.fromStoredURI("not a valid://scheme"), .localPath("not a valid://scheme"))
        XCTAssertEqual(MediaSource.uri("https://example.invalid/a").storageURI, "https://example.invalid/a")
        XCTAssertEqual(MediaSource.localPath("/a/b.mp4").storageURI, "/a/b.mp4")
        XCTAssertEqual(DurationFormatter.format(0), "0:00")
        XCTAssertEqual(DurationFormatter.format(62.9), "1:02")
        XCTAssertEqual(DurationFormatter.format(3661), "1:01:01")
        XCTAssertEqual(DurationFormatter.format(-1), "0:00")
        XCTAssertEqual(LibrarySortOption.allCases.count, 5)
        XCTAssertEqual(SmartPlaylistKind.allCases.count, 4)
        XCTAssertEqual(GlobalSearchCategory.allCases.count, 5)

        let requiredKeys = [
            "PlaylistsTitle", "Delete", "Remove", "AddCurrent",
            "ImportMedia", "ImportComplete", "ImportFailed", "ScanFailed",
            "NoCurrentMedia", "UnsupportedM3u", "PlaylistImportFailed",
            "OsdPlaylistAlreadyExists", "OsdPlaylistRenameFailed",
            "OsdPlaylistNameUnavailable", "OsdInvalidPlaylistName",
            "LibrarySortAscending", "LibrarySortDescending",
            "P2LibraryScan", "P2LibraryScanHint", "P2ResumePrompt", "P2ResumeAction", "P2StartOver",
            "P2ClearHistory", "P2ClearHistoryConfirm", "P2RemoveFromHistory", "History",
            "P2SearchPlaylistsPlaceholder", "Playlist", "PlaylistSaveTitle",
            "Favorites", "FavoritesEmpty", "SearchFavoritesPlaceholder",
            "Search", "GlobalSearchTitle",
            "OsdLibraryScanComplete", "OsdPlaylistSaved", "OsdFavoriteAdded", "OsdQueueReversed",
            "OsdQueueSortTitleDesc", "OsdPlaylistImportedMany",
            "LibraryWatchedAll", "LibraryWatched", "LibraryUnwatched", "AllTags",
            "LibrarySortName", "LibrarySortRecent", "LibrarySortDuration",
            "SmartPlaylistRecentlyAdded", "SmartPlaylistMostPlayed",
            "SmartPlaylistUnwatchedVideos", "SmartPlaylistInProgress",
            "GlobalSearchQueue", "GlobalSearchLibrary", "GlobalSearchFavorites",
            "GlobalSearchHistory", "GlobalSearchSaved",
            "MiniPlayerEntered", "P2BackgroundAudio", "P2BackgroundAudioHint",
            "P2PictureInPicture", "P2MiniPlayerHint", "P2MediaSession",
            "P2MediaSessionHint", "P2SystemIntegration", "P2SystemIntegrationHint",
        ]
        for key in requiredKeys {
            let entry = L10n.catalog[key]
            XCTAssertNotNil(entry, "missing localization key \(key)")
            XCTAssertFalse(entry?.en.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true, key)
            XCTAssertFalse(entry?.zhCn.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true, key)
            XCTAssertTrue(L10n.hasKey(key), key)
        }
        XCTAssertEqual(L10n.format("OsdLibraryScanComplete", locale: .en, ["12"]), "Library scan complete: 12 items")
        XCTAssertEqual(L10n.format("OsdLibraryScanComplete", locale: .zhCn, ["12"]), "媒体库扫描完成：12 个项目")
        XCTAssertEqual(L10n.format("IOSDeletePlaylistMessage", locale: .en, ["Mix"]), "Delete Mix? This cannot be undone.")
        XCTAssertEqual(L10n.catalog.count, 411)
        XCTAssertFalse(L10n.hasKey("IOSDelete"))
        XCTAssertFalse(L10n.hasKey("IOSAddCurrentToPlaylist"))
        XCTAssertFalse(L10n.hasKey("IOSPlaylistsTitle"))
        XCTAssertTrue(L10n.hasKey("Delete"))
        XCTAssertTrue(L10n.hasKey("AddCurrent"))
        XCTAssertTrue(L10n.hasKey("Remove"))
        XCTAssertTrue(L10n.hasKey("PlaylistsTitle"))
        XCTAssertEqual(AppKeyAliases.playlistsTitle, "PlaylistsTitle")
        XCTAssertEqual(AppKeyAliases.sortAscending, "LibrarySortAscending")
        XCTAssertEqual(AppKeyAliases.sortDescending, "LibrarySortDescending")
        XCTAssertEqual(LibrarySortOption.titleAsc.sortDirectionKey, "LibrarySortAscending")
        XCTAssertEqual(LibrarySortOption.durationDesc.sortDirectionKey, "LibrarySortDescending")
    }

    func testFilteredFavoritesDoNotHideLibraryMembershipOrHeartState() {
        let entries = [
            FavoriteEntry(uri: "/sandbox/a.mp4", title: "Alpha", mediaKind: "video", addedAt: 2),
            FavoriteEntry(uri: "/sandbox/b.mp3", title: "Beta", mediaKind: "audio", addedAt: 1),
        ]
        var membership = FavoriteMembership()
        membership.replace(entries: entries)
        let filtered = FavoritesFilter.filtered(entries, query: "alpha")
        XCTAssertEqual(filtered.map(\.uri), ["/sandbox/a.mp4"])
        // Filtering the Favorites screen must not drop the unfiltered membership.
        XCTAssertTrue(membership.contains("/sandbox/a.mp4"))
        XCTAssertTrue(membership.contains("/sandbox/b.mp3"))
        let libraryItem = LibraryMediaItem(
            id: 1,
            uri: "/sandbox/b.mp3",
            title: "Beta",
            mediaKind: "audio",
            favorite: true
        )
        XCTAssertTrue(libraryItem.favorite)
        XCTAssertTrue(membership.contains(libraryItem.uri))
        membership.set("/sandbox/b.mp3", favorite: false)
        XCTAssertFalse(membership.contains("/sandbox/b.mp3"))
        XCTAssertTrue(membership.contains("/sandbox/a.mp4"))

        let search = GlobalSearchHit(
            kind: "favorite",
            title: "Beta",
            uri: "/sandbox/b.mp3",
            subtitle: "Audio",
            mediaKind: "audio"
        )
        XCTAssertEqual(search.localizedSubtitle(locale: .en), "Audio")
        XCTAssertEqual(search.localizedSubtitle(locale: .zhCn), "音频")
        let playlistOne = GlobalSearchHit(
            kind: "saved_playlist",
            title: "Mix",
            uri: "",
            subtitle: "1 items",
            playlistId: 4,
            playlistItemCount: 1
        )
        XCTAssertEqual(playlistOne.localizedSubtitle(locale: .en), "1 item")
        XCTAssertEqual(playlistOne.localizedSubtitle(locale: .zhCn), "1 个项目")
        let historyHit = GlobalSearchHit(
            kind: "history",
            title: "A",
            uri: "/sandbox/a.mp4",
            subtitle: "0:30 / 1:40",
            mediaKind: "video"
        )
        XCTAssertEqual(historyHit.localizedSubtitle(locale: .zhCn), "0:30 / 1:40")
    }

    func testLibrarySortLabelsIncludeDirectionAndDiffer() {
        XCTAssertEqual(LibrarySortOption.titleAsc.localizedLabel(locale: .en), "Name · Ascending")
        XCTAssertEqual(LibrarySortOption.titleDesc.localizedLabel(locale: .en), "Name · Descending")
        XCTAssertEqual(LibrarySortOption.durationDesc.localizedLabel(locale: .en), "Duration · Descending")
        XCTAssertEqual(LibrarySortOption.durationAsc.localizedLabel(locale: .zhCn), "时长 · 升序")
        XCTAssertEqual(LibrarySortOption.recentlyAdded.localizedLabel(locale: .en), "Recent")
        let labels = Set(LibrarySortOption.allCases.map { $0.localizedLabel(locale: .en) })
        XCTAssertEqual(labels.count, LibrarySortOption.allCases.count)
    }

    func testMetadataProbeSanitizerRejectsNonFiniteValuesButKeepsValidDimensions() {
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDuration(.nan))
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDuration(.infinity))
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDuration(-1.0))
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDuration(0.0))
        XCTAssertEqual(MetadataProbeSanitizer.sanitizeDuration(120.5), 120.5)
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDimension(.nan))
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDimension(.infinity))
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDimension(-10.0))
        XCTAssertNil(MetadataProbeSanitizer.sanitizeDimension(0.0))
        XCTAssertEqual(MetadataProbeSanitizer.sanitizeDimension(1920.0), 1920)
        XCTAssertEqual(MetadataProbeSanitizer.sanitizeDimension(719.6), 720)

        let invalidDurationWithDimensions = MetadataProbeSanitizer.result(
            durationSecs: .nan,
            width: 1280.0,
            height: 720.0
        )
        XCTAssertNil(invalidDurationWithDimensions.durationSecs)
        XCTAssertEqual(invalidDurationWithDimensions.width, 1280)
        XCTAssertEqual(invalidDurationWithDimensions.height, 720)
        XCTAssertFalse(invalidDurationWithDimensions.isEmpty)

        let allInvalid = MetadataProbeSanitizer.result(
            durationSecs: .infinity,
            width: .nan,
            height: -5.0
        )
        XCTAssertTrue(allInvalid.isEmpty)
        XCTAssertEqual(
            MetadataProbeSanitizer.result(durationSecs: 42.0, width: 640.0, height: 360.0),
            VideoProbeResult(durationSecs: 42.0, width: 640, height: 360)
        )
    }

    func testConflictNoticeKeysAreLocalizedInBothLocales() {
        XCTAssertEqual(
            L10n.format("OsdPlaylistAlreadyExists", locale: .en, ["Mix"]),
            "Playlist already exists: Mix"
        )
        XCTAssertEqual(
            L10n.format("OsdPlaylistAlreadyExists", locale: .zhCn, ["Mix"]),
            "播放列表已存在：Mix"
        )
        XCTAssertEqual(
            L10n.format("OsdPlaylistRenameFailed", locale: .en, ["boom"]),
            "Failed to rename playlist: boom"
        )
        XCTAssertEqual(
            L10n.format("OsdInvalidPlaylistName", locale: .zhCn, []),
            "无效的播放列表名称"
        )
        XCTAssertEqual(L10n.string("UnsupportedM3u", locale: .en), "Choose an .m3u or .m3u8 playlist")
        XCTAssertEqual(L10n.string("UnsupportedM3u", locale: .zhCn), "请选择 .m3u 或 .m3u8 播放列表")
    }

}
