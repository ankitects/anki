// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
import type { PlainMessage } from "@bufbuild/protobuf";
import type { CustomStudyDefaultsResponse_Tag, CustomStudyRequest } from "@generated/anki/scheduler_pb";
import { CustomStudyRequest_Cram_CramKind as CramKind } from "@generated/anki/scheduler_pb";

export { CramKind };

/** DYN_MAX_SIZE in pylib. */
const MAX_AMOUNT = 99999;
const MAX_FORGOT_DAYS = 30;
export const MAX_SELECTED_TAGS = 100;

export enum Mode {
    NewLimit,
    ReviewLimit,
    Forgot,
    Ahead,
    Preview,
    Cram,
}

export interface Limits {
    extendNew: number;
    extendReview: number;
}

export interface AmountSettings {
    min: number;
    max: number;
    initial: number;
}

export function amountSettings(mode: Mode, limits: Limits): AmountSettings {
    switch (mode) {
        case Mode.NewLimit:
            return { min: -MAX_AMOUNT, max: MAX_AMOUNT, initial: limits.extendNew };
        case Mode.ReviewLimit:
            return { min: -MAX_AMOUNT, max: MAX_AMOUNT, initial: limits.extendReview };
        case Mode.Forgot:
            return { min: 1, max: MAX_FORGOT_DAYS, initial: 1 };
        case Mode.Cram:
            return { min: 1, max: MAX_AMOUNT, initial: 100 };
        default:
            return { min: 1, max: MAX_AMOUNT, initial: 1 };
    }
}

/** Limits can be changed even in an empty deck; the other modes need cards. */
export function canSubmit(mode: Mode, cardCount: number): boolean {
    return mode === Mode.NewLimit || mode === Mode.ReviewLimit || cardCount > 0;
}

export interface TagSelection {
    /** Whether the "require one or more of these tags" list is active. */
    requireTags: boolean;
    included: Set<string>;
    excluded: Set<string>;
}

export function initialTagSelection(
    tags: PlainMessage<CustomStudyDefaultsResponse_Tag>[],
): TagSelection {
    const included = new Set(tags.filter((tag) => tag.include).map((tag) => tag.name));
    const excluded = new Set(tags.filter((tag) => tag.exclude).map((tag) => tag.name));
    return { requireTags: included.size > 0, included, excluded };
}

export function selectedTags(selection: TagSelection): {
    tagsToInclude: string[];
    tagsToExclude: string[];
} {
    return {
        tagsToInclude: selection.requireTags ? [...selection.included] : [],
        tagsToExclude: [...selection.excluded],
    };
}

export function tooManyTags(selection: TagSelection): boolean {
    const { tagsToInclude, tagsToExclude } = selectedTags(selection);
    return tagsToInclude.length + tagsToExclude.length > MAX_SELECTED_TAGS;
}

export interface StudyChoice {
    deckId: bigint;
    mode: Mode;
    amount: number;
    cramKind: CramKind;
    tags: TagSelection;
}

export function buildRequest(choice: StudyChoice): PlainMessage<CustomStudyRequest> {
    return { deckId: choice.deckId, value: requestValue(choice) };
}

function requestValue(choice: StudyChoice): PlainMessage<CustomStudyRequest>["value"] {
    // the input accepts decimals but displays them rounded, and the backend
    // only takes integers, so send what the user sees
    const value = Number(choice.amount.toFixed(0));
    switch (choice.mode) {
        case Mode.NewLimit:
            return { case: "newLimitDelta", value };
        case Mode.ReviewLimit:
            return { case: "reviewLimitDelta", value };
        case Mode.Forgot:
            return { case: "forgotDays", value };
        case Mode.Ahead:
            return { case: "reviewAheadDays", value };
        case Mode.Preview:
            return { case: "previewDays", value };
        case Mode.Cram:
            return {
                case: "cram",
                value: {
                    kind: choice.cramKind,
                    cardLimit: value,
                    ...selectedTags(choice.tags),
                },
            };
    }
}
