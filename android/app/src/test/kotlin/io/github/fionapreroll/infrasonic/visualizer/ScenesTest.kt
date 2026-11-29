// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.core.CoverColours
import io.github.fionapreroll.infrasonic.core.VisualizerScheme
import io.github.fionapreroll.infrasonic.ui.screens.frequencyAt
import org.junit.Assert.assertEquals
import org.junit.Test

class ScenesTest {
    @Test
    fun theCoverSchemeIsGrayUntilTheCoverIsKnown() {
        assertEquals(VisualizerScheme.Gray, SceneScheme.Cover.toCore(null))
        assertEquals(VisualizerScheme.Cover(0x102030u, 0xF0E0D0u), SceneScheme.Cover.toCore(CoverColours(0x102030u, 0xF0E0D0u)))
        assertEquals(VisualizerScheme.Magma, SceneScheme.Magma.toCore(null))
    }

    @Test
    fun theWaterfallsLabelsSitOnALogarithmicScale() {
        assertEquals(0f, frequencyAt(20), 1e-6f)
        assertEquals(1f, frequencyAt(20_000), 1e-6f)
        assertEquals(1f / 3, frequencyAt(200), 1e-6f)
    }
}
