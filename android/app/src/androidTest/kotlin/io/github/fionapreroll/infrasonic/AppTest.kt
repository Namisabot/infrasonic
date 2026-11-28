// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic

import android.Manifest
import android.graphics.Bitmap
import android.os.Build
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.printToLog
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.MainActivity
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

        // The visualizer renders the starter presets into its Surface (Rust, wgpu on the emulator's GPU).
        compose.onNodeWithContentDescription("Visualizer").tap()
        compose.waitUntil(20_000) { Graph.core.visualizerPreset() != null || Graph.core.visualizerError() != null }
        assertNull("visualizer error", Graph.core.visualizerError())
        Thread.sleep(2000) // a few frames
        screenshot("4b-visualizer")
        compose.activityRule.scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
        compose.waitUntilAtLeastOneExists(hasText("Now playing"), 10_000)

        compose.activityRule.scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
        compose.onAllNodesWithText("More")[0].performClick()
        compose.onNodeWithText("Settings").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Theme"), 10_000)
        screenshot("5-settings")
    }
}
