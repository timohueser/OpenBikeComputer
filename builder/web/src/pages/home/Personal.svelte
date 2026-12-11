<!-- The text on the left of the home view: the open plan, the rides of this year, or the slogan. -->
<script lang="ts">
    import { initCore } from '../../lib/core/bridge';
    import type { Library } from '../../lib/library/store';
    import { activityWords as words } from '../../lib/planner/riding-profiles';
    import { ROUTES } from '../../lib/routes';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import { routeItem } from '../routes/filter';
    import type { HomeText } from './personal';

    let { library, text }: { library: Library; text: HomeText } = $props();

    let adding = $state(false);
    const count = (n: number, one: string) => `${n.toLocaleString('en')} ${one}${n === 1 ? '' : 's'}`;
    const addFiles = () => initCore().then(() => import('../AddFiles.svelte')).then(module => module.default);
</script>

<!-- A formatted value keeps its unit after a no-break space; the figure sets the unit small. -->
{#snippet figure(value: string, name?: string)}
    {@const [number, unit] = value.split('\u00a0')}
    <span class="obc-fig"><b>{number}{#if unit}<small>{unit}</small>{/if}</b>{#if name}<span>{name}</span>{/if}</span>
{/snippet}

<div class="personal">
    {#if text.kind === 'continue'}
        {@const summary = text.route.summary!}
        <p class="over">Continue where you stopped</p>
        <h1>{routeItem(text.route).name}</h1>
        <div class="obc-figs">
            {@render figure(formatDistance(summary.lengthM), 'Distance')}
            {@render figure(formatHeight(summary.climbM), 'Climb')}
            {#if summary.days > 1}{@render figure(summary.days.toLocaleString('en'), 'Days')}{/if}
        </div>
        <p>You changed it {text.ago}.</p>
        <nav class="buttons" aria-label="Continue">
            <a class="obc-key obc-amber obc-large" href={`${ROUTES.planner}/${text.route.id}`}>Open in planner</a>
            <a class="obc-key obc-large" href={`${ROUTES.planner}/new`}>Plan a new route</a>
        </nav>
    {:else if text.kind === 'year'}
        {@const { bike, foot } = text.totals}
        {#if bike.count && foot.count}
            <!-- The two lengths never add, and neither leads: side by side in one size, each with its word and its count. -->
            <p class="over">This year</p>
            <h1 class="obc-figs year">
                {@render figure(formatDistance(bike.lengthM), `${words.bike.by} · ${count(bike.count, words.bike.one)}`)}
                {@render figure(formatDistance(foot.lengthM), `${words.foot.by} · ${count(foot.count, words.foot.one)}`)}
            </h1>
        {:else}
            {@const group = bike.count ? 'bike' : 'foot'}
            <p class="over">This year, {words[group].by}</p>
            <h1 class="obc-figs year one">{@render figure(formatDistance(text.totals[group].lengthM))}</h1>
            <p class="numbers">{count(text.totals[group].count, words[group].one)}</p>
        {/if}
        <p>Your last {text.noun} was {text.last.name}, {text.ago}.</p>
        <nav class="buttons" aria-label="This year">
            <a class="obc-key obc-amber obc-large" href={`${ROUTES.ride}/${text.last.key}`}>Look back at it</a>
            <a class="obc-key obc-large" href={`${ROUTES.planner}/new`}>Plan a route</a>
        </nav>
    {:else}
        <h1>Where do you want to go?</h1>
        <p class="lead">Plan a route by bike or on foot. Keep your tracks. Take both with you.</p>
        <p>Free. No account is necessary. Your routes stay in this browser.</p>
        <nav class="buttons" aria-label="Start">
            <a class="obc-key obc-amber obc-large" href={`${ROUTES.planner}/new`}>Plan a route</a>
            <button type="button" class="obc-key obc-large" onclick={() => adding = true}>Add a GPX or FIT file</button>
        </nav>
    {/if}
</div>

{#if adding}
    {#await addFiles() then AddFiles}
        <AddFiles {library} onClose={() => adding = false} />
    {:catch error}
        <p class="failure" role="alert">{error instanceof Error ? error.message : String(error)}</p>
    {/await}
{/if}

<style>
    .personal {
        display: flex;
        flex-direction: column;
        gap: 10px;
        max-width: 640px;
    }
    p {
        margin: 0;
    }
    .over {
        font-size: 17px;
        font-weight: 600;
    }
    h1 {
        margin: 0;
        font: 800 46px/1.08 var(--sans);
        letter-spacing: -0.02em;
        overflow-wrap: anywhere;
        text-wrap: balance;
    }
    /* The lengths of the year are its title: figures at the size of a title. Where two do not fit in one row, the second
       goes under the first, so no number is cut. */
    .year {
        flex-wrap: wrap;
        row-gap: 10px;
        letter-spacing: 0;
    }
    .obc-figs {
        margin: 4px 0 2px;
    }
    .obc-figs > .obc-fig {
        padding: 0 22px;
    }
    .obc-figs > .obc-fig:first-child {
        padding-left: 0;
    }
    .obc-fig > b {
        font-size: 24px;
    }
    .obc-fig > b small {
        font-size: 14px;
    }
    .obc-fig > span {
        font-size: 14px;
    }
    .year .obc-fig > b {
        font-size: 48px;
    }
    .one .obc-fig > b {
        font-size: 64px;
    }
    .year .obc-fig > b small {
        font-size: 20px;
    }
    .year .obc-fig > span, .numbers {
        font-size: 18px;
        font-weight: 400;
    }
    .lead {
        font-size: 18px;
        text-wrap: balance;
    }
    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: 10px;
        margin-top: 8px;
        text-shadow: none;
    }
    /* The one amber key leads; the plain key beside it is lighter. */
    .buttons .obc-key:not(.obc-amber) {
        font-weight: 600;
    }
    .failure {
        color: var(--coral);
    }
    @media (max-width: 760px) {
        h1 {
            font-size: 34px;
        }
        .year .obc-fig > b {
            font-size: 38px;
        }
        .one .obc-fig > b {
            font-size: 48px;
        }
        .year .obc-fig > span, .numbers, .lead {
            font-size: 16px;
        }
    }
</style>
