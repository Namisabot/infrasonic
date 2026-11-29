// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

/*
 * The visualizer knows a preset by its id: the path in the collection, such as `Fractal/Name.milk`, so that it stays
 * the same across updates of the collection; the visualizer's own scenes are `builtin:…`. The core names and sorts
 * them (presetName, presetCategory).
 */
const val OSCILLOSCOPE = "builtin:oscilloscope"
const val WATERFALL = "builtin:waterfall"
