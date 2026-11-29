// SPDX-License-Identifier: GPL-3.0-or-later

package com.ichi2.anki.timebudget

import android.content.Context
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.CheckBox
import android.widget.EditText
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.core.view.isVisible
import androidx.fragment.app.FragmentActivity
import com.ichi2.anki.CollectionManager.withCol
import com.ichi2.anki.R
import com.ichi2.anki.launchCatchingTask
import com.ichi2.anki.libanki.DeckId

/**
 * The time per top-level deck, with the limits shared by all enabled decks behind a toggle and
 * each deck's overrides behind its cog.
 * The Android counterpart of TimeBudgetDialog in qt/aqt/time_budget.py.
 *
 * @param onSaved called after the settings were saved, eg. to refresh the deck list
 */
fun FragmentActivity.showTimeBudgetDialog(onSaved: () -> Unit) {
    launchCatchingTask {
        val (settings, decks) =
            withCol {
                val topLevelDecks =
                    decks
                        .allNamesAndIds(skipEmptyDefault = true, includeFiltered = false)
                        .filter { "::" !in it.name }
                        .map { it.id to it.name }
                loadTimeBudgetSettings() to topLevelDecks
            }
        TimeBudgetDialog(this@showTimeBudgetDialog, settings, decks) { updated ->
            launchCatchingTask {
                withCol { saveTimeBudgetSettings(updated) }
                onSaved()
            }
        }.show()
    }
}

/** The widgets of one deck's row, which the cog and the Enabled tickbox both update. */
private class DeckRowViews(
    val enabled: CheckBox,
    val minutesLabel: TextView,
    val minutes: EditText,
    /** Shown in the minutes column instead when a week of times is set. */
    val minutesRange: TextView,
    val cog: ImageButton,
)

private class TimeBudgetDialog(
    private val context: Context,
    private val settings: TimeBudgetSettings,
    private val decks: List<Pair<DeckId, String>>,
    private val onSave: (TimeBudgetSettings) -> Unit,
) {
    private val padding = context.timeBudgetPadding
    private val rows = mutableMapOf<DeckId, DeckRowViews>()
    private lateinit var advanced: LinearLayout
    private lateinit var advancedToggle: TextView
    private lateinit var maxReviews: EditText
    private lateinit var minDr: EditText
    private lateinit var maxDr: EditText
    private lateinit var idealMin: EditText
    private lateinit var idealMax: EditText
    private lateinit var limitNewCards: CheckBox
    private lateinit var orderList: LinearLayout
    private val order = settings.order.toMutableList()

    /**
     * Each deck's overrides, edited in a dialog of their own. They are held here until this
     * dialog is accepted, so Cancel still discards them.
     */
    private val overrides =
        decks
            .associate { (did, _) -> did to (settings.decks[did]?.overrides ?: DeckOverrides()) }
            .toMutableMap()

    fun show() {
        val dialog =
            AlertDialog
                .Builder(context)
                .setTitle(R.string.time_budget_title)
                .setView(buildContent())
                .setPositiveButton(android.R.string.ok, null)
                .setNegativeButton(android.R.string.cancel, null)
                .create()
        dialog.setOnShowListener {
            // validate before closing
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val updated = settingsFromDialog() ?: return@setOnClickListener
                dialog.dismiss()
                onSave(updated)
            }
        }
        dialog.show()
    }

    private fun buildContent(): View {
        val content =
            context.column().apply {
                setPadding(padding, padding / 2, padding, 0)
            }
        content.addView(context.paragraph(context.getString(R.string.time_budget_intro)))

        if (decks.isEmpty()) {
            content.addView(context.paragraph(context.getString(R.string.time_budget_no_decks)))
        }
        for ((did, name) in decks) {
            content.addView(deckRow(did, name, settings.decks[did]))
        }

        advancedToggle =
            TextView(context).apply {
                setPadding(0, padding, 0, padding / 2)
                setTextColor(
                    context.obtainStyledAttributes(intArrayOf(android.R.attr.colorAccent)).let {
                        val colour = it.getColor(0, currentTextColor)
                        it.recycle()
                        colour
                    },
                )
                setOnClickListener { setAdvancedVisible(!advanced.isVisible) }
            }
        content.addView(advancedToggle)

        advanced = context.column()
        advanced.addView(context.paragraph(context.getString(R.string.time_budget_advanced_intro)))
        maxReviews = context.numberField(settings.maxReviewsPerCard)
        minDr = context.numberField(settings.minDr)
        maxDr = context.numberField(settings.maxDr)
        advanced.addView(
            context.labelledField(
                context.getString(R.string.time_budget_max_reviews),
                R.string.time_budget_help_max_reviews,
                maxReviews,
            ),
        )
        advanced.addView(
            context.labelledField(context.getString(R.string.time_budget_min_dr), R.string.time_budget_help_min_dr, minDr),
        )
        advanced.addView(
            context.labelledField(context.getString(R.string.time_budget_max_dr), R.string.time_budget_help_max_dr, maxDr),
        )
        idealMin = context.numberField(settings.idealMin)
        idealMax = context.numberField(settings.idealMax)
        advanced.addView(
            context.labelledField(
                context.getString(R.string.time_budget_ideal_min),
                R.string.time_budget_help_ideal_min,
                idealMin,
            ),
        )
        advanced.addView(
            context.labelledField(
                context.getString(R.string.time_budget_ideal_max),
                R.string.time_budget_help_ideal_max,
                idealMax,
            ),
        )
        limitNewCards =
            CheckBox(context).apply {
                setText(R.string.time_budget_limit_new_cards)
                isChecked = settings.limitNewCards
            }
        advanced.addView(limitNewCards)
        advanced.addView(context.helpText(R.string.time_budget_help_limit_new_cards))

        advanced.addView(
            context.paragraph(context.getString(R.string.time_budget_order)).apply {
                setPadding(0, padding, 0, 0)
                setTypeface(typeface, android.graphics.Typeface.BOLD)
            },
        )
        advanced.addView(context.helpText(R.string.time_budget_order_help))
        orderList = context.column()
        advanced.addView(orderList)
        fillOrderList(context, orderList, order) { renderOrder() }
        content.addView(advanced)
        setAdvancedVisible(false)

        return ScrollView(context).apply { addView(content) }
    }

    private fun deckRow(
        did: DeckId,
        name: String,
        deck: DeckBudget?,
    ): View {
        val row = context.row()
        val enabled =
            CheckBox(context).apply {
                text = name
                isChecked = deck != null && deck.enabled
                contentDescription = context.getString(R.string.time_budget_enabled) + ": " + name
            }
        val minutes =
            context.numberField((deck ?: DeckBudget()).minutes).apply {
                contentDescription = context.getString(R.string.time_budget_minutes) + ": " + name
            }
        val minutesLabel = context.helpText(R.string.time_budget_minutes)
        val minutesRange = context.paragraph("").apply { alpha = FADED_ALPHA }
        val cog =
            context.iconButton(
                R.drawable.ic_settings_black,
                context.getString(R.string.time_budget_overrides_open, name),
            ) { showOverrides(did, name) }

        rows[did] = DeckRowViews(enabled, minutesLabel, minutes, minutesRange, cog)
        enabled.setOnCheckedChangeListener { _, _ -> updateRow(did) }

        row.addView(enabled, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        row.addView(minutesLabel, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        row.addView(minutes, LinearLayout.LayoutParams(context.numberFieldWidth, WRAP_CONTENT))
        row.addView(minutesRange, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        row.addView(cog, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        updateRow(did)
        return row
    }

    /**
     * Fades a deck that is not enabled and hides its settings, and shows its time as a range
     * when a week of times replaces the single daily one.
     */
    private fun updateRow(did: DeckId) {
        val row = rows.getValue(did)
        val checked = row.enabled.isChecked
        val span = overrides.getValue(did).minutesRange()
        // unticked rows are faded, and time only applies to enabled decks
        row.enabled.alpha = if (checked) 1f else DISABLED_ROW_ALPHA
        row.minutesLabel.isVisible = checked
        row.minutes.isVisible = checked && span == null
        row.minutesRange.isVisible = checked && span != null
        if (span != null) {
            val (low, high) = span
            row.minutesRange.text =
                if (low == high) {
                    low.toString()
                } else {
                    context.getString(R.string.time_budget_minutes_range, low, high)
                }
        }
        // overrides only apply to a deck with a budget, so the cog goes with the rest of the
        // row's settings, and only stands out for a deck that overrides something
        row.cog.isVisible = checked
        row.cog.alpha = if (overrides.getValue(did).anySet()) 1f else FADED_ALPHA
    }

    /**
     * The shared settings as they stand, which the decks that do not override them follow. A
     * field that does not hold a number keeps its saved value until it is validated on OK.
     */
    private fun sharedFromDialog() =
        TimeBudgetSettings(
            maxReviewsPerCard = maxReviews.intOr(settings.maxReviewsPerCard, 1, MAX_REVIEWS_LIMIT),
            minDr = minDr.intOr(settings.minDr, 1, MIN_DR_LIMIT),
            maxDr = maxDr.intOr(settings.maxDr, 1, MAX_DR_LIMIT),
            idealMin = idealMin.intOr(settings.idealMin, 1, IDEAL_MIN_LIMIT),
            idealMax = idealMax.intOr(settings.idealMax, 1, IDEAL_MAX_LIMIT),
            order = CardGroup.completeOrder(order),
            limitNewCards = limitNewCards.isChecked,
        )

    /** The deck's single daily time, which seeds the week's times until they are set. */
    private fun minutesOf(did: DeckId) =
        rows
            .getValue(did)
            .minutes
            .intOr(settings.decks[did]?.minutes ?: DEFAULT_MINUTES, 1, MAX_MINUTES)

    private fun showOverrides(
        did: DeckId,
        name: String,
        flagBand: RetentionBand? = null,
    ) {
        showDeckOverridesDialog(
            context = context,
            deckName = name,
            overrides = overrides.getValue(did),
            shared = sharedFromDialog(),
            minutes = minutesOf(did),
            flagBand = flagBand,
        ) { updated ->
            overrides[did] = updated
            updateRow(did)
        }
    }

    // the return type is explicit because the body refers to this function again
    private fun renderOrder(): Unit = fillOrderList(context, orderList, order) { renderOrder() }

    private fun setAdvancedVisible(visible: Boolean) {
        advanced.isVisible = visible
        advancedToggle.setText(if (visible) R.string.time_budget_hide_advanced else R.string.time_budget_show_advanced)
    }

    /** Updated settings, or null if invalid. Settings of decks that are not shown are kept. */
    private fun settingsFromDialog(): TimeBudgetSettings? {
        val updatedDecks = settings.decks.toMutableMap()
        for ((did, _) in decks) {
            val row = rows.getValue(did)
            val enabled = row.enabled.isChecked
            val minutes =
                if (enabled && row.minutes.isVisible) {
                    row.minutes.intIn(context.getString(R.string.time_budget_minutes), 1, MAX_MINUTES) ?: return null
                } else {
                    // hidden: keep what was there, if it was valid
                    minutesOf(did)
                }
            if (enabled || did in updatedDecks) {
                updatedDecks[did] =
                    DeckBudget(
                        enabled = enabled,
                        minutes = minutes,
                        overrides = overrides.getValue(did),
                    )
            }
        }

        fun advancedField(
            field: EditText,
            label: Int,
            min: Int,
            max: Int,
        ): Int? {
            val value = field.intIn(context.getString(label), min, max)
            if (value == null) setAdvancedVisible(true)
            return value
        }
        val maxReviewsValue = advancedField(maxReviews, R.string.time_budget_max_reviews, 1, MAX_REVIEWS_LIMIT) ?: return null
        val minDrValue = advancedField(minDr, R.string.time_budget_min_dr, 1, MIN_DR_LIMIT) ?: return null
        val maxDrValue = advancedField(maxDr, R.string.time_budget_max_dr, 1, MAX_DR_LIMIT) ?: return null
        val idealMinValue = advancedField(idealMin, R.string.time_budget_ideal_min, 1, IDEAL_MIN_LIMIT) ?: return null
        val idealMaxValue = advancedField(idealMax, R.string.time_budget_ideal_max, 1, IDEAL_MAX_LIMIT) ?: return null

        /** Flags the low end of a band whose ends are the wrong way round. */
        fun bandInOrder(
            low: Int,
            high: Int,
            lowField: EditText,
            message: Int,
        ): Boolean {
            if (low <= high) return true
            setAdvancedVisible(true)
            lowField.error = context.getString(message)
            lowField.requestFocus()
            return false
        }
        if (!bandInOrder(minDrValue, maxDrValue, minDr, R.string.time_budget_min_above_max)) {
            return null
        }
        if (!bandInOrder(idealMinValue, idealMaxValue, idealMin, R.string.time_budget_ideal_min_above_max)) {
            return null
        }
        // a deck that overrides only one end of a band can fall foul of a later change to the
        // shared one
        for ((did, name) in decks) {
            val deck = overrides.getValue(did)
            val clash =
                when {
                    (deck.minDr ?: minDrValue) > (deck.maxDr ?: maxDrValue) -> RetentionBand.DR
                    (deck.idealMin ?: idealMinValue) > (deck.idealMax ?: idealMaxValue) -> RetentionBand.IDEAL
                    else -> null
                }
            if (clash != null) {
                showOverrides(did, name, flagBand = clash)
                return null
            }
        }
        return TimeBudgetSettings(
            decks = updatedDecks,
            maxReviewsPerCard = maxReviewsValue,
            minDr = minDrValue,
            maxDr = maxDrValue,
            idealMin = idealMinValue,
            idealMax = idealMaxValue,
            order = CardGroup.completeOrder(order),
            limitNewCards = limitNewCards.isChecked,
        )
    }
}

/** A retention band of two ends that must stay in order. */
internal enum class RetentionBand {
    /** The recall range cards are drawn from: Minimum and Maximum DR. */
    DR,

    /** The range retention is meant to sit in: Ideal min and Ideal max. */
    IDEAL,
}

internal val CardGroup.label: Int
    get() =
        when (this) {
            CardGroup.FIRST_REVIEW -> R.string.time_budget_first_review
            CardGroup.NEW_CARDS -> R.string.time_budget_new_cards
            CardGroup.RE_REVIEW -> R.string.time_budget_re_review
        }

/**
 * Fills [into] with [order], each group with the buttons that move it. [onChanged] is called
 * after a move, to render the new order.
 *
 * @param enabled while false the buttons are shown but cannot be used, as for a deck that does
 *   not override the order
 */
internal fun fillOrderList(
    context: Context,
    into: LinearLayout,
    order: MutableList<CardGroup>,
    enabled: Boolean = true,
    onChanged: () -> Unit,
) {
    into.removeAllViews()
    order.forEachIndexed { index, group ->
        val row = context.row()
        row.addView(
            context.paragraph("${index + 1}. ${context.getString(group.label)}").apply {
                alpha = if (enabled) 1f else FADED_ALPHA
            },
            LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f),
        )
        row.addView(
            context.iconButton(
                R.drawable.ic_expand_less_black_24dp,
                context.getString(R.string.time_budget_move_up),
                enabled = enabled && index > 0,
            ) {
                order.add(index - 1, order.removeAt(index))
                onChanged()
            },
        )
        row.addView(
            context.iconButton(
                R.drawable.ic_expand_more_black_24dp_xml,
                context.getString(R.string.time_budget_move_down),
                enabled = enabled && index < order.lastIndex,
            ) {
                order.add(index + 1, order.removeAt(index))
                onChanged()
            },
        )
        into.addView(row)
    }
}
