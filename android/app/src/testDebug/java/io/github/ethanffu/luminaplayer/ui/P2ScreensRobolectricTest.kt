package io.github.ethanffu.luminaplayer.ui

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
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
