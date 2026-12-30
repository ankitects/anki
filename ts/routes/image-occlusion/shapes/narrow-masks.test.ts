// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { fabric } from "fabric";
import { afterEach, expect, test, vi } from "vitest";

import { SHAPE_MASK_COLOR } from "../tools/lib";
import { exportShapesToClozeDeletions } from "./to-cloze";

afterEach(() => vi.unstubAllGlobals());

function exportMasks(...masks: fabric.Object[]) {
    const box = new fabric.Rect({ width: 1000, height: 1000, fill: "transparent", strokeWidth: 0 });
    vi.stubGlobal("canvas", {
        getActiveObject: () => undefined,
        getObjects: () => [box, ...masks],
    });
    return exportShapesToClozeDeletions(false);
}

const rect = { left: 100, top: 100, width: 3, height: 50, fill: SHAPE_MASK_COLOR, strokeWidth: 0 };

test("an existing mask keeps its cloze number below the minimum drawing size", () => {
    const mask = new fabric.Rect({ ...rect, width: 4.8 });
    mask.ordinal = 7;

    expect(exportMasks(mask).clozes).toBe(
        "{{c7::image-occlusion:rect:left=.1:top=.1:width=.0048:height=.05}}<br>",
    );
});

test("a narrow group keeps both masks under the original cloze number", () => {
    const first = new fabric.Rect(rect);
    const second = new fabric.Rect({ ...rect, top: 300 });
    first.ordinal = 4;
    second.ordinal = 4;

    const result = exportMasks(new fabric.Group([first, second]));

    expect(result.noteCount).toBe(1);
    expect(result.clozes).toBe(
        "{{c4::image-occlusion:rect:left=.1:top=.1:width=.003:height=.05}}<br>"
            + "{{c4::image-occlusion:rect:left=.1:top=.3:width=.003:height=.05}}<br>",
    );
});

test("new tiny masks and empty or transparent masks are still skipped", () => {
    const tiny = new fabric.Rect(rect);
    const zeroWidth = new fabric.Rect({ ...rect, width: 0 });
    const zeroHeight = new fabric.Rect({ ...rect, width: 20, height: 0 });
    const transparent = new fabric.Rect({ ...rect, width: 20, fill: "transparent" });
    zeroWidth.ordinal = 2;
    zeroHeight.ordinal = 3;
    transparent.ordinal = 4;

    expect(exportMasks(tiny, zeroWidth, zeroHeight, transparent)).toEqual({ clozes: "", noteCount: 0 });
});

test("new masks are accepted at the five-pixel threshold", () => {
    const valid = new fabric.Rect({ ...rect, width: 5, height: 5 });
    const tinyGroup = new fabric.Group([new fabric.Rect(rect), new fabric.Rect({ ...rect, top: 300 })]);

    expect(exportMasks(tinyGroup, valid).clozes).toBe(
        "{{c1::image-occlusion:rect:left=.1:top=.1:width=.005:height=.005}}<br>",
    );
});
