// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
// @vitest-environment jsdom

import { describe, expect, test } from "vitest";

import { reformat } from "./surround";
import { easyBold, p } from "./test-utils";

describe("reformat next to existing bold", () => {
    test("joins bold text into a single element", () => {
        const body = p("<b>A<br>B</b><b>CDE</b>");
        const range = new Range();
        range.setStart(body.lastChild!.firstChild!, 1);
        range.setEnd(body.lastChild!.firstChild!, 2);

        const surroundedRange = reformat(range, body, easyBold);

        expect(body).toHaveProperty("innerHTML", "<b>A<br>BCDE</b>");
        expect(surroundedRange.toString()).toEqual("D");
    });

    test("leaves unbolded selection next to bold unchanged", () => {
        const body = p("<b>A<br>B</b>C");
        const range = new Range();
        range.selectNodeContents(body.lastChild!);

        const surroundedRange = reformat(range, body, easyBold);

        expect(body).toHaveProperty("innerHTML", "<b>A<br>B</b>C");
        expect(surroundedRange.toString()).toEqual("C");
    });
});
