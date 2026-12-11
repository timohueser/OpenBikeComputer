<script lang="ts">
    import type { Snippet } from 'svelte';
    import { router } from '../../lib/router.svelte';
    import { ROUTES } from '../../lib/routes';
    import { formatHeight } from '../../lib/settings/format';
    import Icon from '../../lib/ui/Icon.svelte';
    import type { HomeView, Slot } from './views';

    let { view, active, pending, problem, choose, children }: {
        view: HomeView;
        active: Slot;
        pending: boolean;
        problem: boolean;
        choose: (slot: Slot) => void;
        children: Snippet;
    } = $props();

    const periods = { morning: 'Morning', noon: 'Noon', evening: 'Evening', night: 'Night' };
    const slots = Object.keys(periods) as Slot[];
    const compass = ['N', 'NNE', 'NE', 'ENE', 'E', 'ESE', 'SE', 'SSE', 'S', 'SSW', 'SW', 'WSW', 'W', 'WNW', 'NW', 'NNW'];
    const direction = $derived(view.heading === undefined ? undefined
        : `${Math.round(view.heading) % 360}° ${compass[Math.round(view.heading / 22.5) % 16]}`);
    let panel: HTMLDetailsElement;

    function dismiss(event: Event) {
        if (panel.open && !panel.contains(event.target as Node)) panel.open = false;
    }

    function escape(event: KeyboardEvent) {
        if (event.key !== 'Escape' || !panel.open) return;
        panel.open = false;
        panel.querySelector('summary')?.focus();
    }
</script>

<svelte:window onpointerdown={dismiss} onfocusin={dismiss} onkeydown={escape} />

<div class="identity">
    {#if direction}
        <svg class="compass" viewBox="0 0 76 76" role="img" aria-label={`Looking ${direction}`}>
            <title>Looking {direction}</title>
            <text x="38" y="11" fill="currentColor" text-anchor="middle" font-weight="700" font-size="12">N</text>
            <g transform="translate(38 42)" stroke="currentColor" fill="none">
                <path d="M7.4 -27.5 A28.5 28.5 0 1 1 -7.4 -27.5" opacity=".8"/>
                {#each Array(35) as _, i}
                    {@const major = (i + 1) % 9 === 0}
                    <path transform={`rotate(${(i + 1) * 10})`} d={major ? 'M0 -28V-22' : 'M0 -28V-25.5'} opacity={major ? 1 : 0.65} />
                {/each}
                <g transform={`rotate(${view.heading})`} stroke="none">
                    <path d="M0 -24L6 0H-6Z" fill="var(--amber)" />
                    <path d="M0 21L6 0H-6Z" fill="currentColor" />
                    <circle r="2.1" fill="var(--on-amber)"/>
                </g>
            </g>
        </svg>
    {/if}
    <div>
        <h2>{view.name}{#if view.elevation}<span>{formatHeight(view.elevation.metres)}</span>{/if}</h2>
        <p>{view.region}</p>
    </div>
</div>
<div class="actions">
    <button type="button" class="plan" onclick={() => router.go(`${ROUTES.planner}/new`, { place: { lon: view.lon, lat: view.lat } })}>
        Plan a route here <Icon name="arrow" size={17} />
    </button>
    <details bind:this={panel}>
        <summary aria-label="TrailView lighting and data credits" title="Change the light or see data credits">
            <Icon name="mountain" size={18} /> TrailView <Icon name="up" size={15} />
        </summary>
        <div class="panel obc-float">
            <strong>TrailView</strong>
            <div class="light" role="group" aria-label="Light in TrailView" aria-busy={pending}>
                <span aria-live="polite">{problem ? 'Try again' : pending ? 'Loading…' : periods[active]}</span>
                {#each slots as slot}
                    {#if slot !== 'night' || view.night}
                        <button type="button" aria-label={periods[slot]} title={periods[slot]} aria-pressed={slot === active} onclick={() => choose(slot)}>
                            {#if slot === 'morning' || slot === 'evening'}
                                <svg width="23" height="23" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                    <path d="M2 17h20M5 21h14M6 17a6 6 0 0 1 12 0M3.3 8.3l2.2 2.2m13 0 2.2-2.2M12 2v6"/>
                                    <path d={slot === 'morning' ? 'm9 5 3-3 3 3' : 'm9 5 3 3 3-3'}/>
                                </svg>
                            {:else}
                                <Icon name={slot === 'noon' ? 'sun' : 'moon'} size={22}/>
                            {/if}
                        </button>
                    {/if}
                {/each}
            </div>
            {#if direction}<p>Looking {direction}</p>{/if}
            <p>{Math.abs(view.lat).toFixed(4)}° {view.lat < 0 ? 'S' : 'N'} &nbsp; {Math.abs(view.lon).toFixed(4)}° {view.lon < 0 ? 'W' : 'E'}</p>
            {@render children()}
        </div>
    </details>
</div>

<style>
    .identity, .actions, button, summary, .light {
        display: flex;
        align-items: center;
    }
    .identity {
        gap: 12px;
        overflow-wrap: anywhere;
    }
    .compass {
        width: 62px;
        height: 62px;
        margin-left: -5px;
        flex-shrink: 0;
    }
    h2 {
        display: flex;
        align-items: baseline;
        flex-wrap: wrap;
        gap: 2px 12px;
        margin: 0;
        font: 700 26px/1.16 var(--sans);
        letter-spacing: -0.02em;
    }
    h2 span {
        font: 500 15px var(--mono);
        letter-spacing: 0;
        white-space: nowrap;
    }
    p {
        margin: 3px 0 0;
        font: 400 16px/1.3 var(--sans);
    }
    .actions {
        justify-content: space-between;
        gap: 22px;
        margin-top: 8px;
        padding-top: 3px;
        border-top: 1px solid color-mix(in srgb, currentColor 35%, transparent);
    }
    button, summary {
        gap: 5px;
        min-height: 36px;
        border: 0;
        background: none;
        padding: 0;
        color: inherit;
        font: 600 15px var(--sans);
        text-shadow: inherit;
        cursor: pointer;
    }
    .plan, summary:hover, details[open] summary {
        text-decoration: underline;
        text-underline-offset: 4px;
    }
    .plan:hover {
        text-decoration-thickness: 2px;
    }
    @media (prefers-reduced-motion: no-preference) {
        .plan :global(svg) {
            transition: transform var(--open) var(--arrive);
        }
        .plan:hover :global(svg) {
            transform: translateX(3px);
        }
        details[open] .panel {
            animation: appear var(--open) var(--arrive);
        }
    }
    @keyframes appear {
        from { opacity: 0; transform: translateY(4px); }
    }
    summary {
        list-style: none;
        font: 500 14px var(--sans);
    }
    summary::-webkit-details-marker {
        display: none;
    }
    details[open] summary :global(svg:last-child) {
        transform: rotate(180deg);
    }
    :is(button, summary):focus-visible {
        outline-color: currentColor;
    }
    .panel {
        position: absolute;
        bottom: calc(100% + 10px);
        right: 0;
        width: min(330px, 100vw - 32px);
        /* Keep the panel inside the landscape, including the gap on either side. */
        max-height: min(310px, 46svh, var(--space) - var(--caption-bottom) - 20px);
        overflow: auto;
        padding: 14px 16px 6px;
        font: 400 14px/1.5 var(--sans);
        color: var(--ink);
        background: var(--panel);
        text-shadow: none;
    }
    .panel p {
        margin: 0;
        font: 400 13px/1.7 var(--mono);
        color: var(--ink-soft);
    }
    .light {
        margin: 6px 0 10px;
    }
    .light span {
        margin-right: auto;
    }
    .light button {
        justify-content: center;
        width: 44px;
        min-height: 42px;
        border-radius: var(--radius-control);
    }
    .light button:hover {
        background: var(--tan-1);
    }
    .light button[aria-pressed=true] {
        background: var(--amber);
        color: var(--on-amber);
    }
    @media (max-width: 760px) {
        h2 {
            font-size: 24px;
        }
        .actions {
            gap: 10px;
        }
        button, summary {
            min-height: 42px;
        }
    }
    @media (max-width: 370px) {
        summary :global(svg:first-child) {
            display: none;
        }
        h2 {
            font-size: 21px;
        }
        h2 span {
            font-size: 13px;
        }
    }
</style>
