<script lang="ts">
    import { gradeBands, gradePaths, profileGrades } from '../../lib/planner/grade-data';
    import { cumulative } from '../../lib/planner/geo';
    import { profileHeightAt, profilePaths, profileSamples, sampleSlice, type ProfileLine } from '../../lib/planner/profile-data';
    import { appearance } from '../../lib/theme.svelte';

    /** The shape of a climb: its heights from the foot to the top fill the box, and its line has the colour of the
     * steepness band of each segment, as the elevation row draws it. Shares are 0 to 1 of the line. */
    let { line, from, to }: { line: ProfileLine; from: number; to: number } = $props();

    /** The foot stands at FOOT of the box over its floor, so that the climb shows as a rise from the ground; the top keeps
     * HEAD units of the box of `profilePaths` free over it. */
    const FOOT = .3, HEAD = 10;
    const all = $derived(profileSamples(line));
    const samples = $derived(sampleSlice(all, from, to));
    // The slice keeps the distances of the whole line, so its grades are the elevation row's, but within 50 m of its ends,
    // where it cuts their window.
    const grades = $derived(profileGrades(samples, cumulative(line.coordinates).at(-1) ?? 0));
    const paths = $derived.by(() => {
        const foot = profileHeightAt(from, all), top = profileHeightAt(to, all);
        if (foot === null || top === null || top <= foot) return null;
        const low = foot - (top - foot) * FOOT / (1 - FOOT);
        return { area: profilePaths(samples, low, top).area, bands: gradePaths(samples, grades, low, top) };
    });
</script>

{#if paths}
    <svg viewBox={`${from * 1000} ${5 - HEAD} ${(to - from) * 1000} ${100 + HEAD}`} preserveAspectRatio="none" aria-hidden="true">
        <path class="area" d={paths.area} />
        {#each paths.bands as path, band (band)}
            {#if path}<path class="line" d={path} style:stroke={appearance.dark ? gradeBands[band].dark : gradeBands[band].color} />{/if}
        {/each}
    </svg>
{/if}

<style>
    svg {
        display: block;
        width: 100%;
        height: 100%;
    }
    .area {
        fill: color-mix(in srgb, var(--ink-faint) 16%, var(--panel));
    }
    .line {
        fill: none;
        stroke-width: 2;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }
</style>
