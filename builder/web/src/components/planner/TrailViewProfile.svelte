<script lang="ts">
    import type { Snippet } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { distanceIn, heightIn, heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { heightRange, profileHeightAt, type ProfileSample } from '../../lib/planner/profile-data';

    let { profile, colours, total, shown, onHover, children }: {
        /** The height at each coordinate of the route. */
        profile: readonly ProfileSample[];
        /** The colour of each edge of the route. */
        colours: readonly string[];
        /** Route length in km. */
        total: number;
        /** The route is on the view: without it the strip holds only its keys. */
        shown: boolean;
        onHover: (progress: number | null) => void;
        /** The keys at the start of the strip. */
        children: Snippet;
    } = $props();

    const { low, high } = $derived(heightRange(profile));
    // The line in the colours of its edges, and under it the same colour, pale: one path of each for each colour. A run
    // of edges in one colour is one shape, so that no seam shows between its edges.
    const runs = $derived.by(() => {
        const paths = new Map<string, { line: string; area: string }>();
        const y = (height: number) => 105 - (height - low) / (high - low) * 100;
        let colour = '', line = '', first = 0, last = 0;
        const close = () => {
            if (!line) return;
            const path = paths.get(colour) ?? { line: '', area: '' };
            paths.set(colour, { line: path.line + line, area: `${path.area}${line}L${last} 110L${first} 110Z` });
            line = '';
        };
        for (let i = 0; i + 1 < profile.length; i++) {
            const a = profile[i], b = profile[i + 1];
            if (a.height === null || b.height === null || !colours[i]) { close(); continue; }
            if (colours[i] !== colour) close();
            if (!line) [colour, first, line] = [colours[i], a.progress * 1000, `M${a.progress * 1000} ${y(a.height)}`];
            last = b.progress * 1000;
            line += `L${last} ${y(b.height)}`;
        }
        close();
        return [...paths];
    });
    // The rider folds the plot away; the keys stay.
    let open = $state(true);
    let hover = $state<number | null>(null);
    const height = $derived(hover === null ? null : profileHeightAt(hover, profile));
    const plot = $derived(shown && open);

    function point(event: PointerEvent) {
        const box = (event.currentTarget as Element).getBoundingClientRect();
        hover = Math.max(0, Math.min(1, (event.clientX - box.left) / box.width));
        onHover(hover);
    }
    function leave() {
        hover = null;
        onHover(null);
    }
</script>

<div class="profile obc-float" class:short={!plot}>
    <div class="head">
        {@render children()}
        {#if plot}
            <p class="readout">
                {#if hover === null}Hover to follow the route{:else}<span>{distanceIn(hover * total * 1000).toFixed(1)} {settings.units}{height === null ? '' : ` · ${Math.round(heightIn(height))} ${heightUnit()}`}</span>{/if}
            </p>
        {/if}
        {#if shown}
            {@const label = open ? 'Hide the elevation profile' : 'Show the elevation profile'}
            <button type="button" class="fold" aria-label={label} title={label} onclick={() => { leave(); open = !open; }}><Icon name={open ? 'down' : 'up'} size={16} /></button>
        {/if}
    </div>
    {#if plot}
        <svg viewBox="0 0 1000 110" preserveAspectRatio="none" role="img" aria-label="Elevation profile of the route"
            onpointermove={point} onpointerdown={point} onpointerleave={leave} onpointercancel={leave}>
            {#each runs as [colour, { area }] (colour)}<path class="area" d={area} fill={colour} />{/each}
            {#each runs as [colour, { line }] (colour)}<path class="line" d={line} stroke={colour} />{/each}
            {#if hover !== null}<line class="cursor" x1={hover * 1000} x2={hover * 1000} y1="0" y2="110" />{/if}
        </svg>
    {/if}
</div>

<style>
    .profile {
        position: absolute;
        left: calc(max(12px, env(safe-area-inset-left)) + 182px);
        right: calc(max(12px, env(safe-area-inset-right)) + 44px);
        bottom: max(12px, env(safe-area-inset-bottom));
        padding: 8px 10px 6px;
    }
    /* Without its plot the strip is as long as its keys. */
    .profile.short {
        right: auto;
    }
    .head {
        display: flex;
        align-items: center;
        gap: 8px;
    }
    .readout {
        flex: 1;
        min-width: 0;
        margin: 0;
        overflow: hidden;
        color: var(--ink-soft);
        font-size: 13px;
        text-align: right;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .readout span {
        color: var(--ink);
        font-family: var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .fold {
        display: grid;
        place-items: center;
        flex: none;
        width: 28px;
        height: 28px;
        margin-left: auto;
        padding: 0;
        border: 0;
        border-radius: 4px;
        background: none;
        color: var(--ink-soft);
        cursor: pointer;
        transition: background-color var(--tint) var(--arrive);
    }
    .fold:hover {
        background: var(--tan-1);
        color: var(--ink);
    }
    .fold:focus-visible {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    svg {
        display: block;
        width: 100%;
        height: 56px;
        margin-top: 6px;
        touch-action: none;
        cursor: crosshair;
    }
    .area {
        fill-opacity: 0.2;
    }
    .line {
        fill: none;
        stroke-width: 2;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }
    .cursor {
        stroke: var(--ink);
        stroke-width: 1.5;
        stroke-dasharray: 4 4;
        vector-effect: non-scaling-stroke;
    }
    @media (max-width: 640px) {
        .profile {
            left: max(12px, env(safe-area-inset-left));
            right: max(12px, env(safe-area-inset-right));
            bottom: calc(max(12px, env(safe-area-inset-bottom)) + 152px);
        }
        /* The readout takes a line of its own under the keys. */
        .head {
            flex-wrap: wrap;
        }
        .readout {
            flex-basis: 100%;
            order: 1;
            text-align: left;
        }
    }
</style>
