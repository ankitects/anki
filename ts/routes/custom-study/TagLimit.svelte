<!--
Copyright: Anki Software, LLC and contributors
License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
-->
<script lang="ts">
    import * as tr from "@generated/ftl";
    import { withCollapsedWhitespace } from "@tslib/i18n";
    import { createEventDispatcher } from "svelte";

    import type { TagSelection } from "./lib";
    import { tooManyTags } from "./lib";
    import TagList from "./TagList.svelte";

    export let names: string[];
    export let selection: TagSelection;
    export let submitting: boolean;

    const dispatch = createEventDispatcher<{ accept: void; cancel: void }>();

    // edits are only kept if the user accepts them
    let draft: TagSelection = {
        requireTags: selection.requireTags,
        included: new Set(selection.included),
        excluded: new Set(selection.excluded),
    };

    function accept(): void {
        if (tooManyTags(draft)) {
            alert(withCollapsedWhitespace(tr.errors100TagsMax()));
            return;
        }
        selection = draft;
        dispatch("accept");
    }

    // so the keyboard works right away, and Enter accepts as in the Qt dialog
    function focus(element: HTMLInputElement): void {
        element.focus();
    }

    function onKeydown(event: KeyboardEvent): void {
        if (event.key === "Escape") {
            // go back, instead of letting the webview close the whole window
            event.stopPropagation();
            dispatch("cancel");
        }
    }
</script>

<svelte:window on:keydown|capture={onKeydown} />

<form on:submit|preventDefault={accept}>
    <h1>{tr.customStudySelectiveStudy()}</h1>

    <label class="require">
        <input type="checkbox" bind:checked={draft.requireTags} use:focus />
        {tr.customStudyRequireOneOrMoreOfThese()}
    </label>
    <TagList
        label={tr.customStudyRequireOneOrMoreOfThese()}
        {names}
        bind:selected={draft.included}
        disabled={!draft.requireTags}
    />

    <div>{tr.customStudySelectTagsToExclude()}</div>
    <TagList
        label={tr.customStudySelectTagsToExclude()}
        {names}
        bind:selected={draft.excluded}
    />

    <div class="buttons">
        <button type="button" class="btn" on:click={() => dispatch("cancel")}>
            {tr.actionsCancel()}
        </button>
        <button type="submit" class="btn btn-primary" disabled={submitting}>
            {tr.customStudyOk()}
        </button>
    </div>
</form>

<style lang="scss">
    form {
        display: flex;
        flex-direction: column;
        gap: 0.5em;
        padding: 1em;
        height: 100vh;
    }

    h1 {
        font-size: 1.25em;
    }

    .require {
        display: flex;
        align-items: center;
        gap: 0.5em;
    }

    .buttons {
        display: flex;
        justify-content: end;
        gap: 0.5em;
    }
</style>
