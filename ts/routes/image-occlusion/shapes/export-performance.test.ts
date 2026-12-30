// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { fabric } from "fabric";
import { afterEach, expect, test, vi } from "vitest";

import { SHAPE_MASK_COLOR } from "../tools/lib";
import { exportShapesToClozeDeletions } from "./to-cloze";

afterEach(() => vi.unstubAllGlobals());

test("export scales a mask without copying the canvas or changing the original", () => {
    const box = new fabric.Rect({ width: 1000, height: 500, fill: "transparent", strokeWidth: 0 });
    const mask = new fabric.Rect({
        left: 100,
        top: 100,
        width: 100,
        height: 50,
        scaleX: 2,
        scaleY: 3,
        fill: SHAPE_MASK_COLOR,
    });
    mask.ordinal = 4;
    // Reading the background would mean walking back into the canvas for each mask.
    const readBackground = vi.fn();
    const canvas = {
        getActiveObject: () => undefined,
        getObjects: () => [box, mask],
        get backgroundImage() {
            return readBackground();
        },
    };
    Object.assign(mask, { canvas });
    vi.stubGlobal("canvas", canvas);

    const result = exportShapesToClozeDeletions(true);

    expect(result.clozes).toBe("{{c4::image-occlusion:rect:left=.1:top=.2:width=.2:height=.3:oi=1}}<br>");
    expect(mask.width).toBe(100);
    expect(mask.height).toBe(50);
    expect(readBackground).not.toHaveBeenCalled();
});

test("export keeps the position and size of a mask in a scaled selection", () => {
    const box = new fabric.Rect({ width: 1000, height: 500, fill: "transparent", strokeWidth: 0 });
    const options = { top: 100, width: 100, height: 50, fill: SHAPE_MASK_COLOR, strokeWidth: 0 };
    const first = new fabric.Rect({ ...options, left: 100 });
    const second = new fabric.Rect({ ...options, left: 300 });
    const selection = new fabric.ActiveSelection([first, second]);
    selection.set({ scaleX: 2, scaleY: 3 });
    vi.stubGlobal("canvas", {
        getActiveObject: () => selection,
        getObjects: () => [box, first, second],
    });

    const result = exportShapesToClozeDeletions(false);

    expect(result.clozes).toBe(
        "{{c1::image-occlusion:rect:left=.1:top=.2:width=.2:height=.3}}<br>"
            + "{{c2::image-occlusion:rect:left=.5:top=.2:width=.2:height=.3}}<br>",
    );
    expect(first.group).toBe(selection);
    expect(second.group).toBe(selection);
});
