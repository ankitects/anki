// SPDX-License-Identifier: GPL-3.0-or-later

package com.ichi2.anki.timebudget

import android.content.Context
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import com.ichi2.anki.R
import java.text.DateFormatSymbols
import java.util.Calendar

/**
 * What one deck uses in place of the shared settings. The Android counterpart of
 * DeckOverridesPage in qt/aqt/time_budget.py, which shows it in place of the deck list.
 *
 * Each setting has a tickbox; unticked, the field shows the shared value it follows, greyed
 * out. Nothing is saved here: [onBack] hands the chosen overrides back to the time budget
 * dialog, which holds them until it is itself accepted.
 *
 * @param shared the shared settings as they stand in the time budget dialog
 * @param minutes the deck's single daily time, which seeds the week's times until they are set
 * @param flagMinAboveMax open with the minimum DR flagged, for a deck whose band no longer fits
 *   the shared one
 */
internal fun showDeckOverridesDialog(
    context: Context,
    deckName: String,
    overrides: DeckOverrides,
    shared: TimeBudgetSettings,
    minutes: Int,
    flagMinAboveMax: Boolean = false,
    onBack: (DeckOverrides) -> Unit,
) {
    val page = DeckOverridesPage(context, overrides, shared, minutes)
    val dialog =
        AlertDialog
            .Builder(context)
            .setTitle(context.getString(R.string.time_budget_overrides_for, deckName))
            .setView(page.content())
            .setPositiveButton(R.string.time_budget_overrides_back, null)
            // the desktop page has no Cancel, but dismissing a dialog has to mean something:
            // discarding this deck's edits, which the time budget dialog has not been told of
            .setNegativeButton(android.R.string.cancel, null)
            .create()
    dialog.setOnShowListener {
        // validate before closing
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val updated = page.overridesFromPage() ?: return@setOnClickListener
            dialog.dismiss()
            onBack(updated)
        }
        if (flagMinAboveMax) page.flagMinAboveMax()
    }
    dialog.show()
}

/** One overridable number: the tickbox that turns it on, and the field holding its value. */
private class OverrideRow(
    val override: CheckBox,
    val field: EditText,
    val view: View,
)

/** A validated setting, whose [value] is null while the deck does not override it. */
private class Validated(
    val value: Int?,
)

private class DeckOverridesPage(
    private val context: Context,
    private val overrides: DeckOverrides,
    private val shared: TimeBudgetSettings,
    private val minutes: Int,
) {
    private val padding = context.timeBudgetPadding
    private lateinit var maxReviews: OverrideRow
    private lateinit var minDr: OverrideRow
    private lateinit var maxDr: OverrideRow
    private lateinit var overrideLimitNewCards: CheckBox
    private lateinit var limitNewCards: CheckBox
    private lateinit var overrideOrder: CheckBox
    private lateinit var orderList: LinearLayout
    private lateinit var overrideWeekdayMinutes: CheckBox
    private val weekdayFields = mutableListOf<EditText>()
    private val order = CardGroup.completeOrder(overrides.order ?: shared.order).toMutableList()

    fun content(): View {
        val content =
            context.column().apply {
                setPadding(padding, padding / 2, padding, 0)
            }
        content.addView(context.paragraph(context.getString(R.string.time_budget_overrides_intro)))

        maxReviews =
            numberRow(
                R.string.time_budget_max_reviews,
                R.string.time_budget_help_max_reviews,
                overrides.maxReviewsPerCard,
                shared.maxReviewsPerCard,
                MAX_REVIEWS_LIMIT,
            )
        minDr =
            numberRow(
                R.string.time_budget_min_dr,
                R.string.time_budget_help_min_dr,
                overrides.minDr,
                shared.minDr,
                MIN_DR_LIMIT,
            )
        maxDr =
            numberRow(
                R.string.time_budget_max_dr,
                R.string.time_budget_help_max_dr,
                overrides.maxDr,
                shared.maxDr,
                MAX_DR_LIMIT,
            )
        for (setting in listOf(maxReviews, minDr, maxDr)) {
            content.addView(setting.view)
        }

        // the tickbox carries the setting's name, and the checkbox beside it holds its value
        overrideLimitNewCards =
            CheckBox(context).apply {
                setText(R.string.time_budget_limit_new_cards)
                isChecked = overrides.limitNewCards != null
            }
        limitNewCards =
            CheckBox(context).apply {
                isChecked = overrides.limitNewCards ?: shared.limitNewCards
                contentDescription = context.getString(R.string.time_budget_limit_new_cards)
            }
        val limitRow = context.row()
        limitRow.addView(overrideLimitNewCards, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        limitRow.addView(limitNewCards, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        content.addView(limitRow)
        content.addView(context.helpText(R.string.time_budget_help_limit_new_cards))
        follow(overrideLimitNewCards) { ticked -> fade(ticked, limitNewCards) }

        // an order of its own, moved with the same buttons as the shared one
        overrideOrder =
            CheckBox(context).apply {
                setText(R.string.time_budget_order)
                isChecked = overrides.order != null
            }
        content.addView(overrideOrder)
        content.addView(context.helpText(R.string.time_budget_order_help))
        orderList = context.column()
        content.addView(orderList)
        follow(overrideOrder) { renderOrder() }

        // a time of its own for each day of the week, in place of the deck's single daily time
        overrideWeekdayMinutes =
            CheckBox(context).apply {
                setText(R.string.time_budget_weekday_minutes)
                isChecked = overrides.weekdayMinutes != null
            }
        content.addView(overrideWeekdayMinutes)
        content.addView(context.helpText(R.string.time_budget_help_weekday_minutes))
        val days = context.column()
        val set = overrides.weekdayMinutes ?: emptyList()
        for (day in 0 until WEEKDAYS) {
            val field = context.numberField(set.getOrElse(day) { minutes })
            weekdayFields.add(field)
            days.addView(context.labelledField(dayName(day), null, field))
        }
        content.addView(days)
        follow(overrideWeekdayMinutes) { ticked -> fade(ticked, *weekdayFields.toTypedArray()) }

        return ScrollView(context).apply { addView(content) }
    }

    /** Runs [onTicked] now and whenever [box] is ticked or unticked. */
    private fun follow(
        box: CheckBox,
        onTicked: (Boolean) -> Unit,
    ) {
        onTicked(box.isChecked)
        box.setOnCheckedChangeListener { _, checked -> onTicked(checked) }
    }

    /** Greys out the widgets of a setting the deck does not override. */
    private fun fade(
        ticked: Boolean,
        vararg widgets: View,
    ) {
        for (widget in widgets) {
            widget.isEnabled = ticked
            widget.alpha = if (ticked) 1f else FADED_ALPHA
        }
    }

    /** A setting the deck may override, shown with the shared value until it does. */
    private fun numberRow(
        @StringRes label: Int,
        @StringRes help: Int,
        value: Int?,
        sharedValue: Int,
        max: Int,
    ): OverrideRow {
        val override =
            CheckBox(context).apply {
                setText(label)
                isChecked = value != null
            }
        val field =
            context.numberField((value ?: sharedValue).coerceIn(1, max)).apply {
                contentDescription = context.getString(label)
            }
        val column = context.column()
        val row = context.row()
        row.addView(override, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        row.addView(field, LinearLayout.LayoutParams(context.numberFieldWidth, WRAP_CONTENT))
        column.addView(row)
        column.addView(context.helpText(help))
        follow(override) { ticked -> fade(ticked, field) }
        return OverrideRow(override, field, column)
    }

    // the return type is explicit because the body refers to this function again
    private fun renderOrder(): Unit = fillOrderList(context, orderList, order, enabled = overrideOrder.isChecked) { renderOrder() }

    /** The short name of a day of the week, 0 being Monday as in the backend. */
    private fun dayName(day: Int): String {
        // shortWeekdays is indexed by Calendar.SUNDAY..SATURDAY (1..7), with 0 unused
        val weekdays = DateFormatSymbols.getInstance().shortWeekdays
        val index = if (day == WEEKDAYS - 1) Calendar.SUNDAY else day + Calendar.MONDAY
        return weekdays.getOrNull(index)?.takeIf { it.isNotEmpty() } ?: (day + 1).toString()
    }

    /**
     * Flags the end of the retention band this deck overrides, which does not fit the other
     * end: the deck's own, or the shared one it still follows.
     */
    fun flagMinAboveMax() {
        val setting = if (minDr.override.isChecked) minDr else maxDr
        setting.field.error = context.getString(R.string.time_budget_min_above_max)
        setting.field.requestFocus()
    }

    /** The chosen overrides, or null after flagging a field that does not hold a valid value. */
    fun overridesFromPage(): DeckOverrides? {
        val maxReviewsValue = validate(maxReviews, R.string.time_budget_max_reviews, MAX_REVIEWS_LIMIT) ?: return null
        val minDrValue = validate(minDr, R.string.time_budget_min_dr, MIN_DR_LIMIT) ?: return null
        val maxDrValue = validate(maxDr, R.string.time_budget_max_dr, MAX_DR_LIMIT) ?: return null
        // the end the deck does not override is the shared one
        if ((minDrValue.value ?: shared.minDr) > (maxDrValue.value ?: shared.maxDr)) {
            flagMinAboveMax()
            return null
        }
        var week: List<Int>? = null
        if (overrideWeekdayMinutes.isChecked) {
            val times = mutableListOf<Int>()
            for ((day, field) in weekdayFields.withIndex()) {
                times.add(field.intIn(dayName(day), 1, MAX_MINUTES) ?: return null)
            }
            week = times
        }
        return DeckOverrides(
            maxReviewsPerCard = maxReviewsValue.value,
            minDr = minDrValue.value,
            maxDr = maxDrValue.value,
            limitNewCards = if (overrideLimitNewCards.isChecked) limitNewCards.isChecked else null,
            order = if (overrideOrder.isChecked) CardGroup.completeOrder(order) else null,
            weekdayMinutes = week,
            // keys a newer version of the fork set, which this dialog does not show
            unknown = overrides.unknown,
        )
    }

    /**
     * The value of a setting the deck overrides, or an unset [Validated] while it follows the
     * shared one. Null once an overridden field has been flagged as out of range.
     */
    private fun validate(
        setting: OverrideRow,
        @StringRes label: Int,
        max: Int,
    ): Validated? {
        if (!setting.override.isChecked) return Validated(null)
        val value = setting.field.intIn(context.getString(label), 1, max) ?: return null
        return Validated(value)
    }
}
