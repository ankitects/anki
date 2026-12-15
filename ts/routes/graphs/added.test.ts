// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { expect, test, vi } from "vitest";

import type { GraphData } from "./added";
import { buildHistogram } from "./added";
import { GraphRange } from "./graph-helpers";

function addedOn(...days: number[]): GraphData {
    return { daysAdded: new Map(days.map((day) => [day, 1])) };
}

function build(data: GraphData, range: GraphRange, dispatch = vi.fn()) {
    return buildHistogram(data, range, dispatch, true)[0]!;
}

/** The bar that counts the card added on `day`. */
function barHolding(bins: ReturnType<typeof build>["bins"], day: number) {
    return bins.find((bin) => (bin as unknown as [number, number][]).some(([d]) => d === day))!;
}

test.each([
    { range: GraphRange.Year, days: [-100, 0], day: 0, bar: [-5, 1] },
    { range: GraphRange.AllTime, days: [-3837, 0], day: 0, bar: [-50, 1] },
    // just before the first tick
    { range: GraphRange.AllTime, days: [-20601, -100], day: -20601, bar: [-20601, -20400] },
])("the added bar holding day $day covers $bar", ({ range, days, day, bar }) => {
    const { x0, x1 } = barHolding(build(addedOn(...days), range).bins, day);

    expect([x0, x1]).toEqual(bar);
});

test("clicking a bar searches for the days it holds, including today", () => {
    const dispatch = vi.fn();
    const histogram = build(addedOn(-100, -7, 0), GraphRange.Year, dispatch);

    histogram.onClick!(barHolding(histogram.bins, 0));
    histogram.onClick!(barHolding(histogram.bins, -7));

    expect(dispatch.mock.calls).toEqual([
        ["search", { query: "\"added:6\"" }],
        ["search", { query: "\"added:11\" AND -\"added:6\"" }],
    ]);
});
