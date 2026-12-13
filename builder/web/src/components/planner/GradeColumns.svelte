<svelte:options namespace="svg" />

<script lang="ts">
    import { gradeBands, gradeColumns } from '../../lib/planner/grade-data';
    import type { ProfileSample } from '../../lib/planner/profile-data';

    /** The grade of a profile as columns in the colours of `gradeBands`, cut to the area under its line. For an `svg` in
     * the box of `profilePaths` that shows the stretch `from`–`to` at `width` pixels. */
    let { samples, grades, area, from = 0, to = 1, width, dark = false }: {
        samples: readonly ProfileSample[];
        /** The grade of each segment of the samples (`profileGrades`). */
        grades: readonly (number | null)[];
        /** The area path of `profilePaths`. */
        area: string;
        from?: number;
        to?: number;
        width: number;
        dark?: boolean;
    } = $props();

    /** The width of a column in pixels, as the profile on the boards draws it. */
    const COLUMN_PX = 6;
    const uid = $props.id();
    const paths = $derived.by(() => {
        const count = Math.max(1, Math.round(width / COLUMN_PX)), x = (column: number) => (from + (to - from) * column / count) * 1000;
        const bands = gradeColumns(samples, grades, from, to, count), found = gradeBands.map(() => '');
        // Neighbouring columns of one band are one bar.
        for (let i = 0, j = 0; i < count; i = j) {
            while (j < count && bands[j] === bands[i]) j++;
            if (bands[i] >= 0) found[bands[i]] += `M${x(i)} 0H${x(j)}V105H${x(i)}Z`;
        }
        return found;
    });
</script>

<defs><clipPath id={uid}><path d={area} /></clipPath></defs>
<!-- Sharp edges: two bars side by side leave no light seam between them. -->
<g clip-path={`url(#${uid})`} shape-rendering="crispEdges">
    {#each paths as d, band (band)}
        {#if d}<path {d} fill={dark ? gradeBands[band].dark : gradeBands[band].color} />{/if}
    {/each}
</g>
