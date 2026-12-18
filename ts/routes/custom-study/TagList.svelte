<!--
Copyright: Anki Software, LLC and contributors
License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
-->
<script lang="ts">
    export let label: string;
    export let names: string[];
    export let selected: Set<string>;
    export let disabled = false;

    function toggle(name: string, checked: boolean): void {
        if (checked) {
            selected.add(name);
        } else {
            selected.delete(name);
        }
        selected = selected;
    }

    function onKeydown(event: KeyboardEvent): void {
        // Ctrl+D clears the list (Cmd+D on macOS), as in the Qt dialog
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "d") {
            event.preventDefault();
            selected.clear();
            selected = selected;
        }
    }
</script>

<!-- svelte-ignore a11y-no-noninteractive-element-interactions -->
<fieldset {disabled} on:keydown={onKeydown}>
    <legend class="visually-hidden">{label}</legend>
    {#each names as name}
        <label>
            <input
                type="checkbox"
                checked={selected.has(name)}
                on:change={(event) => toggle(name, event.currentTarget.checked)}
            />
            {name.replaceAll("_", " ")}
        </label>
    {/each}
</fieldset>

<style lang="scss">
    fieldset {
        flex: 1;
        min-height: 5em;
        overflow-y: auto;
        background: var(--canvas-inset);
        border: 1px solid var(--border);
        border-radius: var(--border-radius);
        padding: 0.25em 0.5em;

        &:disabled {
            opacity: 0.5;
        }
    }

    label {
        display: flex;
        align-items: center;
        gap: 0.5em;
    }
</style>
