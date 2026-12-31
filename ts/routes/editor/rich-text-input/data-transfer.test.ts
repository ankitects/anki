// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
// @vitest-environment jsdom

import { ConfigKey_Bool } from "@generated/anki/config_pb";
import { ConvertPastedImageResponse, ReadClipboardResponse } from "@generated/anki/frontend_pb";
import { Bool, String as GenericString } from "@generated/anki/generic_pb";
import { AddMediaFromUrlResponse } from "@generated/anki/media_pb";
import {
    addMediaFile,
    addMediaFromUrl,
    convertPastedImage,
    getAbsoluteMediaPath,
    getConfigBool,
    playFile,
    readClipboard,
} from "@generated/backend";
import { Buffer } from "node:buffer";
import { webcrypto } from "node:crypto";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { pasteHTML } from "../old-editor-adapter";
import { filenameToLink, handleDrop, handlePaste, isAudio, readImageFromClipboard } from "./data-transfer";

// jsdom does not provide these clipboard APIs.
class TestDataTransfer {
    files: File[] = [];

    constructor(private data: Record<string, string>) {}

    getData(type: string): string {
        return this.data[type] ?? "";
    }
}

class TestClipboardEvent extends Event {
    readonly clipboardData: DataTransfer | null;

    constructor(type: string, init: ClipboardEventInit) {
        super(type, init);
        this.clipboardData = init.clipboardData ?? null;
    }
}

class TestDragEvent extends MouseEvent {
    readonly dataTransfer: DataTransfer | null;

    constructor(type: string, init: DragEventInit) {
        super(type, init);
        this.dataTransfer = init.dataTransfer ?? null;
    }
}

const pngBase64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1cAAAAASUVORK5CYII=";
const pngBytes = new Uint8Array(Buffer.from(pngBase64, "base64"));

beforeEach(() => {
    vi.resetAllMocks();
    vi.stubGlobal("DataTransfer", TestDataTransfer);
    vi.stubGlobal("ClipboardEvent", TestClipboardEvent);
    vi.stubGlobal("DragEvent", TestDragEvent);
    vi.stubGlobal("crypto", webcrypto);
    vi.mocked(getConfigBool).mockResolvedValue(new Bool({ val: false }));
    vi.mocked(addMediaFile).mockImplementation(async ({ desiredName }) => new GenericString({ val: desiredName }));
});

afterEach(() => {
    vi.unstubAllGlobals();
});

vi.mock("@generated/backend", async (importOriginal) => ({
    ...(await importOriginal<object>()),
    addMediaFile: vi.fn(),
    addMediaFromUrl: vi.fn(),
    convertPastedImage: vi.fn(),
    getAbsoluteMediaPath: vi.fn(),
    getConfigBool: vi.fn(),
    playFile: vi.fn(),
    readClipboard: vi.fn(),
}));

vi.mock("../old-editor-adapter", () => ({
    pasteHTML: vi.fn(),
}));

test("isAudio recognizes audio/video suffixes regardless of case", () => {
    expect(isAudio("clip.mp3")).toBe(true);
    expect(isAudio("clip.MP3")).toBe(true);
    expect(isAudio("clip.wav")).toBe(true);
    expect(isAudio("clip.mp4")).toBe(true);
});

test("isAudio returns false for images and files without a matching suffix", () => {
    expect(isAudio("photo.png")).toBe(false);
    expect(isAudio("photo.jpg")).toBe(false);
    expect(isAudio("notes.txt")).toBe(false);
});

test("filenameToLink and isAudio agree on what counts as audio", () => {
    const link = filenameToLink("clip.mp3");
    expect(link).toBe("[sound:clip.mp3]");
    expect(isAudio("clip.mp3")).toBe(true);
    expect(vi.mocked(playFile)).toHaveBeenCalledWith({ val: "clip.mp3" });
});

test("filenameToLink returns bare filename if unrecognized", () => {
    const link = filenameToLink("test.foo");
    expect(link).toBe("test.foo");
    expect(vi.mocked(playFile)).toHaveBeenCalledTimes(0);
});

test.each(["text/plain", "text/html"])(
    "pasting a base64 PNG from %s preserves image bytes and inserts a local image",
    async (type) => {
        const url = `data:image/png;base64,${pngBase64}`;
        const data = new TestDataTransfer({ [type]: type === "text/html" ? `<img src="${url}">` : url });
        const event = new ClipboardEvent("paste", {
            clipboardData: data as unknown as DataTransfer,
            cancelable: true,
        });

        await handlePaste(event, false);

        expect(addMediaFile).toHaveBeenCalledExactlyOnceWith({
            desiredName: expect.stringMatching(/^paste-[0-9a-f]{40}\.png$/),
            data: pngBytes,
        });
        const filename = vi.mocked(addMediaFile).mock.calls[0][0].desiredName;
        const template = document.createElement("template");
        template.innerHTML = vi.mocked(pasteHTML).mock.calls[0][0];
        expect(template.content.querySelectorAll("img")).toHaveLength(1);
        expect(template.content.querySelector("img")?.getAttribute("src")).toBe(filename);
    },
);

const imagePreferences = [
    { pasteAsPng: true, extension: "png" },
    { pasteAsPng: false, extension: "jpg" },
];

test.each(imagePreferences)(
    "clipboard images use $extension when the PNG preference is $pasteAsPng",
    async ({ pasteAsPng, extension }) => {
        vi.mocked(getConfigBool).mockResolvedValue(new Bool({ val: pasteAsPng }));
        vi.mocked(readClipboard).mockResolvedValue(new ReadClipboardResponse({ data: { "image/png": pngBytes } }));
        vi.mocked(convertPastedImage).mockResolvedValue(new ConvertPastedImageResponse({ data: pngBytes }));
        vi.mocked(getAbsoluteMediaPath).mockImplementation(async ({ val }) =>
            new GenericString({ val: `/media/${val}` })
        );

        const path = await readImageFromClipboard();

        expect(getConfigBool).toHaveBeenCalledWith({ key: ConfigKey_Bool.PASTE_IMAGES_AS_PNG });
        expect(convertPastedImage).toHaveBeenCalledExactlyOnceWith({ data: pngBytes, ext: extension });
        expect(path).toMatch(new RegExp(`^/media/paste-[0-9a-f]{40}\\.${extension}$`));
    },
);

async function pasteData(data: Record<string, string>, files: File[] = []): Promise<string> {
    const clipboardData = new TestDataTransfer(data);
    clipboardData.files = files;
    const event = new ClipboardEvent("paste", {
        clipboardData: clipboardData as unknown as DataTransfer,
        cancelable: true,
    });

    await handlePaste(event, false);

    expect(pasteHTML).toHaveBeenCalledOnce();
    return vi.mocked(pasteHTML).mock.calls[0][0];
}

test("pasted plain text is escaped instead of being parsed as HTML", async () => {
    expect(await pasteData({ "text/plain": "<b>Tom & Jerry</b>" })).toBe("&lt;b&gt;Tom &amp; Jerry&lt;/b&gt;");
});

test("pasted tabs and repeated spaces are kept as non-breaking spaces", async () => {
    expect(await pasteData({ "text/plain": "a\tb  c d" })).toBe("a&nbsp;&nbsp;&nbsp; b&nbsp; c d");
});

test("pasted newlines become line breaks", async () => {
    expect(await pasteData({ "text/plain": "one\ntwo\n\nthree" })).toBe("one<br>two<br><br>three");
});

test("pasted text/html is used as is when other types are also present", async () => {
    const html = await pasteData(
        {
            "text/html": "<b>rich</b>",
            "text/plain": "plain",
            "text/uri-list": "https://example.com/image.png",
        },
        [new File([pngBytes], "image.png", { type: "image/png" })],
    );

    expect(html).toBe("<b>rich</b>");
    expect(vi.mocked(pasteHTML).mock.calls[0][1]).toBe(false);
    expect(addMediaFile).not.toHaveBeenCalled();
});

for (
    const [filename, expectedBaseName] of [
        ["foo.png", "foo"],
        ["foo.bar.png", "foo.bar"],
        ["foo", "foo"],
        [".png", ""],
        ["Screenshot 2026-12-30 at 10.30.00.png", "Screenshot 2026-12-30 at 10.30.00"],
    ]
) {
    test.each(imagePreferences)(
        `pasting '${filename}' preserves its base name when saving as $extension`,
        async ({ pasteAsPng, extension }) => {
            vi.mocked(convertPastedImage).mockResolvedValue(new ConvertPastedImageResponse({ data: pngBytes }));
            vi.mocked(getConfigBool).mockResolvedValue(new Bool({ val: pasteAsPng }));

            const file = new File([pngBytes], filename, { type: "image/png" });
            const html = await pasteData({}, [file]);
            expect(addMediaFile).toHaveBeenCalledWith({
                desiredName: `${expectedBaseName}.${extension}`,
                data: pngBytes,
            });
            expect(html).toBe(`<img src="${encodeURI(expectedBaseName)}.${extension}">`);
        },
    );
}

for (const [filename, type] of [["", "image/png"], ["", "image/jpeg"], ["image.png", "image/png"]]) {
    test.each(imagePreferences)(
        `pasting ${type} named '${filename}' uses a checksum when saving as $extension`,
        async ({ pasteAsPng, extension }) => {
            vi.mocked(convertPastedImage).mockResolvedValue(new ConvertPastedImageResponse({ data: pngBytes }));
            vi.mocked(getConfigBool).mockResolvedValue(new Bool({ val: pasteAsPng }));
            const file = new File([pngBytes], filename, { type });
            const html = await pasteData({}, [file]);
            expect(html).toMatch(new RegExp(`^<img src="paste-[0-9a-f]{40}\\.${extension}">$`));
        },
    );
}

test.each(imagePreferences)(
    "pasting a JPEG named image.png keeps the base name for $extension",
    async ({ pasteAsPng, extension }) => {
        vi.mocked(convertPastedImage).mockResolvedValue(new ConvertPastedImageResponse({ data: pngBytes }));
        vi.mocked(getConfigBool).mockResolvedValue(new Bool({ val: pasteAsPng }));
        const file = new File([pngBytes], "image.png", { type: "image/jpeg" });
        const html = await pasteData({}, [file]);
        expect(html).toBe(`<img src="image.${extension}">`);
    },
);

test.each(imagePreferences)(
    "dropping image.png keeps the base name for $extension",
    async ({ pasteAsPng, extension }) => {
        vi.mocked(convertPastedImage).mockResolvedValue(new ConvertPastedImageResponse({ data: pngBytes }));
        vi.mocked(getConfigBool).mockResolvedValue(new Bool({ val: pasteAsPng }));
        const data = new TestDataTransfer({});
        data.files = [new File([pngBytes], "image.png", { type: "image/png" })];
        const event = new DragEvent("drop", { dataTransfer: data as unknown as DataTransfer });
        document.createElement("div").dispatchEvent(event);

        await handleDrop(event);

        expect(pasteHTML).toHaveBeenCalledExactlyOnceWith(`<img src="image.${extension}">`, true, expect.any(Boolean));
    },
);

test("pasting two PNG files inserts the first one", async () => {
    vi.mocked(convertPastedImage).mockResolvedValue(new ConvertPastedImageResponse({ data: pngBytes }));
    const first = new File([pngBytes], "first.png", { type: "image/png" });
    const second = new File([pngBytes], "second.png", { type: "image/png" });

    expect(await pasteData({}, [first, second])).toBe("<img src=\"first.jpg\">");
});

test("pasting a local image URL takes precedence over a clipboard file named image.png", async () => {
    const url = "file://localhost/Pictures/screenshot.png";
    vi.mocked(addMediaFromUrl).mockResolvedValue(new AddMediaFromUrlResponse({ filename: "screenshot.png" }));
    const file = new File([pngBytes], "image.png", { type: "image/png" });

    const html = await pasteData({ "text/uri-list": url }, [file]);

    expect(addMediaFromUrl).toHaveBeenCalledExactlyOnceWith({ url });
    expect(html).toBe("<img src=\"screenshot.png\">");
    expect(addMediaFile).not.toHaveBeenCalled();
});
