<script lang="ts">
    /** The disc of a highlighted place: its icon in ink on `--place-disc` with an ink outline, with a count badge for
     * several places. A button that holds it lifts it on hover. With `grow`, it grows from the size of a map dot when it
     * shows. `--disc-size` sets its size where it stands in a line of text. */
    let { icon, count = 1, grow = false }: { icon: string; count?: number; grow?: boolean } = $props();
</script>

<span class="place-disc" class:grow>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d={icon} /></svg>
    {#if count > 1}<b>{count > 99 ? '99+' : count}</b>{/if}
</span>

<style>
    .place-disc {
        position: relative; display: grid; place-items: center; box-sizing: border-box;
        width: var(--disc-size, 30px); height: var(--disc-size, 30px); border: 1.5px solid var(--ink); border-radius: 50%;
        color: var(--on-amber); background: var(--place-disc); transition: transform var(--tint) var(--arrive);
    }
    svg { display: block; width: 54%; height: 54%; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
    /* `BADGE` of `place-groups.ts` holds the place and the widths of the badge, so that no other mark covers it. */
    b {
        position: absolute; left: 19.5px; top: -6.5px; box-sizing: border-box; min-width: 14px; height: 14px; padding: 0 3px;
        border: 1px solid var(--ink); border-radius: 7px; color: var(--ink); background: var(--panel);
        font: 700 9px/12px var(--sans); font-variant-numeric: tabular-nums; text-align: center;
    }
    /* No end frame: the disc grows to its size of the moment, such as the lift of a hover. */
    .grow { animation: grow var(--tint) var(--arrive); }
    @keyframes grow { from { transform: scale(0.35); } }

    @media (hover: hover) and (pointer: fine) {
        :global(button:hover) > .place-disc { transform: scale(1.1); }
    }
    @media (prefers-reduced-motion: reduce) {
        .place-disc { transform: none !important; animation: none; }
    }
</style>
