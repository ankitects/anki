<!--
Copyright: Anki Software, LLC and contributors
License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
-->
<script lang="ts">
    import "./custom-study-base.scss";

    import type { CustomStudyDefaultsResponse } from "@generated/anki/scheduler_pb";
    import { customStudy } from "@generated/backend";
    import * as tr from "@generated/ftl";
    import { bridgeCommand } from "@tslib/bridgecommand";

    import SpinBox from "#lib/components/SpinBox.svelte";

    import {
        amountSettings,
        buildRequest,
        canSubmit,
        CramKind,
        initialTagSelection,
        Mode,
    } from "./lib";
    import TagLimit from "./TagLimit.svelte";

    export let deckId: bigint;
    export let cardCount: number;
    export let defaults: CustomStudyDefaultsResponse;

    const modes = [
        [Mode.NewLimit, tr.customStudyIncreaseTodaysNewCardLimit()],
        [Mode.ReviewLimit, tr.customStudyIncreaseTodaysReviewCardLimit()],
        [Mode.Forgot, tr.customStudyReviewForgottenCards()],
        [Mode.Ahead, tr.customStudyReviewAhead()],
        [Mode.Preview, tr.customStudyPreviewNewCards()],
        [Mode.Cram, tr.customStudyStudyByCardStateOrTag()],
    ] as const;

    const cramKinds = [
        [CramKind.NEW, tr.customStudyNewCardsOnly()],
        [CramKind.DUE, tr.customStudyDueCardsOnly()],
        [CramKind.REVIEW, tr.customStudyAllReviewCardsInRandomOrder()],
        [CramKind.ALL, tr.customStudyAllCardsInRandomOrderDont()],
    ] as const;

    let mode = Mode.NewLimit;
    let amount = amountSettings(mode, defaults).initial;
    let cramKind = CramKind.NEW;
    let tags = initialTagSelection(defaults.tags);
    let choosingTags = false;
    let submitting = false;

    $: settings = amountSettings(mode, defaults);

    function selectMode(newMode: Mode): void {
        mode = newMode;
        amount = amountSettings(mode, defaults).initial;
    }

    function withChildren(parent: number, children: number): string {
        return children
            ? `${parent} ${tr.customStudyAvailableChildCount({ count: children })}`
            : `${parent}`;
    }

    function availableText(mode: Mode): string {
        if (mode === Mode.NewLimit) {
            return tr.customStudyAvailableNewCards2({
                countString: withChildren(
                    defaults.availableNew,
                    defaults.availableNewInChildren,
                ),
            });
        } else if (mode === Mode.ReviewLimit) {
            return tr.customStudyAvailableReviewCards2({
                countString: withChildren(
                    defaults.availableReview,
                    defaults.availableReviewInChildren,
                ),
            });
        }
        return "";
    }

    function textBefore(mode: Mode): string {
        return {
            [Mode.NewLimit]: tr.customStudyIncreaseTodaysNewCardLimitBy(),
            [Mode.ReviewLimit]: tr.customStudyIncreaseTodaysReviewLimitBy(),
            [Mode.Forgot]: tr.customStudyReviewCardsForgottenInLast(),
            [Mode.Ahead]: tr.customStudyReviewAheadBy(),
            [Mode.Preview]: tr.customStudyPreviewNewCardsAddedInThe(),
            [Mode.Cram]: tr.customStudySelect(),
        }[mode];
    }

    function textAfter(mode: Mode, count: number): string {
        if (mode === Mode.NewLimit || mode === Mode.ReviewLimit) {
            return tr.customStudyCards({ count });
        } else if (mode === Mode.Cram) {
            return tr.customStudyCardsFromTheDeck({ count });
        }
        return tr.customStudyDays({ count });
    }

    async function create(): Promise<void> {
        submitting = true;
        try {
            await customStudy(buildRequest({ deckId, mode, amount, cramKind, tags }), {
                alertOnError: false,
            });
            bridgeCommand("close");
        } catch (error) {
            // keep the screen open, as the cause was most likely an empty search
            // result, which the user can remedy
            alert(error instanceof Error ? error.message : error);
            choosingTags = false;
            submitting = false;
        }
    }

    function submit(): void {
        if (mode === Mode.Cram) {
            choosingTags = true;
        } else {
            create();
        }
    }

    function focus(element: HTMLInputElement, enabled: boolean): void {
        if (enabled) {
            element.focus();
        }
    }
</script>

{#if choosingTags}
    <TagLimit
        names={defaults.tags.map((tag) => tag.name)}
        bind:selection={tags}
        {submitting}
        on:accept={create}
        on:cancel={() => (choosingTags = false)}
    />
{:else}
    <form on:submit|preventDefault={submit}>
        <fieldset>
            <legend class="visually-hidden">{tr.actionsCustomStudy()}</legend>
            {#each modes as [value, label]}
                <label>
                    <input
                        type="radio"
                        name="mode"
                        checked={mode === value}
                        on:change={() => selectMode(value)}
                        use:focus={mode === value}
                    />
                    {label}
                </label>
            {/each}
        </fieldset>

        <div class="details">
            {#if availableText(mode)}
                <p>{availableText(mode)}</p>
            {/if}
            <label class="amount">
                <span>{textBefore(mode)}</span>
                <span class="spin">
                    <SpinBox
                        bind:value={amount}
                        min={settings.min}
                        max={settings.max}
                    />
                </span>
                <span>{textAfter(mode, amount)}</span>
            </label>
            {#if mode === Mode.Cram}
                <fieldset>
                    <legend class="visually-hidden">
                        {tr.customStudyStudyByCardStateOrTag()}
                    </legend>
                    {#each cramKinds as [value, label]}
                        <label>
                            <input type="radio" bind:group={cramKind} {value} />
                            {label}
                        </label>
                    {/each}
                </fieldset>
            {/if}
        </div>

        <div class="buttons">
            <button type="button" class="btn" on:click={() => bridgeCommand("close")}>
                {tr.actionsCancel()}
            </button>
            <button
                type="submit"
                class="btn btn-primary"
                disabled={submitting || !canSubmit(mode, cardCount)}
            >
                {mode === Mode.Cram ? tr.customStudyChooseTags() : tr.customStudyOk()}
            </button>
        </div>
    </form>
{/if}

<style lang="scss">
    form {
        display: flex;
        flex-direction: column;
        gap: 1em;
        padding: 1em;
    }

    fieldset label {
        display: flex;
        align-items: center;
        gap: 0.5em;
        padding-block: 0.15em;
    }

    .details {
        border: 1px solid var(--border);
        border-radius: var(--border-radius);
        padding: 1em;
    }

    .amount {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5em;
    }

    .spin {
        width: 7em;
    }

    .buttons {
        display: flex;
        justify-content: end;
        gap: 0.5em;
    }
</style>
