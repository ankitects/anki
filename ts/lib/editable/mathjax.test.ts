// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

// @vitest-environment jsdom

import { beforeAll, expect, test } from "vitest";

import { convertMathjax } from "./mathjax";

beforeAll(() => {
    // not implemented by jsdom
    Object.defineProperty(SVGElement.prototype, "viewBox", {
        value: { baseVal: { height: 1000 } },
    });
});

/** The characters shown by an equation, in order. */
function renderedText(tex: string): string {
    const [html] = convertMathjax(tex, false, 20);
    const codes = html.matchAll(/data-c="([0-9A-F]+)"/g);
    return [...codes].map(([, code]) => String.fromCodePoint(parseInt(code, 16))).join("").normalize("NFKC");
}

test("cloze answers are shown in brackets", () => {
    expect(renderedText("x + {{c1::a}} = b")).toBe("x+[a]=b");
});

test("a cloze at the start of an aligned equation is shown", () => {
    expect(renderedText(String.raw`\begin{aligned} {{c1::a}} &= b \end{aligned}`)).toBe("[a]=b");
});

test("a cloze after a line break is shown", () => {
    expect(renderedText(String.raw`\begin{gathered} a \\{{c1::b}} \end{gathered}`)).toBe("a[b]");
});

test("a cloze can be a delimiter", () => {
    expect(renderedText(String.raw`\left{{c1::(}} x \right)`)).toBe("[(]x)");
});
