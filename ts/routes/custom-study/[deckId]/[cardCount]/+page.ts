// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
import { customStudyDefaults } from "@generated/backend";

import type { PageLoad } from "./$types";

export const load = (async ({ params }) => {
    const deckId = BigInt(params.deckId);
    const defaults = await customStudyDefaults({ deckId });
    return { deckId, cardCount: Number(params.cardCount), defaults };
}) satisfies PageLoad;
