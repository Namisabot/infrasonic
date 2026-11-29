// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Block
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DragHandle
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarBorder
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PresetChange
import io.github.fionapreroll.infrasonic.core.PresetLibrary
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.Empty
import io.github.fionapreroll.infrasonic.ui.components.TextInputDialog
import io.github.fionapreroll.infrasonic.ui.components.dragHandle
import io.github.fionapreroll.infrasonic.ui.components.rememberReorder
import io.github.fionapreroll.infrasonic.ui.components.reorderRow
import io.github.fionapreroll.infrasonic.visualizer.ALL
import io.github.fionapreroll.infrasonic.visualizer.CATEGORY
import io.github.fionapreroll.infrasonic.visualizer.FAVORITES
import io.github.fionapreroll.infrasonic.visualizer.LIST
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.visualizer.SKIPPED
import io.github.fionapreroll.infrasonic.visualizer.list
import io.github.fionapreroll.infrasonic.visualizer.shuffled

/**
 * The preset browser: a live preview at the top, below it the presets (search, filters, ★ and ⊘, a long press to
 * select several) and the lists (with their counts, a new one, and one of the user's own to edit).
 */
@Composable
fun PresetBrowserScreen() {
    val library by Graph.presetLibrary.state.collectAsState()
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var editing by rememberSaveable { mutableStateOf<String?>(null) }
    val edited = editing?.let(library::list)
    BackHandler(edited != null) { editing = null }
    Screen(edited?.name ?: stringResource(R.string.visualizer_manage)) {
        val status = rememberVisualizer()
        // a quarter of the page, at most 200 dp, so that small screens keep room for the list
        Box(Modifier.fillMaxWidth().fillMaxHeight(0.25f).heightIn(max = 200.dp).background(Color.Black).testTag("visualizer-preview")) {
            VisualizerSurfaceView(Modifier.fillMaxSize())
            Text(
                presetLabel(status.preset),
                Modifier.align(Alignment.BottomCenter).padding(8.dp),
                color = Color.White,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        when {
            edited != null -> ListEditor(LIST + edited.id, library, status.preset) { editing = null }
            else -> {
                PrimaryTabRow(tab) {
                    Tab(tab == 0, { tab = 0 }, text = { Text(stringResource(R.string.visualizer_presets)) })
                    Tab(tab == 1, { tab = 1 }, text = { Text(stringResource(R.string.visualizer_lists)) })
                }
                if (tab == 0) PresetsTab(library, status.preset) else ListsTab(library, onEdit = { editing = it })
            }
        }
    }
}

/** The presets, searched and filtered: all, favourites, skipped or one category. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PresetsTab(library: PresetLibrary, playing: String?) {
    val ids by Presets.ids.collectAsState()
    var query by rememberSaveable { mutableStateOf("") }
    var filter by rememberSaveable { mutableStateOf(ALL) }
    var selected by remember { mutableStateOf(emptySet<String>()) }
    var adding by remember { mutableStateOf<List<String>?>(null) }
    val shown = presetSearch(remember(library, ids, filter) { Graph.core.presetList(filter) }, query)
    fun select(id: String) {
        selected = if (id in selected) selected - id else selected + id
    }
    BackHandler(selected.isNotEmpty()) { selected = emptySet() }
    if (selected.isEmpty()) {
        PresetSearchField(query) { query = it }
        Filters(filter, ids) { filter = it }
    } else {
        Selection(selected, onAdd = { adding = selected.toList() }, onClear = { selected = emptySet() })
    }
    if (shown.isEmpty()) {
        Empty(stringResource(R.string.visualizer_none_found))
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        items(shown, key = { it }) { id ->
            val favorite = id in library.favorites
            val skipped = id in library.skipped
            PresetRow(
                id,
                playing = id == playing,
                favorite = favorite,
                modifier = Modifier.combinedClickable(
                    onLongClickLabel = stringResource(R.string.visualizer_select),
                    onLongClick = { select(id) },
                ) { if (selected.isEmpty()) Graph.core.visualizerShow(id) else select(id) },
                leading = if (selected.isEmpty()) null else ({ Checkbox(id in selected, { select(id) }) }),
            ) {
                Row {
                    IconButton({ Graph.presetLibrary.change(PresetChange.Favorite(id, !favorite)) }) {
                        Icon(
                            if (favorite) Icons.Default.Star else Icons.Default.StarBorder,
                            stringResource(if (favorite) R.string.unstar else R.string.star),
                        )
                    }
                    IconButton({ Graph.presetLibrary.change(PresetChange.Skip(id, !skipped)) }) {
                        Icon(
                            Icons.Default.Block,
                            stringResource(if (skipped) R.string.visualizer_unskip else R.string.visualizer_skip),
                            tint = if (skipped) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
    adding?.let {
        AddToListDialog(it) {
            adding = null
            selected = emptySet()
        }
    }
}

/** Alle · Favoriten · Übersprungen · Kategorie ▾ */
@Composable
private fun Filters(filter: String, ids: List<String>, onFilter: (String) -> Unit) {
    val categories = remember(ids) { Graph.core.presetCategories() }
    var open by remember { mutableStateOf(false) }
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val fixed = listOf(ALL to R.string.visualizer_all, FAVORITES to R.string.visualizer_favorites, SKIPPED to R.string.visualizer_skipped_filter)
        items(fixed) { (key, label) -> FilterChip(filter == key, { onFilter(key) }, { Text(stringResource(label)) }) }
        item {
            Box {
                FilterChip(
                    filter.startsWith(CATEGORY),
                    { open = true },
                    { Text(if (filter.startsWith(CATEGORY)) filter.removePrefix(CATEGORY) else stringResource(R.string.visualizer_category)) },
                    trailingIcon = { Icon(Icons.Default.ArrowDropDown, null) },
                )
                DropdownMenu(open, { open = false }) {
                    categories.forEach { c ->
                        DropdownMenuItem({ Text(c) }, {
                            onFilter(CATEGORY + c)
                            open = false
                        })
                    }
                }
            }
        }
    }
}

/** What a long press selected: add it to a list, make it favourites, skip it. */
@Composable
private fun Selection(selected: Set<String>, onAdd: () -> Unit, onClear: () -> Unit) {
    fun mark(change: (String) -> PresetChange) {
        Graph.presetLibrary.change(selected.map(change))
        onClear()
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClear) { Icon(Icons.Default.Close, stringResource(R.string.visualizer_clear_selection)) }
        Text(stringResource(R.string.visualizer_selected, selected.size), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
        IconButton(onAdd) { Icon(Icons.AutoMirrored.Filled.PlaylistAdd, stringResource(R.string.visualizer_add_to_list)) }
        IconButton({ mark { PresetChange.Favorite(it, true) } }) { Icon(Icons.Default.Star, stringResource(R.string.star)) }
        IconButton({ mark { PresetChange.Skip(it, true) } }) { Icon(Icons.Default.Block, stringResource(R.string.visualizer_skip)) }
    }
}

/** All lists with how many presets they play and in which order; a tap plays one, or opens one of the user's own. */
@Composable
private fun ListsTab(library: PresetLibrary, onEdit: (String) -> Unit) {
    val ids by Presets.ids.collectAsState()
    val scenesInAll by Graph.prefs.visualizerScenesInAll.flow.collectAsState()
    val categories = remember(ids) { Graph.core.presetCategories() }
    var naming by remember { mutableStateOf(false) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item {
            ListItem(
                modifier = Modifier.clickable { naming = true },
                headlineContent = { Text(stringResource(R.string.visualizer_new_list)) },
                leadingContent = { Icon(Icons.Default.Add, null) },
            )
        }
        items(listKeys(library, categories), key = { it }) { key ->
            val own = key.startsWith(LIST)
            val count = remember(library, ids, scenesInAll) { Graph.core.playablePresets(key, scenesInAll).size }
            val order = stringResource(if (library.shuffled(key)) R.string.visualizer_shuffled else R.string.visualizer_in_order)
            ListItem(
                modifier = Modifier.clickable { if (own) onEdit(key) else Graph.presetLibrary.change(PresetChange.Play(key)) },
                headlineContent = { Text(listLabel(key, library)) },
                supportingContent = { Text("${presetCount(count)} · $order") },
                leadingContent = if (library.playing == key) {
                    { Icon(Icons.Default.GraphicEq, stringResource(R.string.visualizer_on_screen), tint = MaterialTheme.colorScheme.primary) }
                } else {
                    null
                },
                trailingContent = if (own) {
                    { Icon(Icons.Default.Edit, stringResource(R.string.edit)) }
                } else {
                    null
                },
            )
        }
    }
    if (naming) {
        TextInputDialog(stringResource(R.string.visualizer_new_list), label = stringResource(R.string.name), onDismiss = { naming = false }) { name ->
            naming = false
            val id = System.currentTimeMillis().toString(36)
            Graph.presetLibrary.change(PresetChange.NewList(id, name))
            onEdit(LIST + id)
        }
    }
}

/** A list of the user's own: its order, playing it, renaming and deleting it, and its presets to drag or remove. */
@Composable
private fun ListEditor(key: String, library: PresetLibrary, playing: String?, onClose: () -> Unit) {
    val list = library.list(key) ?: return
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val reorder = rememberReorder(list.presets.size) { from, to -> Graph.presetLibrary.change(PresetChange.Move(key, from.toUInt(), to.toUInt())) }
    Row(Modifier.fillMaxWidth().padding(end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        OrderButtons(library.shuffled(key), Modifier.weight(1f)) { on -> Graph.presetLibrary.change(PresetChange.Shuffle(key, on)) }
        IconButton({ Graph.presetLibrary.change(PresetChange.Play(key)) }) {
            Icon(
                Icons.Default.PlayArrow,
                stringResource(R.string.play),
                tint = if (library.playing == key) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        IconButton({ renaming = true }) { Icon(Icons.Default.Edit, stringResource(R.string.rename)) }
        IconButton({ deleting = true }) { Icon(Icons.Default.Delete, stringResource(R.string.delete)) }
    }
    if (list.presets.isEmpty()) Empty(stringResource(R.string.visualizer_list_empty))
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        itemsIndexed(list.presets, key = { _, id -> id }) { i, id ->
            val moveUp = stringResource(R.string.move_up)
            val moveDown = stringResource(R.string.move_down)
            PresetRow(
                id,
                playing = id == playing,
                favorite = id in library.favorites,
                modifier = Modifier.reorderRow(reorder, i)
                    .semantics {
                        customActions = listOfNotNull(
                            CustomAccessibilityAction(moveUp) {
                                Graph.presetLibrary.change(PresetChange.Move(key, i.toUInt(), (i - 1).toUInt()))
                                true
                            }.takeIf { i > 0 },
                            CustomAccessibilityAction(moveDown) {
                                Graph.presetLibrary.change(PresetChange.Move(key, i.toUInt(), (i + 1).toUInt()))
                                true
                            }.takeIf { i < list.presets.size - 1 },
                        )
                    }
                    .clickable { Graph.core.visualizerShow(id) },
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton({ Graph.presetLibrary.change(PresetChange.Remove(key, id)) }) { Icon(Icons.Default.Close, stringResource(R.string.remove)) }
                    Icon(
                        Icons.Default.DragHandle,
                        stringResource(R.string.drag_to_move),
                        Modifier.padding(8.dp).dragHandle(reorder, id) { Graph.presetLibrary.state.value.list(key)?.presets?.indexOf(id) ?: -1 },
                    )
                }
            }
        }
    }
    if (renaming) {
        TextInputDialog(stringResource(R.string.rename), list.name, stringResource(R.string.name), { renaming = false }) { name ->
            renaming = false
            Graph.presetLibrary.change(PresetChange.Rename(key, name))
        }
    }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            text = { Text(stringResource(R.string.visualizer_delete_list, list.name)) },
            confirmButton = {
                TextButton({
                    deleting = false
                    Graph.presetLibrary.change(PresetChange.Delete(key))
                    onClose()
                }) { Text(stringResource(R.string.delete)) }
            },
            dismissButton = { TextButton({ deleting = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}
