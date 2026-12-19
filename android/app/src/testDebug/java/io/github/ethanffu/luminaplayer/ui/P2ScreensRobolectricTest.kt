package io.github.ethanffu.luminaplayer.ui

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.ethanffu.luminaplayer.R
import io.github.ethanffu.luminaplayer.content.LibraryFolderRecord
import io.github.ethanffu.luminaplayer.content.LibraryItemRecord
import io.github.ethanffu.luminaplayer.content.LibraryMediaKind
import io.github.ethanffu.luminaplayer.content.LibrarySourceKind
import io.github.ethanffu.luminaplayer.content.P2ContentState
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class P2ScreensRobolectricTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun emptyLibraryShowsAddFolderEmptyState() {
        composeRule.setContent {
            LuminaPlayerTheme(ThemeMode.DARK, AccentPalette.SKY, LuminaLocale.EN) {
                P2LibraryScreen(uiState = PlayerUiState(), actions = P2Actions())
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("No library folders yet").assertExists()
        composeRule.onNodeWithText("+ Add Folder").assertExists()
    }

    @Test
    fun libraryGridShowsResumeProgressAndOpensItem() {
        var openedUri: String? = null
        val content = P2ContentState(
            folders = listOf(
                LibraryFolderRecord(
                    id = "f1",
                    uri = "content://provider/tree/root",
                    name = "Movies",
                    sourceKind = LibrarySourceKind.SAF_TREE,
                    addedUnixMs = 1,
                )
            ),
            library = listOf(
                LibraryItemRecord(
                    id = "content://provider/doc/movie.mp4",
                    title = "Movie",
                    uri = "content://provider/doc/movie.mp4",
                    kind = LibraryMediaKind.MOVIE,
                    durationMs = 120_000,
                    positionMs = 30_000,
                    favorite = false,
                    folderIds = listOf("f1"),
                )
            ),
        )
        composeRule.setContent {
            LuminaPlayerTheme(ThemeMode.DARK, AccentPalette.SKY, LuminaLocale.EN) {
                P2LibraryScreen(
                    uiState = PlayerUiState(content = content, locale = LuminaLocale.EN),
                    actions = P2Actions(onOpenUri = { openedUri = it }),
                )
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Movie").assertExists()
        composeRule.onNodeWithText("Resume 25%").assertExists()
        composeRule.onNodeWithText("Play Now").assertHasClickAction()
        composeRule.onNodeWithText("Play Now").performSemanticsAction(SemanticsActions.OnClick)
        composeRule.waitForIdle()
        composeRule.runOnIdle {
            assertEquals("content://provider/doc/movie.mp4", openedUri)
        }
    }

    @Test
    fun p1ResourceStringsFollowInAppLocaleImmediately() {
        var locale by mutableStateOf(LuminaLocale.EN)
        composeRule.setContent {
            LuminaPlayerTheme(ThemeMode.DARK, AccentPalette.SKY, locale) {
                Text(luminaResourceString(R.string.action_play))
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Play").assertExists()
        composeRule.runOnIdle { locale = LuminaLocale.ZH_CN }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("播放").assertExists()
    }

    @Test
    fun libraryFolderShowsLocalizedSourceKindInsteadOfWireToken() {
        val content = P2ContentState(
            folders = listOf(
                LibraryFolderRecord(
                    id = "f1",
                    uri = "content://provider/tree/root",
                    name = "Movies",
                    sourceKind = LibrarySourceKind.SAF_TREE,
                    addedUnixMs = 1,
                )
            ),
        )
        composeRule.setContent {
            LuminaPlayerTheme(ThemeMode.DARK, AccentPalette.SKY, LuminaLocale.ZH_CN) {
                P2LibraryScreen(
                    uiState = PlayerUiState(content = content, locale = LuminaLocale.ZH_CN),
                    actions = P2Actions(),
                )
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("SAF 文档树 · content://provider/tree/root").assertExists()
        composeRule.onNodeWithText("saf_tree · content://provider/tree/root").assertDoesNotExist()
    }

    @Test
    fun globalSearchScreenRendersLocalizedCategoriesAndEmptyResults() {
        val state = PlayerUiState(globalSearchQuery = "zzz", locale = LuminaLocale.ZH_CN)
        composeRule.setContent {
            LuminaPlayerTheme(ThemeMode.DARK, AccentPalette.SKY, LuminaLocale.ZH_CN) {
                P2SearchScreen(uiState = state, actions = P2Actions())
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("没有匹配结果").assertExists()
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class P2PlaylistConfirmationRobolectricTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun playlistReplaceAndDeleteWaitForConfirmation() {
        var replaced: String? = null
        var deleted: String? = null
        val playlist = io.github.ethanffu.luminaplayer.content.Playlist(
            id = "playlist-1",
            name = "Road List",
            entries = emptyList(),
            createdUnixMs = 1,
            updatedUnixMs = 2,
        )
        val state = PlayerUiState(
            content = P2ContentState(playlists = listOf(playlist)),
            locale = LuminaLocale.EN,
        )
        composeRule.setContent {
            LuminaPlayerTheme(ThemeMode.DARK, AccentPalette.SKY, LuminaLocale.EN) {
                P2PlaylistsScreen(
                    uiState = state,
                    actions = P2Actions(
                        onReplacePlaylistWithQueue = { replaced = it },
                        onDeletePlaylist = { deleted = it },
                    ),
                )
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Replace Playlist").assertHasClickAction()
        composeRule.onNodeWithText("Replace Playlist").performSemanticsAction(SemanticsActions.OnClick)
        composeRule.waitForIdle()
        composeRule.runOnIdle {
            org.junit.Assert.assertNull(replaced)
        }
        composeRule.onNodeWithText("A playlist with this name already exists. Saving will replace its items.").assertExists()
        composeRule.onNodeWithText("Save Playlist").performSemanticsAction(SemanticsActions.OnClick)
        composeRule.waitForIdle()
        composeRule.runOnIdle {
            org.junit.Assert.assertEquals("playlist-1", replaced)
        }

        composeRule.onNodeWithText("Remove").assertHasClickAction()
        composeRule.onNodeWithText("Remove").performSemanticsAction(SemanticsActions.OnClick)
        composeRule.waitForIdle()
        composeRule.runOnIdle {
            org.junit.Assert.assertNull(deleted)
        }
        composeRule.onNodeWithText("Clear").performSemanticsAction(SemanticsActions.OnClick)
        composeRule.waitForIdle()
        composeRule.runOnIdle {
            org.junit.Assert.assertEquals("playlist-1", deleted)
        }
    }
}
