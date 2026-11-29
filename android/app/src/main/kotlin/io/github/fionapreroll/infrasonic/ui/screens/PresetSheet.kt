// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Block
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.LockOpen
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarBorder
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.CoverColours
import io.github.fionapreroll.infrasonic.core.PresetChange
import io.github.fionapreroll.infrasonic.core.PresetLibrary
import io.github.fionapreroll.infrasonic.core.coverColours
import io.github.fionapreroll.infrasonic.core.presetCategory
import io.github.fionapreroll.infrasonic.core.visualizerSchemeColours
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.UiPrefs
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.components.Empty
import io.github.fionapreroll.infrasonic.visualizer.ALL
import io.github.fionapreroll.infrasonic.visualizer.BUILTIN
import io.github.fionapreroll.infrasonic.visualizer.CATEGORY
import io.github.fionapreroll.infrasonic.visualizer.FAVORITES
import io.github.fionapreroll.infrasonic.visualizer.LIST
import io.github.fionapreroll.infrasonic.visualizer.OSCILLOSCOPE
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme
import io.github.fionapreroll.infrasonic.visualizer.SongPresets
import io.github.fionapreroll.infrasonic.visualizer.WATERFALL
import io.github.fionapreroll.infrasonic.visualizer.list
import io.github.fionapreroll.infrasonic.visualizer.shuffled
import io.github.fionapreroll.infrasonic.visualizer.toCore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What the visualizer bar, the gestures and the preset sheet do with presets; [snackbar] says what happened (a skip,
 * with undo).
 */
@Stable
class PresetActions(val snackbar: SnackbarHostState, private val scope: CoroutineScope, private val skipped: String, private val undo: String) {
    /** The preset sheet is open. */
    var sheet by mutableStateOf(false)

    /** Counts the flashes in the middle of the picture, and [flash] is the last one's icon. */
    var flashes by mutableIntStateOf(0)
        private set
    var flash by mutableStateOf(Icons.Default.Star)
        private set

    private fun flash(icon: ImageVector) {
        flash = icon
        flashes++
    }

    /** Make [id] a favourite, or no longer one. */
    fun favorite(id: String) = Graph.presetLibrary.change(PresetChange.Favorite(id, id !in Graph.presetLibrary.state.value.favorites))

    /** A double tap on the picture: the preset on screen becomes a favourite or no longer one, and a star says which. */
    fun favoriteShown() {
        val id = Graph.core.visualizerPreset() ?: return
        val on = id !in Graph.presetLibrary.state.value.favorites
        Graph.presetLibrary.change(PresetChange.Favorite(id, on))
        flash(if (on) Icons.Default.Star else Icons.Default.StarBorder)
    }

    /** Hold the preset on screen, or let it go. */
    fun hold(on: Boolean) {
        Graph.core.visualizerHold(on)
        SongPresets.byHand()
    }

    /** A long press on the picture: the preset on screen is held or let go, and a lock says which. */
    fun holdShown() {
        val on = !Graph.core.visualizerHeld()
        hold(on)
        flash(if (on) Icons.Default.Lock else Icons.Default.LockOpen)
    }

    /** Skip [id]: the visualizer moves on at once, and the snackbar can take it back. */
    fun skip(id: String) {
        Graph.presetLibrary.change(PresetChange.Skip(id, true))
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            if (snackbar.showSnackbar(skipped, undo, duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) {
                Graph.presetLibrary.change(PresetChange.Skip(id, false))
                Graph.core.visualizerShow(id)
            }
        }
    }

    /** Say [message] in the snackbar. */
    fun say(message: String) {
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            snackbar.showSnackbar(message)
        }
    }
}

@Composable
fun rememberPresetActions(): PresetActions {
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val skipped = stringResource(R.string.visualizer_skipped)
    val undo = stringResource(R.string.visualizer_undo)
    return remember(skipped, undo) { PresetActions(snackbar, scope, skipped, undo) }
}

/** Where the preset belongs: its folders in the collection, or "Built-in" for the scenes. */
@Composable
fun presetPlace(id: String): String = presetCategory(id) ?: stringResource(R.string.visualizer_builtin)

/** The presets of [ids] whose name or id holds [query]; all of them while it is empty. */
@Composable
fun presetSearch(ids: List<String>, query: String): List<String> {
    val scenes = mapOf(OSCILLOSCOPE to stringResource(R.string.visualizer_oscilloscope), WATERFALL to stringResource(R.string.visualizer_waterfall))
    val q = query.trim()
    return remember(ids, q, scenes) { if (q.isEmpty()) ids else ids.filter { (scenes[it] ?: it).contains(q, ignoreCase = true) } }
}

/** The search field over a list of presets; the keyboard's search key puts the keyboard away. */
@Composable
fun PresetSearchField(query: String, modifier: Modifier = Modifier, onQuery: (String) -> Unit) {
    val focus = LocalFocusManager.current
    OutlinedTextField(
        query,
        onQuery,
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        placeholder = { Text(stringResource(R.string.visualizer_search)) },
        leadingIcon = { Icon(Icons.Default.Search, null) },
        trailingIcon = {
            if (query.isNotEmpty()) IconButton({ onQuery("") }) { Icon(Icons.Default.Close, stringResource(R.string.clear_search)) }
        },
        singleLine = true,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
    )
}

/** The name of a list by its key. */
@Composable
fun listLabel(key: String, library: PresetLibrary): String = when {
    key == ALL -> stringResource(R.string.visualizer_all)
    key == FAVORITES -> stringResource(R.string.visualizer_favorites)
    key == BUILTIN -> stringResource(R.string.visualizer_builtin)
    key.startsWith(CATEGORY) -> key.removePrefix(CATEGORY)
    else -> library.list(key)?.name.orEmpty()
}

/** The keys of all lists: the automatic ones (all, favourites, built-in, one per of the [categories]) and the user's. */
fun listKeys(library: PresetLibrary, categories: List<String>): List<String> =
    listOf(ALL, FAVORITES, BUILTIN) + categories.map { CATEGORY + it } + library.lists.map { LIST + it.id }

/**
 * The preset sheet, opened from the preset's name in the visualizer bar: the preset with ★, ⊘, "+ List", hold and
 * "For this song"; the oscilloscope's or the waterfall's settings; the list the visualizer plays from and its order;
 * and the presets of that list, or those of all that a search finds, one tap shows one; and the way to the preset
 * browser. The picture goes on above it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PresetSheet(status: VisualizerStatus, actions: PresetActions, onDismiss: () -> Unit) {
    val library by Graph.presetLibrary.state.collectAsState()
    val ids by Presets.ids.collectAsState()
    val scenesInAll by Graph.prefs.visualizerScenesInAll.flow.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    val list = remember(library, ids, scenesInAll) { Graph.core.playablePresets(library.playing, scenesInAll) }
    val found = presetSearch(remember(library, ids) { Graph.core.playablePresets(ALL, true) }, query)
    val shown = if (query.isBlank()) list else found
    var adding by remember { mutableStateOf<List<String>?>(null) }
    val id = status.preset
    val nav = LocalNav.current
    // A search brings its field to the top, the results below it; the preset and its options go up out of the way.
    val scroll = rememberLazyListState()
    val searchAt = listOfNotNull(id, id?.takeIf { it == OSCILLOSCOPE || it == WATERFALL }).size + 1
    LaunchedEffect(query.isBlank()) { if (query.isNotBlank()) scroll.animateScrollToItem(searchAt) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Box {
            LazyColumn(Modifier.fillMaxWidth().testTag("preset-sheet"), scroll, PaddingValues(bottom = 24.dp)) {
                if (id != null) {
                    item { SheetHead(id, library, status.held, actions) { adding = listOf(id) } }
                    if (id == OSCILLOSCOPE) item { Column { OscilloscopeOptions() } }
                    if (id == WATERFALL) item { Column { WaterfallOptions() } }
                }
                item { Column { PlaysFrom(library, ids) } }
                item { PresetSearchField(query) { query = it } }
                items(shown, key = { it }) { p ->
                    PresetRow(p, playing = p == id, favorite = p in library.favorites, Modifier.clickable { Graph.core.visualizerShow(p) })
                }
                if (shown.isEmpty()) item { Empty(stringResource(R.string.visualizer_none_found)) }
                item {
                    TextButton(
                        {
                            onDismiss()
                            nav.navigate(Routes.PRESET_BROWSER)
                        },
                        Modifier.padding(horizontal = 8.dp),
                    ) { Text(stringResource(R.string.visualizer_manage_button)) }
                }
            }
            SnackbarHost(actions.snackbar, Modifier.align(Alignment.BottomCenter))
        }
    }
    adding?.let { AddToListDialog(it) { adding = null } }
}

@Composable
private fun SheetHead(id: String, library: PresetLibrary, held: Boolean, actions: PresetActions, onAdd: () -> Unit) {
    val favorite = id in library.favorites
    val song = Graph.player.state.collectAsState().value?.current?.song?.id
    Column(Modifier.padding(horizontal = 16.dp)) {
        Text(presetLabel(id), style = MaterialTheme.typography.titleLarge)
        Text(presetPlace(id), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                favorite,
                { actions.favorite(id) },
                { Text(stringResource(R.string.visualizer_favorite)) },
                leadingIcon = { Icon(if (favorite) Icons.Default.Star else Icons.Default.StarBorder, null) },
            )
            AssistChip({ actions.skip(id) }, { Text(stringResource(R.string.visualizer_skip)) }, leadingIcon = { Icon(Icons.Default.Block, null) })
            AssistChip(onAdd, { Text(stringResource(R.string.visualizer_add_to_list)) }, leadingIcon = {
                Icon(Icons.AutoMirrored.Filled.PlaylistAdd, null)
            })
            FilterChip(
                held,
                { actions.hold(!held) },
                { Text(stringResource(R.string.visualizer_hold_chip)) },
                leadingIcon = { Icon(if (held) Icons.Default.Lock else Icons.Default.LockOpen, null) },
            )
            if (song != null) {
                val own = library.songs[song] == id
                FilterChip(
                    own,
                    {
                        Graph.presetLibrary.change(PresetChange.ForSong(song, id.takeUnless { own }))
                        SongPresets.playing(song, next = false)
                    },
                    { Text(stringResource(R.string.visualizer_for_song)) },
                    leadingIcon = { Icon(Icons.Default.MusicNote, null) },
                )
            }
        }
    }
}

/** "Plays from": the lists as chips, and in order or shuffled for the one that plays. */
@Composable
private fun PlaysFrom(library: PresetLibrary, ids: List<String>) {
    val keys = remember(library.lists, ids) { listKeys(library, Graph.core.presetCategories()) }
    Text(
        stringResource(R.string.visualizer_plays_from),
        Modifier.padding(start = 16.dp, top = 12.dp, end = 16.dp),
        style = MaterialTheme.typography.titleSmall,
    )
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(keys, key = { it }) { key ->
            FilterChip(library.playing == key, { Graph.presetLibrary.change(PresetChange.Play(key)) }, { Text(listLabel(key, library)) })
        }
    }
    OrderButtons(library.shuffled(library.playing)) { on -> Graph.presetLibrary.change(PresetChange.Shuffle(library.playing, on)) }
}

/** "In order" or "Shuffled". */
@Composable
fun OrderButtons(shuffled: Boolean, modifier: Modifier = Modifier, onShuffle: (Boolean) -> Unit) {
    SingleChoiceSegmentedButtonRow(modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        listOf(R.string.visualizer_in_order to false, R.string.visualizer_shuffled to true).forEachIndexed { i, (label, value) ->
            SegmentedButton(shuffled == value, { onShuffle(value) }, SegmentedButtonDefaults.itemShape(i, 2)) { Text(stringResource(label)) }
        }
    }
}

/** A preset in a list: name, place and ★ (or [trailing]); the one on screen marked, unless [leading] takes its place. */
@Composable
fun PresetRow(
    id: String,
    playing: Boolean,
    favorite: Boolean,
    modifier: Modifier = Modifier,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    ListItem(
        modifier = modifier,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = { Text(presetLabel(id), color = if (playing) MaterialTheme.colorScheme.primary else Color.Unspecified) },
        supportingContent = { Text(presetPlace(id)) },
        leadingContent = leading ?: if (playing) {
            { Icon(Icons.Default.GraphicEq, stringResource(R.string.visualizer_on_screen), tint = MaterialTheme.colorScheme.primary) }
        } else {
            null
        },
        trailingContent = trailing ?: if (favorite) {
            { Icon(Icons.Default.Star, stringResource(R.string.visualizer_favorite)) }
        } else {
            null
        },
    )
}

@Composable
private fun OscilloscopeOptions() {
    val prefs = Graph.prefs
    Segmented(R.string.visualizer_view, listOf(R.string.visualizer_view_wave, R.string.visualizer_view_stereo, R.string.visualizer_view_xy), prefs.visualizerScopeView)
    Segmented(R.string.visualizer_afterglow, listOf(R.string.off, R.string.visualizer_short, R.string.visualizer_long), prefs.visualizerAfterglow)
    SwitchRow(R.string.visualizer_grid, prefs.visualizerGrid)
    SwitchRow(R.string.visualizer_bold, prefs.visualizerBold)
    SchemeCircles(prefs.visualizerScopeScheme)
}

/** Seconds the waterfall shows, slow to fast. */
private val FALL_SECONDS = listOf(20, 10, 5)

@Composable
private fun WaterfallOptions() {
    val prefs = Graph.prefs
    val seconds by prefs.visualizerFallSeconds.flow.collectAsState()
    SegmentedRow(R.string.visualizer_speed, listOf(R.string.visualizer_slow, R.string.visualizer_medium, R.string.visualizer_fast), FALL_SECONDS.indexOf(seconds)) {
        prefs.visualizerFallSeconds.value = FALL_SECONDS[it]
    }
    SwitchRow(R.string.visualizer_labels, prefs.visualizerFallLabels)
    SchemeCircles(prefs.visualizerFallScheme)
}

@Composable
private fun Segmented(title: Int, labels: List<Int>, pref: UiPrefs.Pref<Int>) {
    val value by pref.flow.collectAsState()
    SegmentedRow(title, labels, value) { pref.value = it }
}

@Composable
private fun SegmentedRow(title: Int, labels: List<Int>, selected: Int, onSelect: (Int) -> Unit) {
    Text(stringResource(title), Modifier.padding(start = 16.dp, top = 8.dp), style = MaterialTheme.typography.labelLarge)
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp)) {
        labels.forEachIndexed { i, label ->
            SegmentedButton(selected == i, { onSelect(i) }, SegmentedButtonDefaults.itemShape(i, labels.size)) { Text(stringResource(label)) }
        }
    }
}

@Composable
private fun SwitchRow(title: Int, pref: UiPrefs.Pref<Boolean>) {
    val on by pref.flow.collectAsState()
    ListItem(
        modifier = Modifier.clickable { pref.value = !on },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = { Text(stringResource(title)) },
        trailingContent = { Switch(on, { pref.value = it }) },
    )
}

private val SCHEME_NAMES = listOf(
    R.string.visualizer_scheme_phosphor,
    R.string.visualizer_scheme_amber,
    R.string.visualizer_scheme_ice,
    R.string.visualizer_scheme_fire,
    R.string.visualizer_scheme_magma,
    R.string.visualizer_scheme_viridis,
    R.string.visualizer_scheme_rainbow,
    R.string.visualizer_scheme_gray,
    R.string.visualizer_scheme_cover,
)

/** The colour schemes as circles, each glowing from its loud colours in the middle to its quiet ones at the edge. */
@Composable
private fun SchemeCircles(pref: UiPrefs.Pref<Int>) {
    val selected by pref.flow.collectAsState()
    val cover = rememberCoverColours(true)
    Text(stringResource(R.string.visualizer_colours), Modifier.padding(start = 16.dp, top = 8.dp), style = MaterialTheme.typography.labelLarge)
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp)) {
        SceneScheme.entries.forEach { scheme ->
            val brush by produceState<Brush?>(null, scheme, cover) {
                value = withContext(Dispatchers.Default) {
                    val table = visualizerSchemeColours(scheme.toCore(cover))
                    val colour = { at: Float ->
                        val i = (at * 255).toInt().coerceIn(0, 255) * 4
                        Color(table[i].toInt() and 255, table[i + 1].toInt() and 255, table[i + 2].toInt() and 255)
                    }
                    Brush.radialGradient(listOf(1f, 0.85f, 0.6f, 0.35f).map(colour))
                }
            }
            val name = stringResource(SCHEME_NAMES[scheme.ordinal])
            val on = selected == scheme.ordinal
            Spacer(
                Modifier.padding(4.dp).size(44.dp)
                    .border(if (on) 3.dp else 1.dp, if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline, CircleShape)
                    .padding(4.dp)
                    .background(brush ?: Brush.linearGradient(listOf(Color.Gray, Color.Gray)), CircleShape)
                    .selectable(on, role = Role.RadioButton) { pref.value = scheme.ordinal }
                    .semantics { contentDescription = name },
            )
        }
    }
}

/** Add [presets] to a list of the user's own, or to a new one. */
@Composable
fun AddToListDialog(presets: List<String>, onDismiss: () -> Unit) {
    val library by Graph.presetLibrary.state.collectAsState()
    var name by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.visualizer_add_to_list)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                library.lists.forEach { l ->
                    ListItem(
                        modifier = Modifier.clickable {
                            Graph.presetLibrary.change(PresetChange.Add(LIST + l.id, presets))
                            onDismiss()
                        },
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        headlineContent = { Text(l.name) },
                        supportingContent = { Text(presetCount(l.presets.size)) },
                    )
                }
                OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.visualizer_new_list)) }, singleLine = true)
            }
        },
        confirmButton = {
            TextButton(
                {
                    val id = System.currentTimeMillis().toString(36) + library.lists.size
                    Graph.presetLibrary.change(PresetChange.NewList(id, name), PresetChange.Add(LIST + id, presets))
                    onDismiss()
                },
                enabled = name.isNotBlank(),
            ) { Text(stringResource(R.string.create)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
fun presetCount(n: Int): String = pluralStringResource(R.plurals.visualizer_presets_count, n, n)

/** The colours of the cover that plays, if [wanted]. */
@Composable
fun rememberCoverColours(wanted: Boolean): CoverColours? {
    val coverId = Graph.player.state.collectAsState().value?.current?.song?.coverArt
    val cover by produceState<CoverColours?>(null, wanted, coverId) {
        value = coverId?.takeIf { wanted }?.let { Graph.covers.bitmap(it, 96) }?.let { b ->
            withContext(Dispatchers.Default) {
                coverColours(IntArray(b.width * b.height).also { b.getPixels(it, 0, b.width, 0, 0, b.width, b.height) }.toList())
            }
        }
    }
    return cover
}
