// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import type { Notetype_Field } from "@generated/anki/notetypes_pb";

/**
 * Arrange the non-empty values of a note to fit a different or modified notetype.
 *
 * If the notetype was modified, fields are matched by their ID first, as they
 * may have been renamed or moved. The rest are matched by name, then by position.
 */
export function copyFields(
    oldFields: Notetype_Field[],
    oldValues: string[],
    newFields: Notetype_Field[],
    sameNotetype: boolean,
): string[] {
    const newValues: string[] = newFields.map(() => "");
    const oldOrds = new Set([...oldFields.keys()].filter((ord) => oldValues[ord]));
    const newOrds = new Set(newFields.keys());

    function copyField(oldOrd: number, newOrd: number): void {
        newValues[newOrd] = oldValues[oldOrd];
        oldOrds.delete(oldOrd);
        newOrds.delete(newOrd);
    }

    function copyMatching(
        key: (field: Notetype_Field) => string | bigint | undefined,
    ): void {
        for (const oldOrd of [...oldOrds]) {
            const value = key(oldFields[oldOrd]);
            const newOrd = [...newOrds].find((ord) => key(newFields[ord]) === value);
            if (value !== undefined && newOrd !== undefined) {
                copyField(oldOrd, newOrd);
            }
        }
    }

    if (sameNotetype) {
        copyMatching((field) => field.config?.id);
    }
    copyMatching((field) => field.name);
    const remainingNewOrds = [...newOrds];
    for (const [index, oldOrd] of [...oldOrds].entries()) {
        if (index < remainingNewOrds.length) {
            copyField(oldOrd, remainingNewOrds[index]);
        }
    }

    return newValues;
}
