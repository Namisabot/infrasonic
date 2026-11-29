// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.app.Activity
import android.content.Context
import android.provider.Settings
import android.view.SurfaceView
import android.view.Window
import android.view.WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Block
import androidx.compose.material.icons.filled.EnergySavingsLeaf
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.FullscreenExit
import androidx.compose.material.icons.filled.LightMode
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarBorder
import androidx.compose.material.icons.filled.Tv
import androidx.compose.material.icons.outlined.EnergySavingsLeaf
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.toRect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PresetLibrary
import io.github.fionapreroll.infrasonic.core.VisualizerSettings
import io.github.fionapreroll.infrasonic.core.presetName
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.VisualizerSize
import io.github.fionapreroll.infrasonic.ui.swipeStep
import io.github.fionapreroll.infrasonic.visualizer.BundleState
import io.github.fionapreroll.infrasonic.visualizer.OSCILLOSCOPE
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.visualizer.Rendering
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme
import io.github.fionapreroll.infrasonic.visualizer.SongPresets
import io.github.fionapreroll.infrasonic.visualizer.VisualizerSurface
import io.github.fionapreroll.infrasonic.visualizer.WATERFALL
import io.github.fionapreroll.infrasonic.visualizer.rendering
import io.github.fionapreroll.infrasonic.visualizer.sceneSettings
import io.github.fionapreroll.infrasonic.visualizer.screenBrightness
import io.github.fionapreroll.infrasonic.visualizer.visualizerDelay
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sqrt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** Whether the controls over the visualizer show fully: after a touch, for the UI timeout. */
@Stable
class Awake {
    var on by mutableStateOf(true)
        private set
    private var touches by mutableIntStateOf(0)

    fun wake() {
        on = true
        touches++
    }

    fun rest() {
        on = false
    }

    /** A tap on the picture shows the controls, or hides them. */
    fun toggle() {
        if (on) on = false else wake()
    }

    @Composable
    fun Timeout(seconds: Int) {
        LaunchedEffect(on, touches, seconds) {
            if (on) {
                delay(seconds * 1000L)
                on = false
            }
        }
    }
}

@Composable
fun rememberAwake(): Awake {
    val awake = remember { Awake() }
    val seconds by Graph.prefs.visualizerTimeout.flow.collectAsState()
    awake.Timeout(seconds)
    return awake
}

/** Keeps [awake] while touched, without taking the touch from what is under it. */
fun Modifier.wakes(awake: Awake): Modifier = pointerInput(awake) {
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        awake.wake()
    }
}

/** [content], which takes no touch while [blocked]: a tap there only wakes [awake] (the first touch on invisible controls). */
@Composable
fun Guarded(blocked: Boolean, awake: Awake, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Box(modifier.wakes(awake)) {
        content()
        if (blocked) Box(Modifier.matchParentSize().pointerInput(Unit) { awaitEachGesture { awaitFirstDown() } })
    }
}

/**
 * The id of the preset on screen, why the visualizer cannot run if it cannot, whether the preset is held, and the
 * frames it renders a second.
 */
data class VisualizerStatus(val preset: String? = null, val error: String? = null, val held: Boolean = false, val fps: Float = 0f)

/** What the visualizer shows, with its settings applied (the delay of the output that plays). */
@Composable
fun rememberVisualizer(): VisualizerStatus {
    val context = LocalContext.current
    val prefs = Graph.prefs
    val seconds by prefs.visualizerSeconds.flow.collectAsState()
    val blend by prefs.visualizerBlend.flow.collectAsState()
    val fps = rememberRendering().fps
    val delays by prefs.visualizerDelays.flow.collectAsState()
    val eq by Graph.equalizer.state.collectAsState()
    val delayMs = visualizerDelay(delays, eq.device)
    // The scenes' settings, with the colours of the cover that plays if a scheme takes them.
    val schemes = listOf(prefs.visualizerScopeScheme, prefs.visualizerFallScheme).map { it.flow.collectAsState().value }
    val scene = schemes + listOf(prefs.visualizerScopeView, prefs.visualizerAfterglow, prefs.visualizerFallSeconds, prefs.visualizerGrid, prefs.visualizerBold)
        .map { it.flow.collectAsState().value }
    val cover = rememberCoverColours(SceneScheme.Cover.ordinal in schemes)
    var status by remember { mutableStateOf(VisualizerStatus()) }
    LaunchedEffect(Unit) { Presets.prepare(context.applicationContext) }
    LaunchedEffect(seconds, blend, fps, delayMs, scene, cover) {
        VisualizerSurface.fps = fps
        val (oscilloscope, waterfall) = sceneSettings(prefs, cover)
        withContext(Dispatchers.IO) {
            Graph.core.visualizerSetSettings(
                VisualizerSettings(fps.toUInt(), seconds.toFloat(), blend / 10f, delayMs.toUInt(), oscilloscope, waterfall),
            )
        }
    }
    // What plays: the list of the preset library.
    val library by Graph.presetLibrary.state.collectAsState()
    val ids by Presets.ids.collectAsState()
    val scenesInAll by prefs.visualizerScenesInAll.flow.collectAsState()
    LaunchedEffect(library, ids, scenesInAll) {
        withContext(Dispatchers.IO) { Graph.core.visualizerPlayLibrary(scenesInAll) }
    }
    LaunchedEffect(Unit) {
        while (true) {
            val core = Graph.core
            status = VisualizerStatus(core.visualizerPreset(), core.visualizerError(), core.visualizerHeld(), core.visualizerFps())
            delay(500)
        }
    }
    return status
}

/** How the visualizer renders, as the settings say: the frame rate and HD chosen, or energy saving. */
@Composable
fun rememberRendering(): Rendering {
    val prefs = Graph.prefs
    val fps by prefs.visualizerFps.flow.collectAsState()
    val hd by prefs.visualizerHd.flow.collectAsState()
    val saver by prefs.visualizerSaver.flow.collectAsState()
    return rendering(fps, hd, saver)
}

/**
 * What the visualizer does when a song starts while it shows ([active]): the song's own preset, held while it plays,
 * or a new one if the settings say so. When it comes up, the song that plays gets its own preset.
 */
@Composable
fun FollowSongs(active: Boolean) {
    val item = Graph.player.state.collectAsState().value?.current
    val newOnSong by Graph.prefs.visualizerNewOnSong.flow.collectAsState()
    val presets = Presets.ids.collectAsState().value.size
    var last by remember { mutableStateOf<ULong?>(null) }
    LaunchedEffect(item?.uid, active, presets) {
        val changed = last != null && last != item?.uid
        last = item?.uid
        if (active) SongPresets.playing(item?.song?.id, next = changed && newOnSong)
    }
}

/** Keeps the screen on while shown, if the setting says so. */
@Composable
fun KeepScreenOn() {
    val view = LocalView.current
    val on by Graph.prefs.visualizerKeepOn.flow.collectAsState()
    DisposableEffect(on) {
        view.keepScreenOn = on
        onDispose { view.keepScreenOn = false }
    }
}

/** Hides the status and navigation bars while shown ([hide]); a swipe from the edge brings them back for a moment. */
@Composable
fun HideSystemBars(hide: Boolean) {
    val view = LocalView.current
    DisposableEffect(hide) {
        val window = (view.context as? Activity)?.window
        val insets = window?.let { WindowCompat.getInsetsController(it, view) }
        if (hide) {
            insets?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            insets?.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { if (hide) insets?.show(WindowInsetsCompat.Type.systemBars()) }
    }
}

/** Light status bar icons while shown ([dark]), over the picture. */
@Composable
fun LightStatusIcons(dark: Boolean) {
    val view = LocalView.current
    DisposableEffect(dark) {
        val window = (view.context as? Activity)?.window
        val insets = window?.let { WindowCompat.getInsetsController(it, view) }
        val was = insets?.isAppearanceLightStatusBars
        if (dark) insets?.isAppearanceLightStatusBars = false
        onDispose { if (dark && was != null) insets.isAppearanceLightStatusBars = was }
    }
}

/**
 * The Surface the visualizer renders into, as large as [rememberRendering] says; while the visualizer shows on a
 * second screen, where it went instead.
 */
@Composable
fun VisualizerSurfaceView(modifier: Modifier = Modifier) {
    val side = rememberRendering().side
    val current by rememberUpdatedState(side)
    val screen by onSecondScreen.collectAsState()
    screen?.let {
        OnSecondScreen(it, modifier)
        return
    }
    AndroidView(
        factory = { ctx -> visualizerSurface(ctx) { current } },
        update = { fit(it, it.width, it.height, side) },
        modifier = modifier,
    )
}

/** A view for the visualizer's picture, at most [side] pixels on its longest side (null: as large as the view). */
fun visualizerSurface(context: Context, side: () -> Int?) = SurfaceView(context).apply {
    holder.addCallback(VisualizerSurface)
    addOnLayoutChangeListener { v, l, t, r, b, _, _, _, _ -> fit(v as SurfaceView, r - l, b - t, side()) }
}

/** In place of the picture: the name of the [screen] that shows it. */
@Composable
private fun OnSecondScreen(screen: String, modifier: Modifier) {
    Column(
        modifier.background(Color.Black).padding(8.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(Icons.Default.Tv, null, Modifier.size(40.dp), tint = Color.White.copy(alpha = 0.7f))
        Text(
            stringResource(R.string.visualizer_shown_on, screen),
            Modifier.padding(top = 8.dp),
            color = Color.White.copy(alpha = 0.7f),
            style = MaterialTheme.typography.bodySmall,
            textAlign = TextAlign.Center,
        )
    }
}

private fun fit(view: SurfaceView, w: Int, h: Int, side: Int?) {
    val scale = (side ?: Int.MAX_VALUE).toFloat() / max(w, h).coerceAtLeast(1)
    if (scale >= 1f) {
        view.holder.setSizeFromLayout()
    } else {
        view.holder.setFixedSize((w * scale).roundToInt().coerceAtLeast(1), (h * scale).roundToInt().coerceAtLeast(1))
    }
}

/**
 * The gestures on the picture: a tap ([onTap]), a double tap ([onDoubleTap]), a long press ([onLongPress]), a swipe to
 * the left or right (+1 next, −1 previous, [onSwipe]), two fingers apart or together (+1 bigger, −1 smaller,
 * [onPinch]), and if there is [onSlide], sliding up and down at the right edge (by how much of the height, up more).
 */
fun Modifier.visualizerGestures(
    onTap: () -> Unit,
    onDoubleTap: () -> Unit,
    onLongPress: () -> Unit,
    onSwipe: (Int) -> Unit,
    onPinch: (Int) -> Unit,
    onSlide: ((Float) -> Unit)? = null,
): Modifier = pointerInput(onSlide != null) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        val velocity = VelocityTracker().apply { addPosition(down.uptimeMillis, down.position) }
        val edge = onSlide != null && down.position.x > size.width * (1 - EDGE)
        var sliding = false
        var dx = 0f
        var dy = 0f
        var travelled = 0f
        var spread = 0f
        var pinch = 0
        var fingers = 1
        var now = down.uptimeMillis
        var long = false
        while (true) {
            val still = !long && fingers == 1 && travelled <= viewConfiguration.touchSlop
            val wait = down.uptimeMillis + viewConfiguration.longPressTimeoutMillis - now
            val event = if (still) withTimeoutOrNull(wait.coerceAtLeast(0)) { awaitPointerEvent() } else awaitPointerEvent()
            if (event == null) {
                long = true
                onLongPress()
                continue
            }
            now = event.changes.firstOrNull()?.uptimeMillis ?: now
            val pressed = event.changes.filter { it.pressed }
            if (pressed.isEmpty()) break
            fingers = max(fingers, pressed.size)
            if (pressed.size >= 2) {
                val d = (pressed[0].position - pressed[1].position).getDistance()
                when {
                    spread == 0f -> spread = d
                    pinch == 0 && d > spread * PINCH -> pinch = 1
                    pinch == 0 && d < spread / PINCH -> pinch = -1
                }
            } else if (fingers == 1) {
                val c = pressed[0]
                dx += c.positionChange().x
                dy += c.positionChange().y
                travelled += c.positionChange().getDistance()
                velocity.addPosition(c.uptimeMillis, c.position)
                if (edge && !sliding && travelled > viewConfiguration.touchSlop && abs(dy) > abs(dx)) sliding = true
                if (sliding) onSlide?.invoke(-c.positionChange().y / size.height)
            }
            event.changes.forEach { if (it.positionChange() != Offset.Zero) it.consume() }
        }
        when {
            long || sliding -> {}
            pinch != 0 -> onPinch(pinch)
            fingers > 1 -> {}
            travelled > viewConfiguration.touchSlop -> {
                val step = swipeStep(dx, size.width.toFloat(), velocity.calculateVelocity().x)
                if (step != 0) onSwipe(step)
            }
            else -> {
                val again = withTimeoutOrNull(viewConfiguration.doubleTapTimeoutMillis) { awaitFirstDown(requireUnconsumed = false) }
                if (again != null && waitForUpOrCancellation() != null) onDoubleTap() else onTap()
            }
        }
    }
}

/** How far two fingers have to move apart (or together, by its inverse) to change the size. */
private const val PINCH = 1.3f

/** The right edge that slides the brightness, as a share of the width. */
private const val EDGE = 0.2f

/** Behind the controls over the picture: the visualizer bar, its messages, the brightness. */
val OVERLAY = Color.Black.copy(alpha = 0.45f)

/**
 * The visualizer's picture with its gestures; [corner] rounds it on a background of [behind] (in the cover), [shade]
 * darkens its top behind the status and title bars (large). [content] goes on top: arrows and the visualizer bar. A
 * long press holds the preset ([held]) or lets it go, a double tap makes it a favourite or no longer one; with
 * [brightness], sliding at the right edge changes it (full screen).
 */
@Composable
fun VisualizerFrame(
    modifier: Modifier,
    awake: Awake,
    held: Boolean,
    actions: PresetActions,
    onPinch: (Int) -> Unit,
    corner: Dp = 0.dp,
    behind: Color = Color.Black,
    shade: Dp = 0.dp,
    brightness: Brightness? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    val haptics = LocalHapticFeedback.current
    val toggleHold = {
        actions.holdShown()
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        awake.wake()
    }
    val holdLabel = stringResource(if (held) R.string.visualizer_release else R.string.visualizer_hold)
    Box(modifier.background(Color.Black).testTag("visualizer")) {
        VisualizerSurfaceView(Modifier.fillMaxSize())
        Box(
            Modifier.fillMaxSize()
                .drawWithContent {
                    if (shade > 0.dp) {
                        drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.55f), 1f to Color.Transparent, endY = shade.toPx()))
                    }
                    if (corner > 0.dp) {
                        val r = corner.toPx()
                        val mask = Path().apply {
                            fillType = PathFillType.EvenOdd
                            addRect(size.toRect())
                            addRoundRect(RoundRect(size.toRect(), CornerRadius(r)))
                        }
                        drawPath(mask, behind)
                    }
                }
                .semantics {
                    onLongClick(holdLabel) {
                        toggleHold()
                        true
                    }
                }
                .visualizerGestures(
                    onTap = awake::toggle,
                    onDoubleTap = actions::favoriteShown,
                    onLongPress = toggleHold,
                    onSwipe = {
                        if (it > 0) Graph.core.visualizerNext() else Graph.core.visualizerPrevious()
                        awake.wake()
                    },
                    onPinch = onPinch,
                    onSlide = brightness?.let { it::slide },
                ),
        )
        Flash(actions)
        brightness?.let { BrightnessFlash(it) }
        content()
    }
}

/**
 * The icon in the middle of the picture after a gesture: after a double tap a star, filled for a new favourite, hollow
 * for one no more; after a long press a lock, shut while the preset is held, open when it goes.
 */
@Composable
private fun BoxScope.Flash(actions: PresetActions) {
    val fade = remember { Animatable(0f) }
    LaunchedEffect(actions.flashes) {
        if (actions.flashes > 0) {
            fade.snapTo(1f)
            fade.animateTo(0f, tween(900))
        }
    }
    Icon(
        actions.flash,
        null,
        Modifier.align(Alignment.Center).size(96.dp).graphicsLayer {
            alpha = fade.value
            scaleX = 1.4f - 0.4f * fade.value
            scaleY = scaleX
        },
        tint = Color.White,
    )
}

/** Where the waterfall's frequency labels go, as a share of its width (upright) or height (across), 20 Hz to 20 kHz. */
fun frequencyAt(hz: Int): Float = (ln(hz / 20.0) / ln(1000.0)).toFloat()

private val LABELS = listOf(50, 100, 200, 500, 1000, 2000, 5000, 10_000)

/**
 * The frequencies along the waterfall: across the top when it stands upright, [top] down so that the bars over it
 * leave them free; up its left side, low ones at the bottom, when it lies across (wider than high).
 */
@Composable
fun BoxScope.WaterfallLabels(top: Dp) {
    val start = WindowInsets.safeDrawing.only(WindowInsetsSides.Start).asPaddingValues().calculateStartPadding(LocalLayoutDirection.current)
    Layout(
        content = {
            LABELS.forEach { hz ->
                Text(
                    if (hz >= 1000) "${hz / 1000}k" else hz.toString(),
                    color = Color.White.copy(alpha = 0.75f),
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        },
        modifier = Modifier.matchParentSize(),
    ) { measurables, constraints ->
        val labels = measurables.map { it.measure(Constraints()) }
        val (w, h) = constraints.maxWidth to constraints.maxHeight
        layout(w, h) {
            labels.forEachIndexed { i, label ->
                val at = frequencyAt(LABELS[i])
                if (w > h) {
                    label.place(start.roundToPx() + 4.dp.roundToPx(), ((1 - at) * h).roundToInt() - label.height / 2)
                } else {
                    label.place((at * w).roundToInt() - label.width / 2, top.roundToPx())
                }
            }
        }
    }
}

/** ‹ and › at the middle of the picture's edges, for the previous and next preset. */
@Composable
fun BoxScope.PresetArrows(alpha: Float, blocked: Boolean, awake: Awake) {
    @Composable
    fun Arrow(next: Boolean) {
        Guarded(blocked, awake, Modifier.align(if (next) Alignment.CenterEnd else Alignment.CenterStart).padding(4.dp).alpha(alpha)) {
            IconButton(onClick = { if (next) Graph.core.visualizerNext() else Graph.core.visualizerPrevious() }) {
                Icon(
                    if (next) Icons.AutoMirrored.Filled.KeyboardArrowRight else Icons.AutoMirrored.Filled.KeyboardArrowLeft,
                    stringResource(if (next) R.string.visualizer_next else R.string.visualizer_previous),
                    Modifier.background(Color.Black.copy(alpha = 0.3f), CircleShape).padding(2.dp),
                    tint = Color.White,
                )
            }
        }
    }
    Arrow(next = false)
    Arrow(next = true)
}

/**
 * The visualizer bar: ⊘ to skip the preset, its name (with a note if it is the song's own, a lock while it is held) to
 * open the preset sheet, ★ to make it a favourite, and the size button (⤢, in full screen ⤡). Its messages come up
 * above it, while the preset sheet is closed.
 */
@Composable
fun VisualizerBar(
    status: VisualizerStatus,
    size: VisualizerSize,
    alpha: Float,
    blocked: Boolean,
    awake: Awake,
    actions: PresetActions,
    onSize: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val library by Graph.presetLibrary.state.collectAsState()
    val song = Graph.player.state.collectAsState().value?.current?.song?.id
    Column(modifier) {
        if (!actions.sheet) VisualizerSnackbar(actions.snackbar)
        Guarded(blocked, awake, Modifier.alpha(alpha)) { BarRow(status, size, library, song, actions, onSize) }
    }
}

@Composable
private fun BarRow(status: VisualizerStatus, size: VisualizerSize, library: PresetLibrary, song: String?, actions: PresetActions, onSize: () -> Unit) {
    val id = status.preset
    val favorite = id != null && id in library.favorites
    Row(
        Modifier.fillMaxWidth().background(OVERLAY, CircleShape).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = { id?.let(actions::skip) }, enabled = id != null) {
            Icon(Icons.Default.Block, stringResource(R.string.visualizer_skip), tint = Color.White)
        }
        Row(
            Modifier.weight(1f).clip(CircleShape)
                .clickable(onClickLabel = stringResource(R.string.visualizer_presets_open)) { actions.sheet = true }
                .padding(vertical = 12.dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val own = song != null && id != null && library.songs[song] == id
            if (own || status.held) {
                Icon(
                    if (own) Icons.Default.MusicNote else Icons.Default.Lock,
                    stringResource(if (own) R.string.visualizer_song_preset else R.string.visualizer_held),
                    Modifier.padding(end = 4.dp).size(16.dp),
                    tint = Color.White,
                )
            }
            Text(
                presetLabel(id),
                Modifier.weight(1f, fill = false),
                color = Color.White,
                style = MaterialTheme.typography.titleSmall,
                textAlign = TextAlign.Center,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Icon(Icons.Default.ArrowDropDown, null, tint = Color.White)
        }
        IconButton(onClick = { id?.let(actions::favorite) }, enabled = id != null) {
            Icon(
                if (favorite) Icons.Default.Star else Icons.Default.StarBorder,
                stringResource(if (favorite) R.string.unstar else R.string.star),
                tint = Color.White,
            )
        }
        SizeButton(size == VisualizerSize.Full, onSize)
    }
}

/** ⤢ one size bigger, or in full screen ⤡ back to the size before. */
@Composable
fun SizeButton(full: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    IconButton(onClick = onClick, modifier) {
        Icon(
            if (full) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
            stringResource(if (full) R.string.visualizer_smaller else R.string.visualizer_bigger),
            tint = Color.White,
        )
    }
}

/** The visualizer's messages, such as a skip to undo, in the look of the visualizer bar. */
@Composable
fun VisualizerSnackbar(state: SnackbarHostState, modifier: Modifier = Modifier) {
    SnackbarHost(state, modifier) {
        Snackbar(
            it,
            Modifier.padding(bottom = 8.dp),
            shape = CircleShape,
            containerColor = OVERLAY,
            contentColor = Color.White,
            actionColor = MaterialTheme.colorScheme.inversePrimary,
        )
    }
}

/** 🍃 Save energy, or the picture settings chosen again; the snackbar says which. */
@Composable
fun SaverButton(actions: PresetActions, modifier: Modifier = Modifier) {
    val pref = Graph.prefs.visualizerSaver
    val on by pref.flow.collectAsState()
    val said = stringResource(if (on) R.string.visualizer_saver_off_message else R.string.visualizer_saver_on_message)
    IconButton({
        pref.value = !on
        actions.say(said)
    }, modifier) {
        Icon(
            if (on) Icons.Default.EnergySavingsLeaf else Icons.Outlined.EnergySavingsLeaf,
            stringResource(if (on) R.string.visualizer_saver_off else R.string.visualizer_saver),
            tint = Color.White,
        )
    }
}

/**
 * The screen's brightness while the full-screen visualizer shows, from sliding at its right edge: [level] is where the
 * slide stands, 0 to 1, from the system's brightness at the start; the system's comes back when it closes.
 */
@Stable
class Brightness(private val window: Window?, start: Float) {
    var level by mutableFloatStateOf(start)
        private set

    /** Counts the changes, for the bar that shows the level. */
    var changes by mutableIntStateOf(0)
        private set

    fun slide(by: Float) {
        level = (level + by).coerceIn(0f, 1f)
        window?.let { it.attributes = it.attributes.apply { screenBrightness = screenBrightness(level) } }
        changes++
    }
}

@Composable
fun rememberBrightness(): Brightness {
    val activity = LocalActivity.current
    val brightness = remember(activity) {
        val system = activity?.let { Settings.System.getInt(it.contentResolver, Settings.System.SCREEN_BRIGHTNESS, 128) } ?: 128
        Brightness(activity?.window, sqrt(system.coerceIn(0, 255) / 255f))
    }
    DisposableEffect(activity) {
        onDispose {
            activity?.window?.let { it.attributes = it.attributes.apply { screenBrightness = BRIGHTNESS_OVERRIDE_NONE } }
        }
    }
    return brightness
}

/** ☀ and the brightness as a bar in the middle of the picture, while it changes. */
@Composable
private fun BoxScope.BrightnessFlash(brightness: Brightness) {
    val fade = remember { Animatable(0f) }
    LaunchedEffect(brightness.changes) {
        if (brightness.changes > 0) {
            fade.snapTo(1f)
            delay(700)
            fade.animateTo(0f, tween(400))
        }
    }
    if (fade.value == 0f) return
    val label = stringResource(R.string.visualizer_brightness, (brightness.level * 100).roundToInt())
    Row(
        Modifier.align(Alignment.Center).alpha(fade.value).background(OVERLAY, CircleShape).padding(horizontal = 16.dp, vertical = 12.dp)
            .semantics { contentDescription = label },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Default.LightMode, null, tint = Color.White)
        LinearProgressIndicator(
            { brightness.level },
            Modifier.padding(start = 12.dp).width(120.dp),
            color = Color.White,
            trackColor = Color.White.copy(alpha = 0.3f),
        )
    }
}

/** Why the visualizer cannot run, over its picture. */
@Composable
fun BoxScope.VisualizerError(error: String?) {
    error?.let {
        Text(
            stringResource(R.string.visualizer_unavailable, it),
            Modifier.align(Alignment.Center).padding(16.dp),
            color = Color.White,
            textAlign = TextAlign.Center,
        )
    }
}

/** What the preset on screen is called: the visualizer's own scenes by their names, presets by their file names. */
@Composable
fun presetLabel(preset: String?): String = when (preset) {
    null -> stringResource(R.string.visualizer)
    OSCILLOSCOPE -> stringResource(R.string.visualizer_oscilloscope)
    WATERFALL -> stringResource(R.string.visualizer_waterfall)
    else -> presetName(preset)
}


/** The offer of a preset collection and its download (see [Presets]). */
@Composable
fun PresetBundleDialog() {
    val state by Presets.state.collectAsState()
    val context = LocalContext.current.applicationContext
    when (val s = state) {
        is BundleState.Available -> AlertDialog(
            onDismissRequest = Presets::dismiss,
            title = { Text(stringResource(R.string.visualizer_bundle_title)) },
            text = {
                val presets = pluralStringResource(R.plurals.visualizer_presets_count, s.bundle.presets, s.bundle.presets)
                Text(stringResource(R.string.visualizer_bundle_text, s.bundle.version, presets, s.bundle.megabytes))
            },
            confirmButton = {
                TextButton({ Presets.download(context, s.bundle) }) { Text(stringResource(R.string.visualizer_download)) }
            },
            dismissButton = { TextButton(Presets::dismiss) { Text(stringResource(R.string.update_later)) } },
        )
        is BundleState.Downloading, BundleState.Installing -> AlertDialog(
            onDismissRequest = {},
            title = { Text(stringResource(R.string.visualizer_bundle_title)) },
            text = {
                Column {
                    if (s is BundleState.Downloading) {
                        LinearProgressIndicator(progress = { s.progress }, modifier = Modifier.fillMaxWidth())
                    } else {
                        Text(stringResource(R.string.visualizer_installing))
                        Spacer(Modifier.height(8.dp))
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                }
            },
            confirmButton = {},
            dismissButton = {
                if (s is BundleState.Downloading) TextButton(Presets::dismiss) { Text(stringResource(R.string.cancel)) }
            },
        )
        BundleState.Failed -> AlertDialog(
            onDismissRequest = Presets::dismiss,
            title = { Text(stringResource(R.string.visualizer_bundle_title)) },
            text = { Text(stringResource(R.string.visualizer_bundle_failed)) },
            confirmButton = { TextButton(Presets::dismiss) { Text(stringResource(R.string.ok)) } },
        )
        else -> {}
    }
}
