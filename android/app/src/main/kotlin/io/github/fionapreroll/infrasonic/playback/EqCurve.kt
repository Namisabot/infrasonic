// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.playback

/** Center frequencies of the core's bands in Hz (BANDS in crates/engine/src/eq.rs, whose curve equalizerResponse gives). */
val EQ_FREQS = doubleArrayOf(31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0)

/**
 * The three tone controls (bass, mids, treble): each moves a group of bands, the bands in the
 * middle of its range the most. The groups do not overlap, so turning one control never moves
 * another. A control shows the level that its bands have together, so it also reads presets
 * and bands set by hand, and turning it keeps the shape of the bands it moves.
 */
enum class Tone(private val weights: FloatArray) {
    Bass(floatArrayOf(1f, 1f, 0.8f, 0.45f, 0f, 0f, 0f, 0f, 0f, 0f)),
    Mid(floatArrayOf(0f, 0f, 0f, 0f, 0.7f, 1f, 0.7f, 0f, 0f, 0f)),
    Treble(floatArrayOf(0f, 0f, 0f, 0f, 0f, 0f, 0f, 0.6f, 1f, 1f)),
    ;

    private val norm = weights.sumOf { (it * it).toDouble() }.toFloat()

    /** The bands this control moves. */
    val bands: IntRange = weights.indexOfFirst { it > 0f }..weights.indexOfLast { it > 0f }

    /** How much this control moves [band] (0 to 1). */
    fun weight(band: Int): Float = weights.getOrElse(band) { 0f }

    /** The level of this control for [gains], within ±[EQ_MAX_DB]. */
    fun level(gains: List<Float>): Float {
        var s = 0f
        for (i in weights.indices) s += weights[i] * gains.getOrElse(i) { 0f }
        return (s / norm).coerceIn(-EQ_MAX_DB, EQ_MAX_DB)
    }

    /** [start] with this control turned by [delta] dB. */
    fun turn(start: List<Float>, delta: Float): List<Float> =
        List(EQ_BANDS) { i -> (start.getOrElse(i) { 0f } + delta * weight(i)).coerceIn(-EQ_MAX_DB, EQ_MAX_DB) }
}
