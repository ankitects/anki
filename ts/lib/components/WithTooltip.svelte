<!--
    Copyright: Anki Software, LLC and contributors
    License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
-->
<script lang="ts">
    import { trustedHTML } from "@tslib/trusted-types";
    import Tooltip from "bootstrap/js/dist/tooltip";
    import { onDestroy } from "svelte";

    type TriggerType =
        | "hover focus"
        | "click"
        | "hover"
        | "focus"
        | "manual"
        | "click hover"
        | "click focus"
        | "click hover focus";

    export let tooltip: string;
    export let trigger: TriggerType = "hover focus";

    export let placement: "auto" | "top" | "bottom" | "left" | "right" = "top";
    export let html = false;
    export let offset: Tooltip.Offset = [0, 0];
    export let showDelay = 0;
    export let hideDelay = 0;

    let tooltipElement: HTMLElement;

    let tooltipObject: Tooltip;
    function createTooltip(element: HTMLElement): void {
        tooltipElement = element;
        element.title = tooltip;
        tooltipObject = new Tooltip(element, {
            placement,
            html,
            offset,
            delay: { show: showDelay, hide: hideDelay },
            trigger,
            // @types/bootstrap types this as () => void
            sanitizeFn: ((html: string) =>
                trustedHTML(html)) as unknown as Tooltip.Options["sanitizeFn"],
        });
    }

    onDestroy(() => {
        tooltipElement?.addEventListener("hidden.bs.tooltip", () => {
            tooltipObject?.dispose();
        });
        tooltipObject?.hide();
    });
</script>

<slot {createTooltip} {tooltipObject} />

<style lang="scss">
    /* tooltip is inserted under the body tag
    /* long tooltips can cause x-overflow */
    :global(body) {
        overflow-x: hidden;
    }
</style>
