// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
// @vitest-environment jsdom

import { fabric } from "fabric";
import { assert, expect, test, vi } from "vitest";

import { undoStack } from "./tool-undo-redo";

vi.mock("#lib/components/icons.js", () => ({ mdiUndo: {}, mdiRedo: {} }));

function mask(ordinal: number, left: number): fabric.Rect {
    const rect = new fabric.Rect({ left, width: 20, height: 20 });
    rect.ordinal = ordinal;
    return rect;
}

test("undo and redo keep cloze numbers on individual and grouped masks", ({ onTestFinished }) => {
    // Let Fabric serialize and restore the objects without drawing in jsdom.
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const canvas = new fabric.Canvas(null, { renderOnAddRemove: false });
    onTestFinished(() => {
        canvas.dispose();
        vi.restoreAllMocks();
    });
    vi.spyOn(canvas, "clearContext").mockReturnThis();
    vi.spyOn(canvas, "renderAll").mockReturnThis();

    const movable = mask(4, 10);
    canvas.add(movable, new fabric.Group([mask(7, 60), mask(7, 90)]));
    undoStack.setCanvas(canvas);
    undoStack.reset();
    movable.set("left", 20);
    undoStack.onObjectModified();

    function expectMasks(left: number) {
        const [rect, group] = canvas.getObjects();
        expect(rect).toMatchObject({ left, ordinal: 4 });
        assert.instanceOf(group, fabric.Group);
        expect(group.getObjects().map((obj) => obj.ordinal)).toEqual([7, 7]);
    }

    undoStack.undo();
    expectMasks(10);
    undoStack.redo();
    expectMasks(20);
});
