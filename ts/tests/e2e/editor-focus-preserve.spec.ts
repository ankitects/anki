// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import type { Page } from "@playwright/test";

import { createNoteForEditing, expect, test } from "./fixtures";
import { bridgeCalls, editableField, fieldContainer } from "./helpers";

const FOCUS_CALL = "focus:";

function focusedFieldIndex(page: Page): Promise<number> {
    return page.evaluate(() => {
        const container = document.activeElement?.closest(".field-container");
        return container ? Number(container.getAttribute("data-index")) : -1;
    });
}

function focusCallCount(calls: string[]): number {
    return calls.filter((call) => call.startsWith(FOCUS_CALL)).length;
}

test("a noteText reload keeps the cursor in the field being edited", async ({ currentEditor: page }) => {
    const front = editableField(page, 0);
    const back = editableField(page, 1);

    await expect(fieldContainer(page, 0).locator(".rich-text-editable")).toHaveText("front");
    await expect(fieldContainer(page, 1).locator(".rich-text-editable")).toHaveText("back");

    await front.click();
    await front.pressSequentially(" edited");
    await back.click();
    await back.pressSequentially(" edited");
    expect(await focusedFieldIndex(page)).toBe(1);

    const focusCallsBefore = focusCallCount(await bridgeCalls(page));

    await page.evaluate(() => (window as any).anki.onOperationDidExecute({ noteText: true }));

    await expect
        .poll(async () => focusCallCount(await bridgeCalls(page)), { timeout: 10_000 })
        .toBeGreaterThan(focusCallsBefore);

    await expect.poll(() => focusedFieldIndex(page), { timeout: 5_000 }).toBe(1);
});

test("a noteText reload after leaving a field focuses the last edited field", async ({ currentEditor: page }) => {
    const back = editableField(page, 1);

    await back.click();
    await expect.poll(() => focusedFieldIndex(page)).toBe(1);
    await expect
        .poll(async () => (await bridgeCalls(page)).includes("focus:1"))
        .toBe(true);

    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 0)));
    expect(await focusedFieldIndex(page)).toBe(-1);

    const focusCallsBefore = focusCallCount(await bridgeCalls(page));

    await page.evaluate(() => (window as any).anki.onOperationDidExecute({ noteText: true }));

    await expect
        .poll(async () => focusCallCount(await bridgeCalls(page)), { timeout: 10_000 })
        .toBeGreaterThan(focusCallsBefore);

    await expect.poll(() => focusedFieldIndex(page), { timeout: 5_000 }).toBe(1);
});

test("a browser reload keeps focus untouched until a field has been focused", async ({ browserNoteEditor: page }) => {
    await expect(fieldContainer(page, 0).locator(".rich-text-editable")).toHaveText("front");
    expect(await focusedFieldIndex(page)).toBe(-1);
    const focusCallsBefore = focusCallCount(await bridgeCalls(page));

    const reloadDone = page.waitForResponse(
        (response) => response.url().endsWith("/_anki/noteFieldsCheck"),
        { timeout: 10_000 },
    );
    await page.evaluate(() => (window as any).anki.onOperationDidExecute({ noteText: true }));
    await reloadDone;
    await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 0)));

    expect(await focusedFieldIndex(page)).toBe(-1);
    expect(focusCallCount(await bridgeCalls(page))).toBe(focusCallsBefore);

    await editableField(page, 1).click();
    await expect.poll(() => focusedFieldIndex(page)).toBe(1);
    const focusCallsAfterClick = focusCallCount(await bridgeCalls(page));

    const reloadAfterClick = page.waitForResponse(
        (response) => response.url().endsWith("/_anki/noteFieldsCheck"),
        { timeout: 10_000 },
    );
    await page.evaluate(() => (window as any).anki.onOperationDidExecute({ noteText: true }));
    await reloadAfterClick;

    await expect
        .poll(async () => focusCallCount(await bridgeCalls(page)), { timeout: 5_000 })
        .toBeGreaterThan(focusCallsAfterClick);
    await expect.poll(() => focusedFieldIndex(page), { timeout: 5_000 }).toBe(1);
});

test("a browser reload after switching notes does not reuse the previous note's field", async ({ browserNoteEditor: page }) => {
    const nextNote = await createNoteForEditing(page);

    await editableField(page, 1).click();
    await expect.poll(() => focusedFieldIndex(page)).toBe(1);
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 0)));
    expect(await focusedFieldIndex(page)).toBe(-1);

    await page.evaluate(
        (args) =>
            (window as any).loadNote({
                nid: args.nid,
                notetypeId: args.notetypeId,
                focusTo: null,
                initial: true,
            }),
        nextNote,
    );
    await expect(fieldContainer(page, 0).locator(".rich-text-editable")).toHaveText("front");
    expect(await focusedFieldIndex(page)).toBe(-1);
    const focusCallsBefore = focusCallCount(await bridgeCalls(page));

    const reloadDone = page.waitForResponse(
        (response) => response.url().endsWith("/_anki/noteFieldsCheck"),
        { timeout: 10_000 },
    );
    await page.evaluate(() => (window as any).anki.onOperationDidExecute({ noteText: true }));
    await reloadDone;
    await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 0)));

    expect(await focusedFieldIndex(page)).toBe(-1);
    expect(focusCallCount(await bridgeCalls(page))).toBe(focusCallsBefore);
});
