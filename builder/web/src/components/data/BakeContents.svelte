<script lang="ts">
    import type { Area } from "../../lib/data/areas";
    import { titleOf } from "../../lib/data/contents";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { day } from "../../lib/data/releases";
    import { dataHash, type BakeRoute } from "../../lib/data/screens";
    import { list, type Started, type Target } from "../../lib/data/shapes";
    import { regionArgs, type Choice, type RegionSources } from "../../lib/data/sources";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";

    let { area, route, local, go, planned }: {
        area: Area;
        route: BakeRoute;
        local: Target;
        go: (next: Partial<BakeRoute>) => void;
        planned: (result: Started) => void;
    } = $props();

    const road = $derived(route.only ? "" : route.day ?? (local.serving ? "" : local.road_day));
    const edits = $derived([
        ...route.add.flatMap((id) => ["--add", id]),
        ...route.remove.flatMap((id) => ["--remove", id]),
    ]);
    const args = $derived([...regionArgs(area, road).slice(1), ...edits]);
    const query = $derived(new CliQuery<RegionSources>(["sources", ...args]));
    $effect(() => void query.refresh());
    const choices = $derived(query.output?.choices);
    const advanced = (choice: Choice) => ["route-sources", "route-facts"].includes(choice.name);
    const sources = $derived(dataHash(area) + (road ? `&day=${road}` : ""));
    function set(name: string, value: boolean) {
        const add = route.add.filter((id) => id !== name);
        const remove = route.remove.filter((id) => id !== name);
        (value ? add : remove).push(name);
        go({ add, remove });
    }
</script>

{#snippet option(choice: Choice)}
    {@const { name, selected, partial, missing, add_blocked, remove_blocked } = choice}
    {@const checked = !!selected.length}
    {@const reason = checked && !partial ? remove_blocked : add_blocked}
    <div class="option">
        {#if partial}
            <b>Partial TrailView</b>
            <span>Keeping {list(selected.map(titleOf))}.</span>
            <button type="button" disabled={!!add_blocked} onclick={() => set(name, true)}>Complete TrailView</button>
            <button type="button" disabled={!!remove_blocked} onclick={() => set(name, false)}>Remove TrailView</button>
        {:else}
            <label>
                <input type="checkbox" {checked} disabled={!!reason} onchange={(e) => set(name, e.currentTarget.checked)} />
                {titleOf(name)}
            </label>
            {#if name === "trailview"}<span class="soft">Features, rules, ground and colour</span>{/if}
            {#if name === "device"}<span class="soft">Required for publication</span>{/if}
        {/if}
        {#if reason}<span class="soft">{reason}</span>{/if}
        {#if partial && remove_blocked}<span class="soft">{remove_blocked}</span>{/if}
        {#if missing}<a href="{sources}&source={missing}">Check {missing} sources</a>{/if}
    </div>
{/snippet}

{#if query.error}
    <Failure error={query.error} />
    <a href={sources}>Check sources for this area</a>
    <button type="button" onclick={() => go({ add: [], remove: [] })}>Reset choices</button>
{:else if query.output?.prerequisite}
    <p>Download the area index to check coverage and available products. This leaves both releases unchanged.</p>
    <div><a class="primary" href="{sources}&source={query.output.prerequisite}">Review area index download</a></div>
{:else if choices}
    <p><b>Included</b> · {list(choices.included.map(titleOf))}</p>
    {#if route.only}
        <p>Rebuild {route.only} and affected readers with the existing inputs.</p>
    {:else}
        {#each choices.additions.filter((item) => !advanced(item)) as choice (choice.name)}
            {@render option(choice)}
        {/each}
        {#if edits.length}
            <button type="button" onclick={() => go({ add: [], remove: [] })}>Reset choices</button>
        {/if}
        <details>
            <summary>Advanced options · {road ? `Roads from ${day(road)}` : "Use current source settings"}</summary>
            {#each choices.additions.filter(advanced) as choice (choice.name)}{@render option(choice)}{/each}
            <label>Road data day <input type="date" value={road} onchange={(e) => go({ day: e.currentTarget.value })} /></label>
        </details>
    {/if}
    <p class:notice={choices.preview}>
        {choices.preview ? "Local preview only. Include device maps to publish." : "Publishing needs a separate review on Releases."}
    </p>
    <div class="title">
        <Action label="Review local bake" primary folded
            args={["update", "local", ...args, ...(route.only ? ["--only", route.only] : []), "--dry-run"]} ondone={planned} />
        <a href={sources}>Check all sources</a>
    </div>
    <p class="soft">Review may download inputs. Baking starts only after you approve the plan.</p>
{:else}
    <p role="status">Checking available products and sources…</p>
{/if}

<style>
    .option, label {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 12px;
        min-height: 40px;
    }
    .option {
        border-top: 1px solid var(--parchment-3);
        padding-top: 6px;
    }
    label {
        font-weight: 600;
        min-width: 150px;
    }
    input[type="checkbox"] {
        width: 18px;
        height: 18px;
        margin: 0;
        accent-color: var(--ink);
    }
    summary { padding-block: 8px; }
</style>
