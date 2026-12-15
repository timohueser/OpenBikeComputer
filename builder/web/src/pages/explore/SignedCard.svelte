<!-- The card of the selected signed route over the map: its line, its mark and name, what kind of route it is, its
     figures and profile, its description and official page, the credit of its source, and "Plan this route". For a row of
     the day-hike search, the figures are those of its shape, and the facts of the row show over the description. -->
<script module lang="ts">
    import { gradeName, type CatalogRecord } from '../../lib/planner/signed-routes';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import type { Figure } from '../../lib/ui/figure';

    type About = Pick<CatalogRecord, 'kind' | 'rank' | 'hardest' | 'length_m' | 'ascent_m' | 'made'>;

    /** The length and the climb of a route. */
    export const signedFigures = (record: About): Figure[] =>
        [{ text: formatDistance(record.length_m), label: 'Distance' }, { text: formatHeight(record.ascent_m), label: 'Climb', climb: true }];
    /** The hardest grade of a graded route, such as "T3". */
    export const gradeOf = (record: About) => record.kind !== 'bicycle' && record.hardest !== undefined ? gradeName(record.kind, record.hardest) : undefined;
    /** The figure of a grade. */
    export const gradeFigure = (grade: string): Figure => ({ text: grade, label: 'Path' });

    const LEVELS = ['', 'Local', 'Regional', 'National', 'International'];
    const KINDS: Record<CatalogRecord['kind'], string> = { hiking: 'hiking route', foot: 'hiking route', bicycle: 'cycling route', mtb: 'mountain bike route' };

    /** "National hiking route", or "Hiking route" with no network level. */
    export const kindName = (record: About) =>
        record.made ? 'Generated from marked hiking trails' :
        LEVELS[record.rank] ? `${LEVELS[record.rank]} ${KINDS[record.kind]}` : KINDS[record.kind].replace(/^./, first => first.toUpperCase());
</script>

<script lang="ts">
    import TrailMarker from '../../components/planner/TrailMarker.svelte';
    import { catalog } from '../../lib/planner/route-catalog';
    import { routeWebsite } from '../../lib/planner/route-overlays';
    import type { SignedItem } from '../routes/filter';
    import RouteCard from '../routes/RouteCard.svelte';
    import HikeFacts from './HikeFacts.svelte';
    import type { Row } from './search';
    import SignedPicture from './SignedPicture.svelte';
    import { shownDescription, stagePart } from './signed-page';
    import { accessText, hikeFigures, hikeGrade } from './words';

    let { item, row, href, oncover, onplan, ontrail, onclose }: {
        item: SignedItem;
        /** The row of the day-hike search that the card shows: the route in one shape. */
        row?: Row;
        /** The page of the route: the name links to it. */
        href?: string;
        /** As `oncover` of the picture: it is too small for its credits, so the page shows them with the map. */
        oncover?: (credits: string[] | undefined) => void;
        onplan: () => void;
        /** With it, the name of the long route of a stage or a section is a button that opens the card of its trail. */
        ontrail?: (id: number) => void;
        onclose?: () => void;
    } = $props();

    const record = $derived(item.record);
    const recordOf = (id: number) => catalog.record(id);
    /** The long route of a stage or a section: each file that holds a part also holds its long route. */
    const { part, long, byParent, trailId } = $derived(stagePart(record, recordOf));
    // A cut stage is no trail: its sections open the trail that the stage is in. A cut route of fewer than two stages has
    // a trail record file only when it takes more than 12 hours, which no reader knows: its name is no button.
    const longName = $derived((part && (long?.name ?? long?.ref)) || false);
    const opens = $derived(!!ontrail && !!long && (byParent || long.trail !== undefined || (long.stage_count ?? 0) >= 2));
    const trailName = $derived(longName && opens ? { text: longName, onclick: () => ontrail!(trailId!) } : longName);
    const website = $derived(routeWebsite(record.website));
    const description = $derived(shownDescription(record, recordOf));
    const about = $derived(!!(description || record.operator || website || record.credit));
    // A row has the word of a loop only: another shape of a row has its sentence in the facts.
    const shape = $derived(row ? row.shape === 'loop' && 'Loop' : record.loop ? 'Loop' : 'One way');
    const way = $derived(row && accessText(row, id => catalog.place(id)));
    const grade = $derived(row ? hikeGrade(row) : gradeOf(record));
    // A row says that its grade is unknown.
    const gradeFigures = $derived(grade ? [gradeFigure(grade)] : row && row.record.kind !== 'bicycle' ? [{ text: '–', label: 'Grade unknown' }] : []);
    const figures = $derived([...row ? hikeFigures(row) : signedFigures(record), ...gradeFigures]);
</script>

<RouteCard name={item.name} {href} meta={[shape, part, trailName, kindName(record), way || false]} {figures}
    profile={item.profile} back={row?.shape === 'back'} reverse={row?.reverse} more={about || row ? more : undefined} {onclose}>
    {#snippet picture()}<SignedPicture {item} {oncover} />{/snippet}
    {#snippet mark()}<TrailMarker symbol={record.symbol} ref={record.ref} />{/snippet}
    {#snippet buttons()}<button type="button" class="obc-key obc-amber" onclick={onplan}>Plan this route</button>{/snippet}
</RouteCard>

{#snippet more()}
    {#if row}<HikeFacts {row} highest={item.summary.highestM} place={id => catalog.place(id)} />{/if}
    {#if description}<p class="description">{description}</p>{/if}
    {#if record.made}
        <details>
            <summary>Source trails ({record.made.relations.length})</summary>
            {#each record.made.relations as id}
                <a href={'https://www.openstreetmap.org/relation/' + id} target="_blank" rel="noopener noreferrer">OSM {id}</a>
            {/each}
        </details>
    {/if}
    {#if record.operator || website || record.credit}
        <p class="credits">
            {#if record.operator}{record.operator}{/if}{#if website}{record.operator ? ' · ' : ''}<a href={website} target="_blank" rel="noopener noreferrer">Official page ↗</a>{/if}{#if record.credit}{record.operator || website ? ' · ' : ''}Route data: {record.credit}{/if}
        </p>
    {/if}
{/snippet}

<style>
    details { font-size: 13px; margin-top: 8px; }
    summary { cursor: pointer; font-weight: 600; }
    details a { display: inline-block; margin: 4px 8px 0 0; }
    .description {
        margin: 10px 0 0;
        font-size: 14px;
    }
    .description:first-child {
        margin-top: 0;
    }
    /* The credits are one small line at the foot. */
    .credits {
        margin: 8px 0 0;
        color: var(--ink-soft);
        font-size: 12px;
    }
    .credits:first-child {
        margin-top: 0;
    }
    a {
        color: var(--ink);
    }
</style>
