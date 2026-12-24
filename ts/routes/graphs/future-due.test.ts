// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { expect, test, vi } from "vitest";

import type { GraphData } from "./future-due";
import { buildHistogram } from "./future-due";
import { GraphRange } from "./graph-helpers";

function dueIn(...days: number[]): GraphData {
    return {
        dueCounts: new Map(days.map((day) => [day, 1])),
        haveBacklog: days.some((day) => day < 0),
        dailyLoad: 0,
    };
}

function build(data: GraphData, range: GraphRange, dispatch = vi.fn()) {
    return buildHistogram(data, range, true, dispatch, true).histogramData!;
}

/** The bar that counts the card due on `day`. */
function barHolding(bins: ReturnType<typeof build>["bins"], day: number) {
    return bins.find((bin) => (bin as unknown as [number, number][]).some(([d]) => d === day))!;
}

test.each([
    { range: GraphRange.Month, days: [2, 31], day: 31, bar: [30, 31] },
    { range: GraphRange.Year, days: [2, 365], day: 365, bar: [360, 365] },
    // a partial bar wide enough to be seen is left alone
    { range: GraphRange.Year, days: [2, 365], day: 2, bar: [2, 5] },
    { range: GraphRange.AllTime, days: [2, 110], day: 110, bar: [108, 110] },
    // just past the last tick
    { range: GraphRange.AllTime, days: [2, 2001], day: 2001, bar: [1980, 2001] },
    // just before the first tick
    { range: GraphRange.AllTime, days: [-51, 110], day: -51, bar: [-51, -48] },
    // every card due on the same day
    { range: GraphRange.AllTime, days: [5], day: 5, bar: [5, 6] },
])("the future due bar holding day $day covers $bar", ({ range, days, day, bar }) => {
    const { x0, x1 } = barHolding(build(dueIn(...days), range).bins, day);

    expect([x0, x1]).toEqual(bar);
});

test("a range leaves out cards due after it, even when it holds a single day", () => {
    expect(build(dueIn(31, 32), GraphRange.Month).total).toBe(1);
});

test("clicking the bar with the last day of the range searches up to that day", () => {
    const dispatch = vi.fn();
    const histogram = build(dueIn(2, 31), GraphRange.Month, dispatch);

    histogram.onClick!(barHolding(histogram.bins, 31));

    expect(dispatch).toHaveBeenCalledWith("search", {
        query: "\"prop:due>=30\" AND \"prop:due<=31\"",
    });
});
