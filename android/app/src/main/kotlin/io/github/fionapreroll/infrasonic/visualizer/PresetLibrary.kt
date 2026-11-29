// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import android.util.Log
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.PresetChange
import io.github.fionapreroll.infrasonic.core.PresetLibrary
import io.github.fionapreroll.infrasonic.core.PresetList
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/*
 * The lists the visualizer can play from, by key, as crates/visualizer/src/library.rs names them: all presets, the
 * favourites, the visualizer's own scenes, a category of the collection ("category:Fractal") or a list of the user's
 * own ("list:<id>"); the skipped presets only for the preset browser.
 */
const val ALL = "all"
const val FAVORITES = "favorites"
const val SKIPPED = "skipped"
const val BUILTIN = "builtin"
const val CATEGORY = "category:"
const val LIST = "list:"

/** Whether the list [key] plays shuffled. */
fun PresetLibrary.shuffled(key: String): Boolean = key !in inOrder

/** The user's own list [key] ("list:<id>"). */
fun PresetLibrary.list(key: String): PresetList? = lists.firstOrNull { LIST + it.id == key }

/**
 * The preset library, which the core keeps (crates/ffi/src/presets.rs): a change goes to [state] at once and to the
 * library's file off the main thread.
 */
class PresetLibraryStore(private val core: Infrasonic, private val scope: CoroutineScope) {
    private val _state = MutableStateFlow(core.presetLibrary())
    val state: StateFlow<PresetLibrary> = _state.asStateFlow()
    private val saving = Mutex()

    fun change(vararg changes: PresetChange) = change(changes.toList())

    fun change(changes: List<PresetChange>) {
        _state.value = core.changePresetLibrary(changes)
        scope.launch(Dispatchers.IO) {
            saving.withLock {
                runCatching { core.savePresetLibrary() }.onFailure { Log.w("infrasonic", "cannot save the preset lists", it) }
            }
        }
    }
}
