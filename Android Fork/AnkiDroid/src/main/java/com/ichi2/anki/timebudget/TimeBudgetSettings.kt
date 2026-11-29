// SPDX-License-Identifier: GPL-3.0-or-later

package com.ichi2.anki.timebudget

import com.ichi2.anki.libanki.Collection
import com.ichi2.anki.libanki.DeckId
import org.json.JSONArray
import org.json.JSONObject

/**
 * RWKV-Instant time budgets.
 *
 * A deck with a time budget (and its subdecks) is studied by predicted recall instead of due
 * date. The study queue itself is built by the backend (rslib/src/scheduler/time_budget); this
 * file only reads and writes the settings, which live in the collection config under
 * [CONFIG_KEY] and so sync with the desktop app. Keep the format in step with
 * qt/aqt/time_budget.py.
 */
const val CONFIG_KEY = "rwkvTimeBudget"

const val DEFAULT_MINUTES = 30
const val DEFAULT_MAX_REVIEWS_PER_CARD = 3
const val DEFAULT_MIN_DR = 60
const val DEFAULT_MAX_DR = 95
const val DEFAULT_IDEAL_MIN = 80
const val DEFAULT_IDEAL_MAX = 90

/** Days of the week a deck can set its own time for, Monday first. */
const val WEEKDAYS = 7

// The ranges the dialogs accept, matching qt/aqt/time_budget.py. Every setting starts at 1.
const val MAX_MINUTES = 24 * 60
const val MAX_REVIEWS_LIMIT = 99
const val MIN_DR_LIMIT = 99
const val MAX_DR_LIMIT = 100
const val IDEAL_MIN_LIMIT = 99
const val IDEAL_MAX_LIMIT = 100

/** Groups of cards a session draws from; see CardGroup in rslib/src/scheduler/time_budget. */
enum class CardGroup(
    val key: String,
) {
    FIRST_REVIEW("firstReview"),
    NEW_CARDS("new"),
    RE_REVIEW("reReview"),
    ;

    companion object {
        val DEFAULT_ORDER = listOf(FIRST_REVIEW, NEW_CARDS, RE_REVIEW)

        fun fromKey(key: String): CardGroup? = entries.firstOrNull { it.key == key }

        /** Each known group once: [order] first, then the rest in the default order. */
        fun completeOrder(order: List<CardGroup>): List<CardGroup> = (order + DEFAULT_ORDER).distinct()
    }
}

/**
 * What one deck uses in place of the shared settings.
 *
 * An unset (null) field follows the shared setting. Keep the format in step with
 * `DeckOverrides` in qt/aqt/time_budget.py and in rslib/src/scheduler/time_budget.
 *
 * @param unknown keys a newer version of the fork wrote that this one does not know, kept
 *   verbatim so saving here does not drop them
 */
data class DeckOverrides(
    val maxReviewsPerCard: Int? = null,
    val minDr: Int? = null,
    val maxDr: Int? = null,
    val idealMin: Int? = null,
    val idealMax: Int? = null,
    val limitNewCards: Boolean? = null,
    /** Which group of cards this deck shows first. */
    val order: List<CardGroup>? = null,
    /**
     * Study time for each day of the week, Monday first, in place of the deck's single daily
     * time, which stays as the fallback for a day this does not cover.
     */
    val weekdayMinutes: List<Int>? = null,
    val unknown: String? = null,
) {
    /** Whether the deck replaces any of the shared settings. */
    fun anySet(): Boolean =
        maxReviewsPerCard != null ||
            minDr != null ||
            maxDr != null ||
            idealMin != null ||
            idealMax != null ||
            limitNewCards != null ||
            order != null ||
            weekdayMinutes != null

    /** Nothing to write: the deck follows every shared setting and kept no unknown keys. */
    fun isEmpty(): Boolean = !anySet() && unknown == null

    /** The least and most time any day of the week is given. */
    fun minutesRange(): Pair<Int, Int>? =
        weekdayMinutes
            ?.takeIf { it.isNotEmpty() }
            ?.let { it.min() to it.max() }

    /**
     * Only the settings that are set, so an unset one keeps following the shared setting even
     * in a version that does not know it.
     */
    fun toJson(): JSONObject {
        val out = unknown?.let { JSONObject(it) } ?: JSONObject()
        maxReviewsPerCard?.let { out.put("maxReviewsPerCard", it) }
        minDr?.let { out.put("minDr", it) }
        maxDr?.let { out.put("maxDr", it) }
        idealMin?.let { out.put("idealMin", it) }
        idealMax?.let { out.put("idealMax", it) }
        limitNewCards?.let { out.put("limitNewCards", it) }
        order?.let { groups -> out.put("order", JSONArray(groups.map { it.key })) }
        weekdayMinutes?.let { out.put("weekdayMinutes", JSONArray(it)) }
        return out
    }

    companion object {
        private val KNOWN_KEYS =
            listOf(
                "maxReviewsPerCard",
                "minDr",
                "maxDr",
                "idealMin",
                "idealMax",
                "limitNewCards",
                "order",
                "weekdayMinutes",
            )

        fun fromJson(data: JSONObject): DeckOverrides {
            val unknown = JSONObject(data.toString())
            for (key in KNOWN_KEYS) {
                unknown.remove(key)
            }
            return DeckOverrides(
                maxReviewsPerCard = data.optIntOrNull("maxReviewsPerCard"),
                minDr = data.optIntOrNull("minDr"),
                maxDr = data.optIntOrNull("maxDr"),
                idealMin = data.optIntOrNull("idealMin"),
                idealMax = data.optIntOrNull("idealMax"),
                limitNewCards = if (data.isNull("limitNewCards")) null else data.optBoolean("limitNewCards"),
                order =
                    data.optJSONArray("order")?.let { array ->
                        CardGroup.completeOrder(
                            (0 until array.length()).mapNotNull { CardGroup.fromKey(array.optString(it)) },
                        )
                    },
                weekdayMinutes = data.optJSONArray("weekdayMinutes")?.let { array -> parseWeekdayMinutes(array) },
                unknown = unknown.takeIf { it.length() > 0 }?.toString(),
            )
        }

        /** The times for the week, or null if any of them is not a number. */
        private fun parseWeekdayMinutes(array: JSONArray): List<Int>? {
            val minutes = mutableListOf<Int>()
            for (index in 0 until minOf(array.length(), WEEKDAYS)) {
                minutes.add(array.optIntOrNull(index) ?: return null)
            }
            return minutes
        }
    }
}

/** The number at [key], or null if it is missing or not a number. */
private fun JSONObject.optIntOrNull(key: String): Int? = asInt(opt(key))

/** The number at [index], or null if it is missing or not a number. */
private fun JSONArray.optIntOrNull(index: Int): Int? = asInt(opt(index))

private fun asInt(value: Any?): Int? =
    when (value) {
        is Number -> value.toInt()
        is String -> value.trim().toIntOrNull()
        else -> null
    }

data class DeckBudget(
    val enabled: Boolean = true,
    val minutes: Int = DEFAULT_MINUTES,
    /** The settings this deck uses in place of the shared ones. */
    val overrides: DeckOverrides = DeckOverrides(),
)

/** The time per deck, and the limits shared by all enabled decks. */
data class TimeBudgetSettings(
    val decks: Map<DeckId, DeckBudget> = emptyMap(),
    val maxReviewsPerCard: Int = DEFAULT_MAX_REVIEWS_PER_CARD,
    val minDr: Int = DEFAULT_MIN_DR,
    val maxDr: Int = DEFAULT_MAX_DR,
    /**
     * The band inside [minDr], [maxDr] that retention is meant to sit in, shaded on the
     * Retention Over Time graph. Does not affect which cards a session shows.
     */
    val idealMin: Int = DEFAULT_IDEAL_MIN,
    val idealMax: Int = DEFAULT_IDEAL_MAX,
    val order: List<CardGroup> = CardGroup.DEFAULT_ORDER,
    /** Stop new cards at the daily new card limits of the deck and its subdecks. */
    val limitNewCards: Boolean = true,
) {
    /**
     * Writes these settings into [original], so keys this version does not know about (eg.
     * added by a newer desktop version) are kept.
     */
    fun toJson(original: JSONObject = JSONObject()): JSONObject {
        val decksJson = JSONObject()
        for ((did, deck) in decks) {
            val deckJson = JSONObject().put("enabled", deck.enabled).put("minutes", deck.minutes)
            // left out entirely when the deck follows every shared setting
            if (!deck.overrides.isEmpty()) {
                deckJson.put("overrides", deck.overrides.toJson())
            }
            decksJson.put(did.toString(), deckJson)
        }
        return JSONObject(original.toString())
            .put("decks", decksJson)
            .put("maxReviewsPerCard", maxReviewsPerCard)
            .put("minDr", minDr)
            .put("maxDr", maxDr)
            .put("idealMin", idealMin)
            .put("idealMax", idealMax)
            .put("order", JSONArray(order.map { it.key }))
            .put("limitNewCards", limitNewCards)
    }

    companion object {
        fun fromJson(data: JSONObject): TimeBudgetSettings {
            val decks = mutableMapOf<DeckId, DeckBudget>()
            data.optJSONObject("decks")?.let { decksJson ->
                for (key in decksJson.keys()) {
                    val did = key.toLongOrNull() ?: continue
                    val deck = decksJson.optJSONObject(key) ?: continue
                    decks[did] =
                        DeckBudget(
                            enabled = deck.optBoolean("enabled", true),
                            minutes = deck.optInt("minutes", DEFAULT_MINUTES),
                            overrides = DeckOverrides.fromJson(deck.optJSONObject("overrides") ?: JSONObject()),
                        )
                }
            }
            val order =
                data.optJSONArray("order")?.let { array ->
                    (0 until array.length()).mapNotNull { CardGroup.fromKey(array.optString(it)) }
                } ?: emptyList()
            return TimeBudgetSettings(
                decks = decks,
                maxReviewsPerCard = data.optInt("maxReviewsPerCard", DEFAULT_MAX_REVIEWS_PER_CARD),
                minDr = data.optInt("minDr", DEFAULT_MIN_DR),
                maxDr = data.optInt("maxDr", DEFAULT_MAX_DR),
                idealMin = data.optInt("idealMin", DEFAULT_IDEAL_MIN),
                idealMax = data.optInt("idealMax", DEFAULT_IDEAL_MAX),
                order = CardGroup.completeOrder(order),
                limitNewCards = data.optBoolean("limitNewCards", true),
            )
        }
    }
}

fun Collection.timeBudgetSettingsJson(): JSONObject = config.getObject(CONFIG_KEY, JSONObject())

fun Collection.loadTimeBudgetSettings(): TimeBudgetSettings = TimeBudgetSettings.fromJson(timeBudgetSettingsJson())

fun Collection.saveTimeBudgetSettings(settings: TimeBudgetSettings) {
    config.set(CONFIG_KEY, settings.toJson(timeBudgetSettingsJson()))
}
