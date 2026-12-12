<script lang="ts">
    import { dayColor } from '../../lib/planner/day-colors';
    import type { Day } from '../../lib/planner/editor';
    import { heightRange, profilePaths, sampleSlice, type ProfileSample } from '../../lib/planner/profile-data';
    import { clock, distanceIn, formatHeight } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    let { days, ends, samples, theme, onOpen, approximate }: {
        days: Day[];
        ends: (day: number) => [string, string];
        samples: readonly ProfileSample[];
        theme: 'light' | 'dark';
        onOpen: (day: number) => void;
        approximate: boolean;
    } = $props();

    const id = $props.id();
    const from = $derived(days[0].from);
    const width = $derived(days[1].to - from);
    const boundary = $derived(width > 0 ? (days[0].to - from) / width : 0);
    const section = $derived(sampleSlice(samples, from, days[1].to));
    const range = $derived(heightRange(section));
    const paths = $derived(profilePaths(section, range.low, range.high));
</script>

<div class="comparison obc-frame" aria-live="polite">
    {#each days as day}
        {@const [start, finish] = ends(day.number)}
        <button type="button" class="figures" data-day={day.number} onclick={() => onOpen(day.number)}
            aria-describedby="{id}-km-{day.number} {id}-time-{day.number}" aria-label={`Open day ${day.number}: ${start} to ${finish}`} title={`${start} → ${finish}`}>
            <strong style:color={dayColor(day.number, theme)}>Day {day.number}</strong>
            <b id="{id}-km-{day.number}" class:approximate>{distanceIn(day.distance * 1000).toFixed(1)}<small> {settings.units}</small></b>
            <small id="{id}-time-{day.number}">{clock(day.hours)} h{#if day.ascent > 0}&nbsp;· ↑ {formatHeight(day.ascent)}{/if}</small>
        </button>
    {/each}
    {#if width > 0 && paths.line}
        <svg viewBox="{from * 1000} 0 {width * 1000} 105" preserveAspectRatio="none" aria-hidden="true">
            <defs>
                <linearGradient {id} gradientUnits="userSpaceOnUse" x1={from * 1000} x2={days[1].to * 1000}>
                    {#each days as day}<stop offset={boundary} stop-color={dayColor(day.number, theme)} />{/each}
                </linearGradient>
            </defs>
            <path d={paths.area} fill="url(#{id})" opacity=".18" />
            <path d={paths.line} fill="none" stroke="url(#{id})" stroke-width="2" vector-effect="non-scaling-stroke" />
            <line x1={days[0].to * 1000} x2={days[0].to * 1000} y1="0" y2="105" stroke="currentColor" stroke-dasharray="3 3" vector-effect="non-scaling-stroke" />
        </svg>
    {/if}
</div>

<style>
    .comparison { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); width: 100%; }
    button { display: grid; justify-items: start; gap: 2px; padding: 8px 12px; color: inherit; background: none; border: 0; cursor: pointer; }
    button + button { border-left: 1px solid var(--line); }
    button:hover { background: var(--tan-1); }
    button:focus-visible { outline: 2px solid var(--ink); outline-offset: -2px; }
    strong { font: 700 14px var(--sans); }
    b { font: 700 17px var(--mono); }
    .approximate::before { content: "≈"; }
    small { font: 12px var(--mono); color: var(--ink-soft); }
    svg { grid-column: 1 / -1; width: 100%; height: 42px; }
</style>
