<script lang="ts">
    import { tick } from "svelte";
    import { boundsOf, extent, nameOf, parseBox, type Areas } from "../../lib/data/areas";
    import { cardOf, CONTENTS, keptLayers, layerFlags, named, refreshKeeps, withTerrain } from "../../lib/data/contents";
    import { flagsOf, planArgs, type Flags } from "../../lib/data/flags";
    import type { CliQuery } from "../../lib/data/query.svelte";
    import { againstRoads, day, heldText, roadDays } from "../../lib/data/releases";
    import { bakeAt, bakeHash, bakeOf, offeredDay, ROAD_DATA, roadDay, served, type BakeRoute } from "../../lib/data/screens";
    import { capital, list, type RunState, type RunSummary, type Started, type Status } from "../../lib/data/shapes";
    import Icon from "../../lib/ui/Icon.svelte";
    import Action from "./Action.svelte";
    import BakeArea from "./BakeArea.svelte";
    import BakeContents from "./BakeContents.svelte";
    import BakeProgress from "./BakeProgress.svelte";
    import BakeReview from "./BakeReview.svelte";
    import Failure from "./Failure.svelte";
    import PastBakes from "./PastBakes.svelte";

    // A bake in four steps: the area, what it contains, the review of its plan, and the bake, and the
    // bakes before it. The URL holds every choice, so a reload or a link opens the same step. A bake
    // that runs shows in place of the steps.
    let { hash, status, areas, runs = [] }: { hash: string; status: Status | null; areas: CliQuery<Areas>; runs?: RunSummary[] } = $props();

    const route = $derived(bakeAt(hash));
    // The page bakes this computer only; production gets a release of it by a publish.
    const target = $derived(status?.targets.find((at) => at.target === "local") ?? null);
    const go = (next: Partial<BakeRoute>) => (location.hash = bakeHash({ ...route, ...next }));

    /** The area and the contents that this computer serves. */
    const serving = $derived(bakeOf(target ? served(target) : []));
    const same = (a: BakeRoute["area"], b: BakeRoute["area"]) => !!a && !!b && a.flag === b.flag && a.value === b.value;
    const serves = $derived(same(route.area, serving.area));

    // Another run holds the lock of this computer: its bake shows in place of the steps.
    const busy = $derived(target?.lock && !target.lock.ended ? target.lock.run : null);
    const shown = $derived(busy ?? route.run);
    let shownState = $state<RunState | null>(null);

    const STEPS = ["area", "contents", "review", "bake"] as const;
    /** An earlier step that the person opened again; a choice there closes it. */
    let reopened = $state<"area" | "contents" | null>(null);
    // After a bake, the steps start again from the area.
    const step = $derived<(typeof STEPS)[number]>(route.run ? "area" : route.plan ? "review" : (reopened ?? (route.area ? "contents" : "area")));

    const bounds = $derived.by(() => {
        if (!route.area) return null;
        if (route.area.flag === "--box") return parseBox(route.area.value);
        return areas.output ? boundsOf(route.area.value, areas.output) : null;
    });
    const areaName = $derived(
        route.area ? (route.area.flag === "--box" ? "A box on the map" : nameOf(route.area.value, areas.output)) : "",
    );
    const chosen = $derived(CONTENTS.filter((content) => route.on.includes(content.id)).map((content) => content.title));

    // A choice moves the focus to the next step, which opens in its place. A new area starts with the
    // contents that this computer serves of it, else with every content.
    async function chooseArea(area: BakeRoute["area"]) {
        reopened = null;
        const again = same(area, route.area);
        const on = again ? route.on : same(area, serving.area) ? serving.on : CONTENTS.map((content) => content.id);
        go({ area, on, keep: again ? route.keep : [], plan: null, run: null });
        await tick();
        document.getElementById("step-contents")?.focus();
    }
    // The offered road data day never goes back from the one that this computer serves.
    const servedDay = $derived(target?.serving ? roadDays(target.serving).road : null);
    const newest = offeredDay(new Date());
    const offered = $derived(roadDay(servedDay));
    /** The flags of the plan of `at`. An update of only some layers reads the road data day that
     *  this computer serves, and keeps every other layer anyway. */
    function flags(at: BakeRoute): Flags {
        const road = at.only ? null : (at.day ?? offered);
        const keep = at.only || !same(at.area, serving.area) ? [] : keptLayers(at.keep, at.on, target?.layers ?? []);
        return [
            ...(at.area ? [[at.area.flag, at.area.value] as [string, string]] : []),
            ...layerFlags(at.on),
            ...(at.only ? [["--only", at.only] as [string, string]] : []),
            ...(at.refresh ? [["--refresh", at.refresh] as [string, string]] : []),
            ...(road ? [["--source", `${ROAD_DATA}@${road}`] as [string, string]] : []),
            ...(keep.length ? [["--keep", keep.join(",")] as [string, string]] : []),
        ];
    }

    // The road data line: newer road data than this computer serves. A refresh bakes again what of
    // it reads the roads, and keeps what is baked once.
    const refresh = $derived<BakeRoute>({ ...serving, day: newest, keep: refreshKeeps(serving.on) });
    const roads = $derived(new Set(target?.serving?.reads.filter((read) => read.source === ROAD_DATA).flatMap((read) => read.layers.map(cardOf)) ?? []));
    const refreshed = $derived(withTerrain(serving.on).filter((id) => roads.has(id) && !refresh.keep.includes(id)));
    const stays = $derived(withTerrain(serving.on).filter((id) => !refreshed.includes(id)));

    /** A bake opened by its run alone takes its settings from the arguments of the run. */
    function fromRun(args: string[]) {
        if (route.area) return;
        const flags = [...(target ? served(target) : []), ...flagsOf(args)];
        history.replaceState(null, "", bakeHash({ ...bakeOf(flags), plan: route.plan, run: route.run }));
        dispatchEvent(new HashChangeEvent("hashchange"));
    }
    function reopen(at: "area" | "contents") {
        reopened = at;
        if (route.plan || route.run) go({ plan: null, run: null });
    }
</script>

<div class="title">
    <h1>Bake</h1>
    <span class="soft">on this computer</span>
</div>

{#if areas.error}<Failure error={areas.error} />{/if}

{#if shown}
    {#key shown}
        <BakeProgress
            run={shown}
            plan={shown === route.run ? route.plan : null}
            {status}
            areas={areas.output}
            bind:runState={shownState}
            again={() => go({ plan: null, run: null })}
            args={fromRun}
        />
    {/key}
{/if}

{#if (route.only || route.refresh) && !shown}
    <p class="card">
        {#if route.only}Bakes again only {route.only}, and what reads it.{/if}
        {#if route.refresh}Sets the refresh {route.refresh}.{/if}
        <button type="button" class="change" onclick={() => go({ only: null, refresh: null, plan: null })}>Clear</button>
    </p>
{/if}

{#if target?.serving && servedDay && newest > servedDay && step === "area" && !shown}
    <section class="card banner">
        <div class="what">
            <h2>New road data: {day(newest, true, "long")}</h2>
            <p>
                This computer serves {target.serving.area} with the road data of {day(servedDay, false, "long")}.
                {#if refreshed.length}A refresh bakes {named(refreshed)} again.{/if}
                {#if stays.length}{capital(named(stays, false))} {stays.length === 1 ? "stays" : "stay"} as baked.{/if}
            </p>
        </div>
        <Action
            label="Refresh road data"
            args={planArgs("local", flags(refresh))}
            primary
            folded
            ondone={(started: Started) => {
                reopened = null;
                go({ ...refresh, plan: started.run });
            }}
        />
    </section>
{/if}

{#snippet header(at: (typeof STEPS)[number], n: number, name: string, summary: string, change: (() => void) | null)}
    {@const state = at === step ? "now" : STEPS.indexOf(at) < STEPS.indexOf(step) ? "done" : "next"}
    <header class="step-head" data-state={state}>
        <span class="n" aria-hidden="true">{#if state === "done"}<Icon name="check" size={15} />{:else}{n}{/if}</span>
        <h2 id="step-{at}" tabindex="-1">{name}</h2>
        {#if state === "done"}<span class="summary">{summary}</span>{/if}
        <span class="grow"></span>
        {#if state === "done" && change}<button type="button" class="change" aria-label="Change the {name.toLowerCase()}" onclick={change}>Change</button>{/if}
    </header>
{/snippet}

{#if !shown || shownState === "ok"}
    <ol class="steps">
        <li class="step" class:now={step === "area"} aria-current={step === "area" ? "step" : undefined}>
            {@render header("area", 1, "Area", [areaName, serves ? "served by this computer" : bounds && extent(bounds)].filter(Boolean).join(" · "), () => reopen("area"))}
            {#if step === "area"}
                <BakeArea
                    areas={areas.output}
                    chosen={route.area}
                    keep
                    current={serving.area && target?.serving ? { area: serving.area, detail: `served by this computer · ${heldText(target.serving)}` } : null}
                    served={target?.area?.boxes ?? []}
                    serving={target?.serving ? `${target.serving.region === "box" ? "the box" : target.serving.area} on this computer` : null}
                    choose={chooseArea}
                />
            {/if}
        </li>
        <li class="step" class:now={step === "contents"} aria-current={step === "contents" ? "step" : undefined}>
            {@render header("contents", 2, "Contents", list(chosen), () => reopen("contents"))}
            {#if step === "contents" && route.area}
                {#key `${route.area.flag} ${route.area.value} ${route.only ? "" : (route.day ?? offered)}`}
                <BakeContents
                    area={route.area}
                    serving={serves ? (target?.serving?.area ?? null) : null}
                    judge={serves && !route.only && target?.layers ? againstRoads(target.layers, target.serving?.reads ?? [], route.day ?? offered) : null}
                    on={route.on}
                    change={(on) => go({ on, plan: null, run: null })}
                    keep={route.keep}
                    changeKeep={(keep) => go({ keep, plan: null, run: null })}
                    day={route.only ? null : (route.day ?? offered)}
                    {newest}
                    served={servedDay}
                    changeDay={(day) => go({ day, plan: null, run: null })}
                    args={planArgs("local", flags(route))}
                    planned={(run) => {
                        reopened = null;
                        go({ plan: run });
                    }}
                />
                {/key}
            {/if}
        </li>
        <li class="step" class:now={step === "review"} aria-current={step === "review" ? "step" : undefined}>
            {@render header("review", 3, "Review", "planned", null)}
            {#if step === "review" && route.plan && target}
                <BakeReview
                    plan={route.plan}
                    {target}
                    area={areaName}
                    again={serves}
                    memory={status?.machine.memory_bytes ?? null}
                    free={status?.machine.store_free_bytes ?? null}
                    started={(run) => go({ run })}
                />
            {/if}
        </li>
        <li class="step">
            {@render header("bake", 4, "Bake", "", null)}
        </li>
    </ol>
{/if}

<PastBakes {runs} areas={areas.output} />

<style>
    .banner {
        flex-direction: row;
        flex-wrap: wrap;
        align-items: center;
        gap: 12px 20px;
        background: color-mix(in srgb, var(--amber) 9%, var(--panel));
        border-color: color-mix(in srgb, var(--amber) 70%, transparent);
    }
    .what {
        display: flex;
        flex: 1 1 24rem;
        flex-direction: column;
        gap: 4px;
    }
    .steps {
        display: flex;
        flex-direction: column;
        margin: 0;
        padding: 0;
        list-style: none;
        background: var(--panel);
        border: 1px solid var(--line);
        border-radius: 10px;
    }
    .step {
        display: flex;
        flex-direction: column;
        gap: 16px;
        padding: 14px 20px;
    }
    .step + .step {
        border-top: 1px solid var(--line);
    }
    .step.now {
        padding: 18px 20px 22px;
    }
    .step-head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 12px;
        min-height: 36px;
    }
    .step-head h2:focus {
        outline: none;
    }
    .step-head[data-state="next"] {
        color: var(--ink-faint);
    }
    .n {
        display: inline-grid;
        flex: none;
        place-items: center;
        width: 26px;
        height: 26px;
        border: 1.5px solid currentColor;
        border-radius: 999px;
        font-size: 13px;
        font-weight: 700;
        font-variant-numeric: tabular-nums;
    }
    .step-head[data-state="now"] .n {
        background: var(--amber);
        border-color: var(--amber);
        color: var(--on-amber);
    }
    .step-head[data-state="done"] .n {
        background: var(--ready);
        border-color: var(--ready);
        color: var(--panel);
    }
    .summary {
        color: var(--ink-soft);
    }
    .grow {
        flex-grow: 1;
    }
</style>
