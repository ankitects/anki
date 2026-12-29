// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { Notetype_Field } from "@generated/anki/notetypes_pb";
import { expect, test } from "vitest";

import { copyFields } from "./copy-fields";

function field(name: string, id?: bigint): Notetype_Field {
    return new Notetype_Field({ name, config: { id } });
}

const oldFields = [field("Front", 1n), field("Back", 2n)];

test("text follows a renamed field when another field is added before it", () => {
    const newFields = [field("Front", 1n), field("C", 3n), field("B", 2n)];

    expect(copyFields(oldFields, ["foo", "bar"], newFields, true)).toEqual(["foo", "", "bar"]);
});

test("text follows a renamed field when a new field takes its old name", () => {
    const newFields = [field("Front", 1n), field("Back", 3n), field("B", 2n)];

    expect(copyFields(oldFields, ["foo", "bar"], newFields, true)).toEqual(["foo", "", "bar"]);
});

test("fields are matched by name, then position, when the notetype is different", () => {
    // a copied notetype has the same field IDs
    const newFields = [field("Back", 1n), field("Text", 2n), field("Extra", 3n)];

    expect(copyFields(oldFields, ["foo", "bar"], newFields, false)).toEqual(["bar", "foo", ""]);
});

test("fields without IDs are matched by name, then position", () => {
    const newFields = [field("A"), field("Back")];

    expect(copyFields([field("Front"), field("Back")], ["foo", "bar"], newFields, true)).toEqual(["foo", "bar"]);
});

test("values that do not fit are dropped", () => {
    expect(copyFields(oldFields, ["foo", "bar"], [field("Text", 3n)], true)).toEqual(["foo"]);
});
