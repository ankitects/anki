// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { GetImageForOcclusionResponse } from "@generated/anki/image_occlusion_pb";
import { readFile } from "node:fs/promises";

import { expect, test } from "./fixtures";

test("Enter commits an image occlusion tag and focuses the next input", async ({ page }) => {
    const data = await readFile("qt/aqt/data/web/imgs/anki-logo-thin.png");
    const image = new GetImageForOcclusionResponse({ data, name: "test.png" });
    await page.route("**/_anki/getImageForOcclusion", (route) =>
        route.fulfill({
            contentType: "application/binary",
            body: Buffer.from(image.toBinary()),
        }));

    await page.goto("/image-occlusion/test.png");
    await page.getByRole("button", { name: "Note", exact: true }).click();
    const editor = page.locator(".tag-editor");
    await editor.locator(".tag-spacer").click();
    const input = editor.locator("input.tag-input");
    await input.fill("synthetic");
    await input.press("Enter");

    await expect(editor.getByRole("button", { name: "synthetic", exact: true })).toBeVisible();
    await expect(input).toBeFocused();
    await expect(input).toHaveValue("");
    await input.fill("second");
    await page.locator("#header--div").click();
    await expect(editor.getByRole("button", { name: "second", exact: true })).toBeVisible();
});
