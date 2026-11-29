// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic

import android.Manifest
import android.graphics.Bitmap
import android.os.Build
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.printToLog
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.AnnotatedString
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import androidx.test.uiautomator.UiDevice
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.core.presetName
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.MainActivity
import io.github.fionapreroll.infrasonic.visualizer.FAVORITES
import io.github.fionapreroll.infrasonic.visualizer.Presets
import org.junit.Assert.assertNull
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestRule
import org.junit.rules.TestWatcher
import org.junit.runner.Description
import org.junit.runner.RunWith
import org.junit.runners.model.Statement
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * The app from the first start to playing an album, against a server on the host
 * (`-Pandroid.testInstrumentationRunnerArguments.server=http://10.0.2.2:4533`).
 * Saves screenshots of the main screens.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class AppTest {
    /** The notification permission dialog would cover the app (and take the window focus). */
    @get:Rule(order = 0)
    val notifications = TestRule { base, _ ->
        object : Statement() {
            override fun evaluate() {
                if (Build.VERSION.SDK_INT >= 33) {
                    val inst = InstrumentationRegistry.getInstrumentation()
                    inst.uiAutomation.grantRuntimePermission(inst.targetContext.packageName, Manifest.permission.POST_NOTIFICATIONS)
                }
                base.evaluate()
            }
        }
    }

    // v2: coroutines resume through a queue. With v1's unconfined dispatcher, a coroutine
    // waiting for the Rust core resumed on the core's thread and ran UI code there (and crashed).
    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    /** What the screen showed when a step failed. */
    @get:Rule(order = 2)
    val onFailure = object : TestWatcher() {
        override fun failed(e: Throwable?, description: Description?) {
            runCatching { screenshot("failed") }
            runCatching { compose.onAllNodes(isRoot()).printToLog("infrasonic", maxDepth = Int.MAX_VALUE) }
        }
    }

    private val server: String? = InstrumentationRegistry.getArguments().getString("server")

    /** A text field by its label ("Password" is also the name of an authentication method). */
    private fun field(label: String) = compose.onNode(hasText(label) and hasSetTextAction())

    /** Click without a touch: the keyboard may cover buttons below text fields. */
    private fun SemanticsNodeInteraction.tap() = performSemanticsAction(SemanticsActions.OnClick)

    /** Sets the text of a text field without focusing it (performTextReplacement focuses it, and the keyboard opens). */
    private fun SemanticsNodeInteraction.typeUnfocused(text: String) = performSemanticsAction(SemanticsActions.SetText) { it(AnnotatedString(text)) }

    private fun hasClickLabel(label: String) = SemanticsMatcher("click label $label") {
        it.config.getOrNull(SemanticsActions.OnClick)?.label == label
    }

    private fun back() = compose.activityRule.scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }

    private fun screenshot(name: String) {
        runCatching { compose.waitForIdle() }
        val bmp = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return
        TestStorage().openOutputFile("screenshots/$name.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test
    fun setUpServerAndPlayAnAlbum() {
        assumeTrue("no server given", server != null)
        if (Graph.servers.profiles.value.isEmpty()) {
            compose.waitUntilAtLeastOneExists(hasText("Server address"), 10_000)
            field("Server address").performTextReplacement(server!!)
            field("Name (optional)").performTextReplacement("Test server")
            field("User name").performTextReplacement("admin")
            field("Password").performTextReplacement("admin")
            compose.onNodeWithText("Test").tap()
            compose.waitUntilAtLeastOneExists(hasText("Works:", substring = true), 20_000)
            screenshot("1-server")
            compose.onNodeWithText("Save").tap()
        }

        // The start page shows rows of albums; the list of new ones has them all.
        compose.waitUntilAtLeastOneExists(hasText("Newest") and hasClickAction(), 30_000)
        compose.onNode(hasText("Newest") and hasClickAction()).tap()
        compose.waitUntilAtLeastOneExists(hasText("Sine Studies"), 30_000)
        Thread.sleep(1500) // covers
        screenshot("2-albums")
        compose.onAllNodesWithText("Sine Studies")[0].performClick()
        compose.waitUntilAtLeastOneExists(hasText("Low A"), 20_000)
        // The album lasts 12 s and may be over before the UI is idle for the next check, so a
        // thread of its own watches for a second of playback.
        val played = AtomicBoolean(false)
        val watcher = thread(name = "played") {
            while (!played.get()) {
                val s = Graph.player.state.value
                if (s?.state == PlayState.PLAYING && Graph.player.positionNow() > 1.0) played.set(true)
                try {
                    Thread.sleep(50)
                } catch (e: InterruptedException) {
                    break
                }
            }
        }
        compose.onAllNodesWithText("Play")[0].performClick()
        try {
            compose.waitUntil(30_000) { played.get() }
        } finally {
            watcher.interrupt()
        }
        screenshot("3-album")
        compose.onNodeWithTag("miniplayer").performClick()
        compose.waitUntilAtLeastOneExists(hasText("Now playing"), 10_000)
        screenshot("4-now-playing")
        compose.onAllNodesWithText("Now playing")[0].assertExists()

        // The visualizer renders the starter presets into its Surface (Rust, wgpu on the emulator's GPU), in the
        // cover, large and full screen; Back leaves full screen.
        compose.onNodeWithContentDescription("Visualizer").tap()
        compose.waitUntil(60_000) { Graph.core.visualizerPreset() != null || Graph.core.visualizerError() != null }
        assertNull("visualizer error", Graph.core.visualizerError())
        screenshot("4b-visualizer")
        // A long press holds the preset, with a lock in the visualizer bar; another one lets it go.
        compose.onNodeWithTag("visualizer").performTouchInput { longClick() }
        compose.waitUntil(10_000) { Graph.core.visualizerHeld() }
        compose.waitUntilAtLeastOneExists(hasContentDescription("Preset held"), 10_000)
        // While it is held: a double tap makes it a favourite; its name opens the preset sheet, which picks the list
        // that plays; ⊘ skips it (which lets it go), and Undo brings it back.
        val shown = Graph.core.visualizerPreset()!!
        compose.onNodeWithTag("visualizer").performTouchInput { doubleClick() }
        compose.waitUntil(10_000) { shown in Graph.presetLibrary.state.value.favorites }
        compose.onNode(hasClickLabel("Show presets")).tap()
        compose.waitUntilAtLeastOneExists(hasText("Plays from"), 10_000)
        screenshot("4e-preset-sheet")
        // "For this song" gives the preset on screen to the song that plays, and takes it back.
        val song = Graph.player.state.value!!.current!!.song.id
        compose.onNodeWithText("For this song").tap()
        compose.waitUntil(10_000) { Graph.presetLibrary.state.value.songs[song] == shown && Graph.core.visualizerHeld() }
        compose.onNodeWithText("For this song").tap()
        compose.waitUntil(10_000) { song !in Graph.presetLibrary.state.value.songs }
        compose.onNodeWithText("Favorites").tap()
        compose.waitUntil(10_000) { Graph.presetLibrary.state.value.playing == FAVORITES }
        compose.onNodeWithText("All").tap()
        // A search finds presets in all lists, the oscilloscope and the waterfall by their names; its field goes to
        // the top, the results below it, also below the long options of the oscilloscope or the waterfall.
        compose.onNodeWithTag("preset-sheet").performScrollToNode(hasSetTextAction())
        // without the keyboard, which would take the Back below
        compose.onNode(hasSetTextAction()).typeUnfocused("Oscilloscope")
        compose.waitUntilAtLeastOneExists(hasText("Oscilloscope") and hasClickAction() and !hasSetTextAction(), 10_000)
        compose.waitUntilDoesNotExist(hasText("Spectrum waterfall") and hasClickAction(), 10_000)
        compose.onNode(hasSetTextAction()).typeUnfocused("")
        UiDevice.getInstance(InstrumentationRegistry.getInstrumentation()).pressBack()
        compose.waitUntilDoesNotExist(hasText("Plays from"), 10_000)
        compose.onNodeWithContentDescription("Skip").tap()
        // Undo shows for a few seconds only.
        compose.waitUntilAtLeastOneExists(hasText("Undo"), 3_000)
        compose.waitUntil(3_000) { shown in Graph.presetLibrary.state.value.skipped && !Graph.core.visualizerHeld() }
        compose.onNodeWithText("Undo").tap()
        compose.waitUntil(10_000) { shown !in Graph.presetLibrary.state.value.skipped && Graph.core.visualizerPreset() == shown }
        compose.onNodeWithContentDescription("Larger").tap()
        screenshot("4c-visualizer-large")
        compose.onNodeWithContentDescription("Larger").tap()
        compose.waitUntilDoesNotExist(hasText("Now playing"), 10_000)
        screenshot("4d-visualizer-full")
        // Back leaves full screen, to the large visualizer
        back()
        compose.waitUntilAtLeastOneExists(hasText("Now playing"), 10_000)
        compose.onNodeWithContentDescription("Visualizer").tap()
        compose.waitUntilAtLeastOneExists(hasText("Now playing"), 10_000)

        back()
        compose.onAllNodesWithText("More")[0].performClick()
        compose.onNodeWithText("Settings").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Theme"), 10_000)
        screenshot("5-settings")
        // Settings › Visualizer, with the live preview at the top.
        compose.onNodeWithText("Visualizer").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasTestTag("visualizer-preview"), 10_000)
        compose.waitUntil(30_000) { Graph.core.visualizerPreset() != null }
        screenshot("6-visualizer-settings")
        // The preset browser: a preset found by its name goes into a new list of one's own by a long press, and the
        // list opens to be edited.
        compose.onNodeWithText("Manage presets and lists").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Presets and lists"), 10_000)
        val preset = Presets.ids.value.first { !it.startsWith("builtin:") }
        compose.onNode(hasSetTextAction()).performTextReplacement(presetName(preset))
        val row = hasText(presetName(preset)) and hasClickAction() and !hasSetTextAction()
        compose.waitUntilAtLeastOneExists(row, 10_000)
        screenshot("7-preset-browser")
        // TalkBack's long press: the emulator's small screen leaves the list little room beside the keyboard
        compose.onAllNodes(row).onFirst().performSemanticsAction(SemanticsActions.OnLongClick)
        compose.waitUntilAtLeastOneExists(hasText("1 selected"), 10_000)
        compose.onNodeWithContentDescription("Add to list").tap()
        field("New list").performTextReplacement("Evening")
        compose.onNodeWithText("Create").tap()
        compose.waitUntil(10_000) { Graph.presetLibrary.state.value.lists.any { it.name == "Evening" && it.presets == listOf(preset) } }
        compose.onNodeWithText("Lists").tap()
        compose.onNode(hasScrollToNodeAction()).performScrollToNode(hasText("Evening"))
        compose.onNodeWithText("Evening").tap()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Drag to move"), 10_000)
        screenshot("7b-preset-list")
    }
}
