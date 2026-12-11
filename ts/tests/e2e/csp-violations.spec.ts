// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

/**
 * Loads every SvelteKit route and asserts that rendering it triggers no
 * Content-Security-Policy violations. A guard test fails when a route is
 * added under ts/routes without a matching entry in ROUTES.
 */

import { Empty } from "@generated/anki/generic_pb";
import { NotetypeNames } from "@generated/anki/notetypes_pb";
import type { Page } from "@playwright/test";
import { globSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

import { expect, installBridgeStub, test } from "./fixtures";
import { callRpc } from "./helpers";

const TEST_IMAGE = resolve("qt/aqt/data/web/imgs/anki-logo-thin.png");
const tmpDir = mkdtempSync(join(tmpdir(), "anki-e2e-csp-"));
test.afterAll(() => rmSync(tmpDir, { recursive: true, force: true }));

interface CspViolation {
    directive: string;
    blockedURI: string;
    source: string;
    sample: string;
}

async function installCspListener(page: Page): Promise<void> {
    await page.addInitScript(() => {
        const violations: CspViolation[] = [];
        (window as any).__cspViolations = violations;
        window.addEventListener("securitypolicyviolation", (event) => {
            violations.push({
                directive: event.violatedDirective,
                blockedURI: event.blockedURI,
                source: `${event.sourceFile}:${event.lineNumber}:${event.columnNumber}`,
                sample: event.sample,
            });
        });
    });
}

function cspViolations(page: Page): Promise<CspViolation[]> {
    return page.evaluate(() => (window as any).__cspViolations as CspViolation[]);
}

/**
 * securitypolicyviolation events are queued as tasks rather than dispatched
 * synchronously, so let a frame and a task pass before reading them.
 */
async function flushPendingEvents(page: Page): Promise<void> {
    await page.evaluate(
        () => new Promise<void>((resolve) => requestAnimationFrame(() => setTimeout(resolve))),
    );
}

/**
 * The root +layout.svelte renders only <slot />, and SvelteKit mounts the
 * layout and page together once every load() has resolved. So the first
 * element inside app.html's wrapper div means the page has rendered with its
 * data. Pages that do further async work after mount need their own `ready`.
 */
function mounted(page: Page): Promise<void> {
    return page.locator("body > div > *").first().waitFor({ state: "attached" });
}

interface Route {
    /**
     * Path to load. A function may navigate to a mediasrv page itself, for
     * example to call RPCs that look up IDs from the test collection.
     */
    url: string | ((page: Page) => Promise<string>);
    /** Resolves once the page has finished rendering. Defaults to `mounted`. */
    ready?: (page: Page) => Promise<unknown>;
}

// Keys are route IDs: the directory of each +page.svelte under ts/routes.
const ROUTES: Record<string, Route> = {
    "congrats": { url: "/congrats" },
    "preferences": { url: "/preferences" },
    // The test collection has no cards; a non-numeric ID renders the empty view.
    "card-info/[cardId]": { url: "/card-info/none" },
    "card-info/[cardId]/[previousId]": { url: "/card-info/none/none" },
    "deck-options/[deckId]": {
        url: "/deck-options/1",
        ready: (page) => page.getByRole("checkbox", { name: /^FSRS\b/ }).waitFor(),
    },
    "change-notetype/[...notetypeIds]": {
        url: async (page) => {
            await page.goto("/congrats");
            const names = NotetypeNames.fromBinary(
                await callRpc(page, "getNotetypeNames", new Empty()),
            );
            const basic = names.entries.find((entry) => entry.name === "Basic");
            if (!basic) {
                throw new Error("Expected stock Basic notetype in e2e profile");
            }
            return `/change-notetype/${basic.id}`;
        },
    },
    "graphs": {
        url: "/graphs",
        // Graphs fetch their data after mount; the container fills once it arrives.
        ready: (page) => page.locator(".graphs-container > *").first().waitFor({ state: "attached" }),
    },
    "editor": {
        url: "/editor/?mode=add",
        ready: async (page) => {
            // Fields only render once the host calls loadNote(), as Qt does.
            await page.waitForFunction(() => typeof (window as any).loadNote === "function");
            await page.evaluate(() => (window as any).loadNote({ initial: true }));
            await page.locator(".field-container").first().waitFor();
        },
    },
    "image-occlusion/[...imagePathOrNoteId]": {
        url: `/image-occlusion/${encodeURI(TEST_IMAGE)}`,
        // The mask editor is ready once fabric has added the bounding box.
        ready: (page) =>
            page.waitForFunction(() => {
                const canvas = (globalThis as any).canvas;
                return canvas?.getObjects?.().length >= 1;
            }),
    },
    // Paths are encoded the way import_dialog.py does it: quote() keeps slashes.
    // These pages render their pre-import view; nothing runs until Import is clicked.
    "import-anki-package/[...path]": { url: `/import-anki-package/${encodeURI("/nonexistent.apkg")}` },
    "import-page/[...path]": { url: `/import-page/${encodeURI("/nonexistent.json")}` },
    "import-csv/[...path]": {
        url: async () => {
            const csvPath = join(tmpDir, "test.csv");
            writeFileSync(csvPath, "a,<b>bold</b>");
            return `/import-csv/${encodeURI(csvPath)}`;
        },
        ready: (page) => page.getByText("Front", { exact: true }).waitFor(),
    },
};

test("every SvelteKit route has a CSP entry", () => {
    const routesDir = join(test.info().project.testDir, "../../routes");
    const routeIds = globSync("**/+page.svelte", { cwd: routesDir })
        .map((file) => dirname(file).replaceAll("\\", "/"));
    expect(Object.keys(ROUTES).sort()).toStrictEqual(routeIds.sort());
});

const cspTest = test.extend({
    page: async ({ page }, use, testInfo) => {
        // The stub is only needed by the editor, but harmless elsewhere.
        await installBridgeStub(page);
        await installCspListener(page);
        await use(page);
        // A Trusted Types violation throws, which can stop the page rendering
        // so `ready` times out before the assertion runs. Teardown still runs
        // after a timeout, so report what was recorded either way.
        if (testInfo.status !== testInfo.expectedStatus) {
            const violations = await cspViolations(page).catch(() => []);
            if (violations.length) {
                await testInfo.attach("csp-violations", {
                    body: JSON.stringify(violations, null, 2),
                    // text/* bodies are printed inline by the list reporter
                    contentType: "text/plain",
                });
            }
        }
    },
});

for (const [id, route] of Object.entries(ROUTES)) {
    cspTest(`no CSP violations: ${id}`, async ({ page }) => {
        const url = typeof route.url === "string" ? route.url : await route.url(page);
        await page.goto(url);
        await (route.ready ?? mounted)(page);
        await flushPendingEvents(page);
        expect(await cspViolations(page)).toStrictEqual([]);
    });
}
