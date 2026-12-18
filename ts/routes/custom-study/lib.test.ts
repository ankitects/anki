// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
import { describe, expect, test } from "vitest";

import {
    amountSettings,
    buildRequest,
    canSubmit,
    CramKind,
    initialTagSelection,
    Mode,
    selectedTags,
    tooManyTags,
} from "./lib";

const limits = { extendNew: 7, extendReview: 9 };
const noTags = initialTagSelection([]);

describe("amountSettings", () => {
    test.each([
        [Mode.NewLimit, { min: -99999, max: 99999, initial: 7 }],
        [Mode.ReviewLimit, { min: -99999, max: 99999, initial: 9 }],
        [Mode.Forgot, { min: 1, max: 30, initial: 1 }],
        [Mode.Ahead, { min: 1, max: 99999, initial: 1 }],
        [Mode.Preview, { min: 1, max: 99999, initial: 1 }],
        [Mode.Cram, { min: 1, max: 99999, initial: 100 }],
    ])("matches the Qt dialog for mode %i", (mode, expected) => {
        expect(amountSettings(mode, limits)).toEqual(expected);
    });
});

describe("canSubmit", () => {
    test("allows changing limits in an empty deck", () => {
        expect(canSubmit(Mode.NewLimit, 0)).toBe(true);
        expect(canSubmit(Mode.ReviewLimit, 0)).toBe(true);
    });

    test("requires cards for modes that build a filtered deck", () => {
        expect(canSubmit(Mode.Forgot, 0)).toBe(false);
        expect(canSubmit(Mode.Cram, 0)).toBe(false);
        expect(canSubmit(Mode.Cram, 1)).toBe(true);
    });
});

describe("tag selection", () => {
    const saved = [
        { name: "a", include: true, exclude: false },
        { name: "b", include: false, exclude: true },
    ];

    test("restores the selection saved for the deck", () => {
        expect(selectedTags(initialTagSelection(saved))).toEqual({
            tagsToInclude: ["a"],
            tagsToExclude: ["b"],
        });
    });

    test("ignores included tags when requiring tags is switched off", () => {
        const selection = { ...initialTagSelection(saved), requireTags: false };

        expect(selectedTags(selection).tagsToInclude).toEqual([]);
    });

    test("rejects more than 100 selected tags", () => {
        const tags = Array.from({ length: 101 }, (_, i) => ({
            name: `tag${i}`,
            include: false,
            exclude: true,
        }));

        expect(tooManyTags(initialTagSelection(tags.slice(1)))).toBe(false);
        expect(tooManyTags(initialTagSelection(tags))).toBe(true);
    });
});

describe("buildRequest", () => {
    const choice = { deckId: 5n, amount: 3, cramKind: CramKind.DUE, tags: noTags };

    test.each([
        [Mode.NewLimit, "newLimitDelta"],
        [Mode.ReviewLimit, "reviewLimitDelta"],
        [Mode.Forgot, "forgotDays"],
        [Mode.Ahead, "reviewAheadDays"],
        [Mode.Preview, "previewDays"],
    ])("sends the amount for mode %i as %s", (mode, field) => {
        expect(buildRequest({ ...choice, mode })).toEqual({
            deckId: 5n,
            value: { case: field, value: 3 },
        });
    });

    test("rounds a typed decimal, as the backend only takes integers", () => {
        const request = buildRequest({ ...choice, mode: Mode.NewLimit, amount: 1.5 });

        expect(request.value).toEqual({ case: "newLimitDelta", value: 2 });
    });

    test("sends card state, limit and tags when studying by state or tag", () => {
        const tags = initialTagSelection([{ name: "a", include: true, exclude: false }]);

        expect(buildRequest({ ...choice, mode: Mode.Cram, tags }).value).toEqual({
            case: "cram",
            value: {
                kind: CramKind.DUE,
                cardLimit: 3,
                tagsToInclude: ["a"],
                tagsToExclude: [],
            },
        });
    });
});
