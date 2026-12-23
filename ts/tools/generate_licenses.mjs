// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

import { init } from "license-checker-rseidelsohn";
import { sep } from "node:path";
import { promisify } from "node:util";

const licenses = await promisify(init)({
    start: process.cwd(),
    production: true,
    excludePackages: "anki",
    relativeLicensePath: true,
    relativeModulePath: true,
});

for (const entry of Object.values(licenses)) {
    for (const key of ["path", "licenseFile", "noticeFile"]) {
        if (entry[key]) {
            entry[key] = entry[key].replaceAll(sep, "/");
        }
    }
}

process.stdout.write(JSON.stringify(licenses, null, 4) + "\n\n");
