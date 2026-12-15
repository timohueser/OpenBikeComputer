<!-- The picture of a signed route or a trail: the cover of a route in the live set of route pictures, else its line on
     one light ground in both themes. The line has the colour of the route, or of its trail. -->
<script lang="ts">
    import { holdCover, type RouteCover } from '../../lib/covers/route-pictures';
    import CoverPicture from '../../lib/covers/CoverPicture.svelte';
    import { SIGNED_GROUND } from '../../lib/planner/route-colors';
    import { lineColor, type SignedItem, type TrailItem } from '../routes/filter';

    let { item, row = false, held = true, oncover }: {
        item: SignedItem | TrailItem;
        /** The row image of the cover, for a list row. */
        row?: boolean;
        /** When false, the picture loads no cover and shows the line. */
        held?: boolean;
        /** The credits of the set when the cover shows, and undefined when that cover goes. */
        oncover?: (credits: string[] | undefined) => void;
    } = $props();

    const colour = $derived(lineColor(item));
    // The far line of a trail breaks between its pieces.
    const breaks = $derived.by(() => {
        if (item.kind !== 'trail') return undefined;
        let at = 0;
        return item.pieces.slice(0, -1).map(piece => at += piece.length);
    });
    let cover = $state.raw<RouteCover>();
    // A picture that goes, or that holds no more, stops its load, and the last one closes the bitmap. A trail has no cover.
    $effect(() => {
        cover = undefined;
        if (item.kind === 'trail' || !held) return;
        const { cover: loading, release } = holdCover(item.record, row);
        let live = true, shown = false;
        void loading.then(found => {
            if (!live || !found) return;
            cover = found;
            shown = true;
            oncover?.(found.credits);
        });
        return () => {
            live = false;
            if (shown) oncover?.(undefined);
            release();
        };
    });
</script>

<!-- A row clears the ground of its cover and shows its own, so the wrapper carries the ground as well. -->
<div style:--route={colour} style:--parchment={SIGNED_GROUND} style:background={SIGNED_GROUND}>
    <!-- A trail has no start: its far pieces have no order. -->
<CoverPicture shown={cover} summary={item.summary} {breaks} {colour} start={item.kind !== 'trail'} />
</div>

<style>
    div {
        height: 100%;
    }
</style>
