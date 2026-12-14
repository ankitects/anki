// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

/**
 * Regression test for #4223: scaling several masks of an existing note
 * together neither scheduled a save, nor kept the new size of ellipses and
 * polygons, so the edit was lost when the editor was closed.
 *
 * Mutates the collection: adds the Image Occlusion notetype and a note.
 */

import { Empty, String as GenericString } from "@generated/anki/generic_pb";
import { AddImageOcclusionNoteRequest } from "@generated/anki/image_occlusion_pb";
import { AddMediaFromPathRequest } from "@generated/anki/media_pb";
import { AddNoteRequest, AddNoteResponse, Note, UpdateNotesRequest } from "@generated/anki/notes_pb";
import { NotetypeId, NotetypeNames } from "@generated/anki/notetypes_pb";
import type { Page } from "@playwright/test";
import path from "path";

import { expect, test } from "./fixtures";
import { callRpc, decodeRequestBody, isRpc } from "./helpers";

// stock image occlusion notetype field order (rslib/src/image_occlusion/notetype.rs)
const OCCLUSIONS_FIELD = 0;
const IMAGE_FIELD = 1;

const DEFAULT_DECK = 1n;
const TEST_IMAGE = path.resolve("qt/aqt/data/web/imgs/anki-logo-thin.png");

/** Numeric properties of the first occlusion of the given shape type. */
function occlusionProps(field: string, shape: string): Record<string, number> {
    const match = field.match(new RegExp(`image-occlusion:${shape}((?::[a-z]+=[^:}]*)*)`));
    if (!match) {
        throw new Error(`no ${shape} occlusion in: ${field}`);
    }
    return Object.fromEntries(
        match[1].split(":").filter(Boolean).map((pair) => {
            const [key, value] = pair.split("=");
            return [key, parseFloat(value)];
        }),
    );
}

async function findNotetypeId(page: Page, name: string): Promise<bigint | undefined> {
    const names = NotetypeNames.fromBinary(await callRpc(page, "getNotetypeNames", new Empty()));
    return names.entries.find((entry) => entry.name === name)?.id;
}

/** Add a note through the RPC that, unlike addImageOcclusionNote, returns its id. */
async function addNote(page: Page, ntid: bigint, fields: Record<number, string>): Promise<bigint> {
    const note = Note.fromBinary(await callRpc(page, "newNote", new NotetypeId({ ntid })));
    for (const [index, value] of Object.entries(fields)) {
        note.fields[Number(index)] = value;
    }
    const response = AddNoteResponse.fromBinary(
        await callRpc(page, "addNote", new AddNoteRequest({ note, deckId: DEFAULT_DECK }), 1),
    );
    return response.noteId;
}

async function addOcclusionNote(page: Page, occlusions: string): Promise<{ nid: bigint; ntid: bigint }> {
    let ntid = await findNotetypeId(page, "Image Occlusion");
    if (ntid === undefined) {
        // with notetypeId 0, the notetype is created on demand
        await callRpc(
            page,
            "addImageOcclusionNote",
            new AddImageOcclusionNoteRequest({ notetypeId: 0n, imagePath: TEST_IMAGE, occlusions }),
            1,
        );
        ntid = (await findNotetypeId(page, "Image Occlusion"))!;
    }
    const image = GenericString.fromBinary(
        await callRpc(page, "addMediaFromPath", new AddMediaFromPathRequest({ path: TEST_IMAGE })),
    );
    const nid = await addNote(page, ntid, {
        [OCCLUSIONS_FIELD]: occlusions,
        [IMAGE_FIELD]: `<img src="${image.val}">`,
    });
    return { nid, ntid };
}

// Adding a note makes its notetype the current one, which would strand later
// add-mode tests in the mask picker view.
test.afterEach(async ({ browserEditorPage: page }) => {
    const basic = await findNotetypeId(page, "Basic");
    if (basic !== undefined) {
        await addNote(page, basic, { 0: "io-multiselect-scale cleanup" });
    }
});

test("scaling several masks together saves their new sizes", async ({ browserEditorPage: page }) => {
    const { nid, ntid } = await addOcclusionNote(
        page,
        "{{c1::image-occlusion:rect:left=.1:top=.2:width=.2:height=.2}}"
            + "{{c2::image-occlusion:ellipse:left=.5:top=.2:rx=.1:ry=.1}}",
    );
    const savedOcclusions: string[] = [];
    page.on("request", (request) => {
        if (isRpc("updateNotes")(request)) {
            const decoded = decodeRequestBody(request, UpdateNotesRequest);
            savedOcclusions.push(decoded.notes[0].fields[OCCLUSIONS_FIELD]);
        }
    });

    await page.waitForFunction(() => typeof (window as any).loadNote === "function", { timeout: 15_000 });
    // the arguments Qt passes when the browser shows a note (editor.py)
    await page.evaluate(
        ({ nid, ntid }) => (window as any).loadNote({ nid, notetypeId: ntid, initial: true }),
        { nid: nid.toString(), ntid: ntid.toString() },
    );
    // canvas is ready once the bounding box and both masks have been added
    await page.waitForFunction(() => {
        const canvas = (globalThis as any).canvas;
        return canvas?.getObjects?.().length === 3 && (globalThis as any).maskEditor;
    }, { timeout: 15_000 });
    // loading rounds sizes to whole pixels, so compare against the loaded masks
    const before = await page.evaluate(() => (globalThis as any).maskEditor.getClozes(false).clozes as string);
    const rectBefore = occlusionProps(before, "rect");
    const ellipseBefore = occlusionProps(before, "ellipse");

    await page.keyboard.press("a");
    const selection = await page.evaluate(() => {
        const canvas = (globalThis as any).canvas;
        const selection = canvas.getActiveObject();
        if (selection?.type !== "activeSelection") {
            throw new Error("select all did not select both masks");
        }
        // oCoords are in canvas pixels, which may be displayed at another size
        const rect = canvas.upperCanvasEl.getBoundingClientRect();
        const ratio = rect.width / canvas.getWidth();
        const { tl, br } = selection.oCoords;
        return {
            x: rect.left + br.x * ratio,
            y: rect.top + br.y * ratio,
            width: (br.x - tl.x) * ratio,
            height: (br.y - tl.y) * ratio,
        };
    });

    // stretch more horizontally than vertically, turning the circle into an oval
    await page.mouse.move(selection.x, selection.y);
    await page.mouse.down();
    await page.mouse.move(
        selection.x + selection.width * 0.3,
        selection.y + selection.height * 0.1,
        { steps: 5 },
    );
    await page.mouse.up();
    const scale = await page.evaluate(() => {
        const selection = (globalThis as any).canvas.getActiveObject();
        return { x: selection.scaleX as number, y: selection.scaleY as number };
    });
    expect(scale.x).toBeGreaterThan(scale.y);
    expect(scale.y).toBeGreaterThan(1);

    await expect.poll(() => {
        const field = savedOcclusions.at(-1) ?? "";
        if (!field) {
            return null;
        }
        const rect = occlusionProps(field, "rect");
        const ellipse = occlusionProps(field, "ellipse");
        return { width: rect.width, height: rect.height, rx: ellipse.rx, ry: ellipse.ry };
    }, { timeout: 5_000 }).toEqual({
        width: expect.closeTo(rectBefore.width * scale.x, 3),
        height: expect.closeTo(rectBefore.height * scale.y, 3),
        rx: expect.closeTo(ellipseBefore.rx * scale.x, 3),
        ry: expect.closeTo(ellipseBefore.ry * scale.y, 3),
    });
});
