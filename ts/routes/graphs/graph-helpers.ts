// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

/* eslint
@typescript-eslint/no-explicit-any: "off",
@typescript-eslint/ban-ts-comment: "off" */

import type { GraphPreferences } from "@generated/anki/stats_pb";
import type { Bin, ScaleLinear, Selection } from "d3";
import { sum } from "d3";
import "d3-transition";

import type { PreferenceStore } from "#lib/sveltelib/preferences.js";

// amount of data to fetch from backend
export enum RevlogRange {
    Year = 1,
    All = 2,
}

export function daysToRevlogRange(days: number): RevlogRange {
    return days > 365 || days === 0 ? RevlogRange.All : RevlogRange.Year;
}

// period a graph should cover
export enum GraphRange {
    Month = 0,
    ThreeMonths = 1,
    Year = 2,
    AllTime = 3,
}

export interface GraphBounds {
    width: number;
    height: number;
    marginLeft: number;
    marginRight: number;
    marginTop: number;
    marginBottom: number;
}

export function defaultGraphBounds(): GraphBounds {
    return {
        width: 600,
        height: 250,
        marginLeft: 70,
        marginRight: 70,
        marginTop: 20,
        marginBottom: 25,
    };
}

export type GraphPrefs = PreferenceStore<GraphPreferences>;

export function setDataAvailable(
    svg: Selection<SVGElement, any, any, any>,
    available: boolean,
): void {
    svg.select(".no-data")
        .attr("pointer-events", available ? "none" : "all")
        .transition()
        .duration(600)
        .attr("opacity", available ? 0 : 1);
}

export function millisecondCutoffForRange(
    range: GraphRange,
    nextDayAtSecs: number,
): number {
    let days: number;
    switch (range) {
        case GraphRange.Month:
            days = 31;
            break;
        case GraphRange.ThreeMonths:
            days = 90;
            break;
        case GraphRange.Year:
            days = 365;
            break;
        case GraphRange.AllTime:
        default:
            return 0;
    }

    return (nextDayAtSecs - 86400 * days) * 1000;
}

export interface TableDatum {
    label: string;
    value: string;
}

export type SearchEventMap = { search: { query: string } };
export type SearchDispatch = <EventKey extends Extract<keyof SearchEventMap, string>>(
    type: EventKey,
    detail: SearchEventMap[EventKey],
) => void;

/** Convert a protobuf map that protobufjs represents as an object with string
keys into a Map with numeric keys. */
export function numericMap<T>(obj: { [k: string]: T }): Map<number, T> {
    return new Map(Object.entries(obj).map(([k, v]) => [Number(k), v]));
}

export function getNumericMapBinValue(d: Bin<Map<number, number>, number>): number {
    return sum(d, (d) => d[1]);
}

/** Thresholds for d3's bin() over the scale's domain, taken from its ticks.
The days between an end of the domain and the nearest tick would get a bar of
their own, which can be too thin to draw, so at either end a partial bar of
half a step or less is merged into its neighbour. */
export function binThresholds(scale: ScaleLinear<number, number>, count: number): number[] {
    const [start, end] = scale.domain();
    const ticks = scale.ticks(count);
    const step = ticks[1] - ticks[0];
    const thresholds = ticks.filter((tick) => tick > start && tick < end);

    if (thresholds.length && thresholds[0] - start <= step / 2) {
        thresholds.shift();
    }
    if (thresholds.length && end - thresholds[thresholds.length - 1] <= step / 2) {
        thresholds.pop();
    }

    return thresholds;
}
