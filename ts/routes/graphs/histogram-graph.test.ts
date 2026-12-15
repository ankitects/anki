// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

// @vitest-environment jsdom

import { bin, interpolateGreens, scaleLinear, scaleSequential } from "d3";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { defaultGraphBounds } from "./graph-helpers";
import type { HistogramData } from "./histogram-graph";
import { histogramGraph } from "./histogram-graph";

// keep d3's transitions, which jsdom can't run, from starting
beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

function twoColumns(values: number[], onClick: () => void): HistogramData {
    return {
        scale: scaleLinear().domain([0, 2]),
        bins: bin().domain([0, 2]).thresholds([1])(values) as any,
        total: values.length,
        hoverText: () => "",
        onClick,
        showArea: false,
        colourScale: scaleSequential(interpolateGreens),
    };
}

test("a column that became empty is no longer clickable", () => {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.innerHTML = "<g class=\"x-ticks\"></g><g class=\"y-ticks\"></g><g class=\"bars\"></g>"
        + "<g class=\"hover-columns\"></g><g class=\"no-data\"></g>";
    const onClick = vi.fn();

    histogramGraph(svg, defaultGraphBounds(), twoColumns([0, 1], onClick));
    histogramGraph(svg, defaultGraphBounds(), twoColumns([0], onClick));
    const [, emptied] = svg.querySelectorAll(".hover-columns rect");
    emptied.dispatchEvent(new MouseEvent("click"));

    expect(onClick).not.toHaveBeenCalled();
});
