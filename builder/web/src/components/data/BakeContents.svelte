<script lang="ts">
    import { onMount } from "svelte";
    import { CONTENTS, judged, named, needs, shows, TERRAIN, toggled, unshown, withTerrain, type Content, type Judged, type Needs } from "../../lib/data/contents";
    import type { RegionSources } from "../../lib/data/holding";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { day as dayText } from "../../lib/data/releases";
    import { prepareHash, type BakeRoute } from "../../lib/data/screens";
    import { capital, type Layer, type Started } from "../../lib/data/shapes";
    import { referenceOf } from "../../lib/data/sources";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";

    // What the bake makes: one card for each part, ticked while it is in the release. On the area
    // that this computer serves, a card says how it stands against what it serves, and one that is
    // out of date can stay as baked. On another area, a card says what it needs there; one that
    // cannot bake here, or that nothing on shows, says why and cannot be on.
    let {
        area,
        serving,
        judge,
        on,
        change,
        keep,
        changeKeep,
        day,
        newest,
        served,
        changeDay,
        args,
        planned,
    }: {
        area: NonNullable<BakeRoute["area"]>;
        /** The name of the area when this computer serves it, else `null`. */
        serving: string | null;
        /** The layers of what this computer serves, judged against the road data day of the plan, to
         *  judge each card by; `null` on another area. */
        judge: Layer[] | null;
        on: string[];
        change: (on: string[]) => void;
        /** The cards that stay as baked. */
        keep: string[];
        changeKeep: (keep: string[]) => void;
        /** The road data day of the plan, `""` for none; `null` hides the field. */
        day: string | null;
        /** The newest road data day, and the one that this computer serves. */
        newest: string;
        served: string | null;
        changeDay: (day: string) => void;
        /** The arguments of the plan. */
        args: string[];
        planned: (run: string) => void;
    } = $props();

    // svelte-ignore state_referenced_locally
    const query = new CliQuery<RegionSources>(["sources", area.flag, area.value]);
    onMount(() => void query.refresh());
    const region = $derived(query.output);

    // A card that stays as baked needs nothing more: only one that bakes can be blocked.
    const cards = $derived(
        CONTENTS.map((content) => {
            const judgement = judge && judged(content.id, judge, keep);
            const bakes = !judgement || (judgement.stale && !(judgement.keepable && keep.includes(content.id)));
            const need = region && needs(content, region);
            return { content, needs: need, judgement, blocks: bakes && !!need && !need.ready, unshown: unshown(content, on), shows: shows(content) };
        }),
    );
    const terrain = $derived(region && needs(TERRAIN, region));
    const terrainJudged = $derived(judge && withTerrain(on).includes(TERRAIN.id) ? judged(TERRAIN.id, judge, keep) : null);
    const readers = $derived(CONTENTS.filter((content) => content.terrain && on.includes(content.id)).map((content) => content.id));
    const blocked = $derived(cards.filter(({ content, blocks }) => on.includes(content.id) && blocks));
    const toggle = (id: string, checked: boolean) => change(toggled(on, id, checked));
    const prepare = (source: string) => prepareHash(source, area);
    const kept = (id: string, stays: boolean) => (event: MouseEvent) => {
        // The button is in the label of the card: the click keeps its tick.
        event.preventDefault();
        changeKeep(stays ? [...keep, id] : keep.filter((at) => at !== id));
    };
    let changing = $state(false);
    const dayLine = $derived(
        !day ? "none: the update picks it" : `${dayText(day, true, "long")}${day === served ? ", as this computer serves it" : day === newest ? ", the newest" : ""}`,
    );
</script>

{#snippet standing(id: string, at: Judged)}
    {#if !at.stale}
        <span class="ready note">Up to date · stays as baked</span>
    {:else if at.keepable && keep.includes(id)}
        <span class="soft note">Out of date: {at.text} · kept as baked</span>
        <button type="button" onclick={kept(id, false)}>Bake again</button>
    {:else}
        <span class="stale note">Out of date: {at.text} · bakes again</span>
        {#if at.keepable}<button type="button" onclick={kept(id, true)}>Keep as baked</button>{/if}
    {/if}
{/snippet}

{#snippet reference(content: Content, needs: Needs)}
    {@const { source, required, without } = content.reference!}
    {@const about = referenceOf(source)}
    {@const at = needs.reference}
    {#if about?.models && !needs.models.length}
        <span class="note {required ? 'missing' : 'soft'}">No {about.models.noun} covers this area{required ? "" : `: uses ${without}`}.</span>
    {:else if at && at.held.status !== "missing" && at.for_region.need === "held"}
        <span class="ready note">{about?.title} · {at.held.date} in the archive · covers this area.</span>
    {:else if at && at.held.status !== "missing"}
        <span class="stale note">{about?.title} · {at.held.date} in the archive · covers {at.held.covers}. <a href={prepare(source)}>Add this area</a></span>
    {:else}
        <span class="note {required ? 'missing' : 'stale'}">
            {about?.title} · not prepared{required ? "" : `, uses ${without}`}. <a href={prepare(source)}>Prepare this area</a>
        </span>
    {/if}
{/snippet}

<p>
    {serving
        ? `This computer serves ${serving}. What is out of date bakes again; the rest stays as baked. Untick a content only to leave it out of the release.`
        : "A new area: every content is on. Untick a content to leave it out of the release."}
</p>

{#if day !== null}
    <div class="field">
        <b>Road data</b>
        {#if changing}
            <!-- A day's extract comes after the day ends. -->
            <input
                type="date"
                aria-label="Road data day"
                value={day}
                max={new Date(Date.now() - 86_400_000).toISOString().slice(0, 10)}
                onchange={(event) => changeDay(event.currentTarget.value)}
            />
        {:else}
            <span>{dayLine}</span>
            <button type="button" onclick={() => (changing = true)}>Change</button>
        {/if}
    </div>
{/if}

{#if query.error}<Failure error={query.error} />{/if}
{#if terrain}
    <div class="terrain">
        <b>Terrain here</b>
        {#if !terrain.models.length}
            <span class="soft">Copernicus 30 m: no national terrain model covers this area.</span>
        {:else if terrain.reference && terrain.reference.held.status !== "missing"}
            <span class="ready">
                National LiDAR models · {terrain.reference.held.date} in the archive · covers {terrain.reference.held.covers}. Where it has no tile, the bake uses
                Copernicus 30 m, and the review says where.
                {#if terrain.reference.for_region.need !== "held"}<a href={prepare("terrain")}>Add this area</a>{/if}
            </span>
        {:else}
            <span class="stale">No national LiDAR models yet, so the bake uses Copernicus 30 m. <a href={prepare("terrain")}>Add this area</a></span>
        {/if}
        {#each terrain.credentials as source (source)}
            <span class="missing">Needs the login for {source}. <a href="#/machine">Credentials</a></span>
        {/each}
        <span class="soft">{readers.length ? `Read by ${named(readers)}.` : "Read by the bike computer maps, the planner map, TrailView and Sun."}</span>
        {#if terrainJudged}{@render standing(TERRAIN.id, terrainJudged)}{/if}
    </div>
{/if}

<div class="cards">
    {#each cards as { content, needs, judgement, blocks, unshown, shows } (content.id)}
        {@const checked = on.includes(content.id)}
        {@const closed = !checked && (blocks || !!unshown)}
        <label class="card-item" class:on={checked} class:off={closed}>
            <span class="top">
                <input type="checkbox" {checked} disabled={closed} onchange={(event) => toggle(content.id, event.currentTarget.checked)} />
                <b>{content.title}</b>
            </span>
            <span class="about">{content.about}</span>
            {#if unshown}<span class="soft note">{unshown}</span>{/if}
            {#if shows.length}<span class="soft note">Shows {named(shows)}</span>{/if}
            {#if judgement}
                {#if checked}{@render standing(content.id, judgement)}{:else}<span class="stale note">Leaves the release</span>{/if}
            {:else if judge && checked}
                <span class="note">New to the release</span>
            {/if}
            {#if needs}
                {#each needs.credentials as source (source)}
                    <span class="missing note">Needs the login for {source}. <a href="#/machine">Credentials</a></span>
                {/each}
                {#if (!judgement || blocks) && content.reference}
                    {@render reference(content, needs)}
                {:else if !judgement && needs.need === "held"}
                    <span class="ready note">Data on disk</span>
                {:else if !judgement && needs.need === "download"}
                    <span class="soft note">Downloads during the bake</span>
                {/if}
            {:else if !query.error}
                <span class="soft note">Checking what it needs here…</span>
            {/if}
        </label>
    {/each}
</div>

{#if !on.length}<p class="soft">Switch on what to bake.</p>{/if}
{#if blocked.length}
    <p class="missing">{capital(named(blocked.map(({ content }) => content.id)))} cannot bake here: switch {blocked.length === 1 ? "it" : "them"} off, or fix what {blocked.length === 1 ? "it needs" : "they need"}.</p>
{/if}
<Action
    label="Review"
    {args}
    primary
    folded
    disabled={(!region && !query.error) || !on.length || !!blocked.length}
    ondone={(started: Started) => planned(started.run)}
/>
<p class="soft">The plan downloads what it needs to count the work, then shows the cost. It changes nothing yet.</p>

<style>
    .terrain {
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding: 12px 16px;
        background: var(--parchment);
        border-radius: 8px;
    }
    .cards {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
        gap: 12px;
    }
    .card-item {
        display: flex;
        flex-direction: column;
        gap: 4px;
        padding: 12px 14px;
        border: 1px solid var(--line-strong);
        border-radius: 8px;
        cursor: pointer;
        transition: background 150ms ease-out, border-color 150ms ease-out;
    }
    .card-item:hover:not(.off) {
        border-color: var(--ink-faint);
    }
    .card-item.on {
        background: color-mix(in srgb, var(--amber) 12%, var(--panel));
        border-color: var(--amber);
        box-shadow: inset 0 0 0 1px var(--amber);
    }
    .card-item.off {
        cursor: not-allowed;
        background: var(--parchment);
        border-color: var(--line);
    }
    .card-item.off :is(b, .about) {
        color: var(--ink-faint);
    }
    .top {
        display: flex;
        align-items: center;
        gap: 10px;
    }
    .about {
        color: var(--ink-soft);
    }
    .field {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 16px;
    }
    .note {
        font-size: 13px;
        line-height: 19px;
    }
    :is(.card-item, .terrain) button {
        align-self: flex-start;
        margin-top: 4px;
    }
</style>
