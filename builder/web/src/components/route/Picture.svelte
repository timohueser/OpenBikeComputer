<script lang="ts">
    import Credits from '../planner/Credits.svelte';
    import RouteMap from './RouteMap.svelte';
    import Cover from '../../lib/covers/Cover.svelte';
    import CoverPicture from '../../lib/covers/CoverPicture.svelte';
    import { HEIGHT, settled, wantCover, WIDTH } from '../../lib/covers/job';
    import type { CoverPoints, CoverRecord, Summary } from '../../lib/library/records';
    import type { Library } from '../../lib/library/store';
    import { creditsWith } from '../../lib/planner/map-setup';
    import type { RoutePlace } from '../../lib/planner/place-index';

    /** The large picture of a detail page: the whole cover with the map beside it at the same height, or the map alone
     * with no cover. The cover is as high as the frame, but no higher than leaves a third of the width to the map; the
     * place under a lower picture stays free. When the map would get less than MAP_PX, the cover is large and cut, and
     * the map is small in a corner; a click on the small one swaps them, and only the large one shows the pins and the
     * places. An open place makes the small map large, and a click on the small cover closes the place. The pointer is
     * a share of the summary line from 0 to 1, so the cover and the map mark the same place. A signed route brings its own
     * cover, and the picture reads no library. With `map`, the map takes the large place first. */
    let { library, id, signed, summary, ride = false, map = false, pins = [], photos = [], onphoto, mark, onpoint, part, lit,
        routePlaces = [], litPlaces = $bindable([]), openPlaceId = $bindable(null) }: {
        library?: Library;
        /** The id of a route or the key of a ride. */
        id?: string;
        /** The cover of a signed route with the summary of its points, the colour of its line on the cover, and the credits
         * of the route. */
        signed?: { cover?: { bitmap: ImageBitmap; points: CoverPoints; summary: Summary; credits: string[] }; colour: string; credits: string[] };
        summary: Summary;
        ride?: boolean;
        map?: boolean;
        pins?: { share: number; label: string; number?: number }[];
        /** The photos of a ride at shares of the summary line: marks on the cover and on the map, where the pins show. */
        photos?: { id: string; url: string; share: number }[];
        onphoto?: (id: string) => void;
        mark?: number;
        onpoint: (share: number | null) => void;
        /** The stretch that the map fits. */
        part?: [number, number] | null;
        /** The stretch that the cover and the map mark, with the rest of the line paler. */
        lit?: [number, number] | null;
        routePlaces?: RoutePlace[];
        litPlaces?: string[];
        openPlaceId?: string | null;
    } = $props();

    let cover = $state.raw<CoverRecord>(), swapped = $state(false);
    const covered = $derived(signed ? !!signed.cover : !!cover?.image);
    // The small map draws the basemap too. A cover made before its credits were kept has the credits of the release.
    const credits = $derived(creditsWith(signed ? [...signed.cover?.credits ?? [], ...signed.credits] : cover?.credits ?? []));
    // A cover takes the large place, or with `map` the map, unless the rider swapped by hand.
    const mapLarge = $derived(!covered || swapped !== map);
    /** The least width of the map beside the cover, and the gap between the cards of the page. */
    const MAP_PX = 260, GAP_PX = 14;
    let width = $state(0), height = $state(0);
    // The cards have a border of 1 px. A CSS container query cannot compare the width with a share of the height, so
    // the part measures its box.
    const coverHeight = $derived(Math.min(height, Math.round((width * 2 / 3 - GAP_PX - 2) * HEIGHT / WIDTH) + 2));
    const coverWidth = $derived(Math.round((coverHeight - 2) * WIDTH / HEIGHT) + 2);
    const side = $derived(covered && width - coverWidth - GAP_PX >= MAP_PX);
    const mapShown = $derived(side || mapLarge);
    // The small cover over the corner of the large map, with its inset: the popup of a place keeps clear of it.
    let small = $state<[number, number]>([0, 0]);
    const corner = $derived<[number, number]>(covered && !side && mapLarge ? [small[0] + 12, small[1] + 12] : [0, 0]);

    $effect(() => { if (openPlaceId && !mapShown) swapped = !map; });

    // The cover takes metres along its own line: a signed cover has the line of its record.
    const length = $derived(signed?.cover?.summary.lengthM ?? summary.lengthM);
    const coverPins = $derived(side || !mapLarge ? pins : []);
    const coverMark = $derived(mark === undefined ? undefined : mark * length);
    const coverPart = $derived<[number, number] | undefined>(lit ? [lit[0] * length, lit[1] * length] : undefined);
    const point = (metres: number | null) => onpoint(metres === null || !length ? null : metres / length);

    $effect(() => {
        const target = id;
        if (!library || target === undefined) return;
        let live = true;
        [cover, swapped] = [undefined, false];
        const load = async (first: boolean) => {
            const [item, stored] = await Promise.all([library.item(target), library.cover(target)]);
            if (!live) return;
            cover = stored;
            // Also the cover of an earlier line, which shows until the new one arrives.
            if (first && item?.summary && !settled(item, stored)) wantCover(target, 'page');
        };
        void load(true);
        const stop = library.onChange((store, key) => { if (key === target && store !== 'state') void load(false); });
        return () => { live = false; stop(); };
    });
</script>

<div class="picture" class:side class:map-large={!side && mapLarge} bind:clientWidth={width} bind:clientHeight={height}
    style:--cover-width={`${coverWidth}px`} style:--map-left={`${coverWidth + GAP_PX}px`} style:--cover-height={`${coverHeight}px`}>
    <div class="cards">
        {#if covered}
            <div class="slot cover" bind:offsetWidth={small[0]} bind:offsetHeight={small[1]}>
                {#if signed?.cover}
                    <CoverPicture shown={signed.cover} colour={signed.colour} pins={coverPins} mark={coverMark} part={coverPart} onpoint={point} />
                {:else if library && id !== undefined}
                    <Cover {library} {id} place="page" pins={coverPins} photos={side || !mapLarge ? photos : []} {onphoto} mark={coverMark} part={coverPart} onpoint={point} />
                {/if}
                {#if !side && mapLarge}<button type="button" class="swap" aria-label="Show the picture large" onclick={() => { swapped = map; openPlaceId = null; }}></button>{/if}
            </div>
        {/if}
        <div class="slot map">
            <RouteMap {summary} {ride} pins={mapShown ? pins : []} photos={mapShown ? photos : []} {onphoto} {mark} {onpoint} fitTo={part} {lit}
                routePlaces={mapShown ? routePlaces : []} bind:litPlaces bind:openPlaceId {corner} />
            {#if !side && !mapLarge}<button type="button" class="swap" aria-label="Show the map large" onclick={() => swapped = !map}></button>{/if}
        </div>
        <!-- The map has the credit of the base map behind its own button; this button has the rest, such as the terrain. -->
        <!-- On a phone it can stand over a link of the popup of a place. -->
        {#if !openPlaceId}<Credits {credits} side="left" />{/if}
    </div>
</div>

<style>
    .picture {
        position: relative;
    }
    .cards {
        position: absolute;
        inset: 0;
    }
    .side .cards {
        bottom: auto;
        height: var(--cover-height);
    }
    /* A card fills the picture, or with `side` the cover is on the left and the map beside it; the small place is a
     * corner of the large card. */
    .slot {
        position: absolute;
        inset: 0;
        box-sizing: border-box;
        overflow: hidden;
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
        background: var(--parchment);
    }
    .side .cover {
        width: var(--cover-width);
    }
    .side .map {
        left: var(--map-left);
    }
    .picture:not(.map-large, .side) .map, .map-large .cover {
        inset: auto 12px 12px auto;
        z-index: 2;
        width: 180px;
        height: 110px;
        border: 1.5px solid var(--ink);
    }
    /* The attribution shows with the map in the large place. */
    .picture:not(.map-large, .side) .map :global(.maplibregl-ctrl-attrib) {
        display: none;
    }
    .swap {
        position: absolute;
        z-index: 3;
        inset: 0;
        padding: 0;
        border: 0;
        background: none;
    }
    @media (max-width: 760px) {
        .picture {
            order: -1;
            aspect-ratio: 3 / 2;
        }
        .picture:not(.map-large, .side) .map, .map-large .cover {
            width: 120px;
            height: 80px;
        }
    }
</style>
