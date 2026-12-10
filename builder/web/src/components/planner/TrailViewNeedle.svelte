<svelte:options namespace="svg" />

<script lang="ts">
    /** The compass needle of the device, pointing up about the origin: `length` to the tip and to the tail, `width` to
     * each side, and a hub of radius `hub`, with a dot when the hub is large enough to hold one. */
    let { length, width, hub }: { length: number; width: number; hub: number } = $props();
</script>

<!-- The colours of the device's palette in both looks, as its needle has them: amber and wood at the tip, steel and
     contour at the tail, the lit side left. -->
<path d={`M0 ${-length}${-width} 0H0Z`} fill="#f4a81d" />
<path d={`M0 ${-length}V0h${width}Z`} fill="#a4501e" />
<path d={`M0 ${length}${-width} 0H0Z`} fill="#b4b4aa" />
<path d={`M0 ${length}V0h${width}Z`} fill="#5c5c55" />
<circle r={hub} fill="#1c1b14" />
{#if hub >= 3}<circle r={hub / 3} fill="#fff2d1" />{/if}
