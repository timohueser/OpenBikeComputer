<script lang="ts">
    import { onMount } from "svelte";
    import { nameOf, type Areas } from "../../lib/data/areas";
    import { cardOf, CONTENTS, TERRAIN, titleOf } from "../../lib/data/contents";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { day } from "../../lib/data/releases";
    import { refreshOf } from "../../lib/data/screens";
    import { clock, list, short, size, span, when, type RunState, type RunStep, type RunView, type Status } from "../../lib/data/shapes";
    import Icon from "../../lib/ui/Icon.svelte";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";
    import Timeline from "./Timeline.svelte";

    // A bake in place of the steps: its phases, each content with its bar, and the memory and the
    // disk now, against the estimate of its plan; its log and where the time went fold away. Once
    // it is done, the release that it made.
    let {
        run,
        plan,
        status,
        areas,
        again,
        args,
        runState = $bindable(null),
    }: {
        run: string;
        plan: string | null;
        status: Status | null;
        areas: Areas | null;
        again: () => void;
        /** Gets the arguments of the run once it is read. */
        args: (args: string[]) => void;
        /** The state of the run, once it is read. */
        runState?: RunState | null;
    } = $props();

    // svelte-ignore state_referenced_locally
    const bake = new CliQuery<RunView>(["runs", run]);
    // svelte-ignore state_referenced_locally
    const planned = plan ? new CliQuery<RunView>(["runs", plan]) : null;
    let stop = () => {};
    let now = $state(Date.now());
    onMount(() => {
        stop = bake.poll(2_000);
        void planned?.refresh();
        const tick = setInterval(() => (now = Date.now()), 1_000);
        return () => {
            stop();
            clearInterval(tick);
        };
    });
    const view = $derived(bake.output);
    const live = $derived(view?.state === "running" || view?.state === "starting");
    $effect(() => {
        runState = view?.state ?? null;
        if (view && !live) stop();
    });
    let told = false;
    $effect(() => {
        if (view && !told) {
            told = true;
            args(view.args);
        }
    });

    // A run whose process died has no wall time: it ran until the last step or fetch that ended.
    const ended = $derived([...(view?.steps ?? []), ...(view?.fetches ?? [])].reduce((last, item) => Math.max(last, item.end_ms ?? 0), 0));
    const elapsed = $derived(view ? (live ? now - Date.parse(view.started) : (view.wall_ms ?? ended)) : 0);
    const estimate = $derived(planned?.output?.review?.cost.wall_ms ?? null);
    /** `09:31` today, else `12 Oct, 09:31`. */
    const at = (time: string) => (new Date(time).toDateString() === new Date(now).toDateString() ? clock(time) : when(time));
    const name = $derived(!view?.region ? "the area" : view.region === "box" ? "the box" : nameOf(view.region, areas));
    const Name = $derived(name.charAt(0).toUpperCase() + name.slice(1));

    // The phases of a bake of this computer, as a person names them.
    const PHASES = [
        ["prepare", "Download"],
        ["build", "Bake"],
        ["verify", "Check"],
        ["switch", "Switch"],
    ] as const;
    const phaseState = (phase: string) => {
        const entered = view?.phases.find((entry) => entry.phase === phase);
        return !entered ? "next" : entered.state === "running" || entered.state === "starting" ? "now" : entered.state;
    };
    /** Each content that the run bakes, with the steps of its layers. */
    const contents = $derived.by(() => {
        const rows = new Map<string, { done: number; total: number; started: boolean }>();
        for (const layer of view?.layers ?? []) {
            const id = cardOf(layer.layer);
            if (!id) continue;
            const row = rows.get(id) ?? { done: 0, total: 0, started: false };
            rows.set(id, { done: row.done + layer.done, total: row.total + layer.total, started: row.started || layer.started !== null });
        }
        const order = [...CONTENTS, TERRAIN].map((content) => content.id);
        return [...rows].sort(([a], [b]) => order.indexOf(a) - order.indexOf(b)).map(([id, row]) => ({ id, title: titleOf(id), ...row }));
    });
    const machine = $derived(status?.machine ?? null);
    const used = $derived(machine?.memory_bytes != null && machine.memory_available_bytes != null ? machine.memory_bytes - machine.memory_available_bytes : null);

    const worked = $derived(view?.steps.filter((step) => !step.reused && !step.unchanged) ?? []);
    const running = $derived(worked.filter((step) => step.start_ms != null && step.end_ms == null && !step.error));
    const finished = $derived(worked.filter((step) => step.wall_ms !== null).sort((a, b) => (b.wall_ms ?? 0) - (a.wall_ms ?? 0)));
    const kept = $derived((view?.steps.length ?? 0) - worked.length);
    let all = $state(false);
    const shown = $derived(all ? finished : finished.slice(0, 20));
    let stopping = $state(false);
    const cores = (step: RunStep) => (step.cpu_ms != null && step.wall_ms ? `${(step.cpu_ms / step.wall_ms).toFixed(1)}×` : "");

    const headline = $derived.by(() => {
        if (!view) return "";
        if (view.state === "starting") return `started ${at(view.started)}`;
        const left = !live || estimate === null ? "" : estimate > elapsed ? ` · about ${span(estimate - elapsed)} left` : ` · past the plan's ${span(estimate)}`;
        return `started ${at(view.started)} · ${span(elapsed)}${live ? " so far" : ""}${left}`;
    });
    const release = $derived(view?.switched.at(-1) ?? null);
    /** The road data day of a refresh, which riders get once it is published. */
    const refreshed = $derived(view ? refreshOf(view.args, view.parts) : null);
</script>

{#if bake.error}<Failure error={bake.error} />{/if}

{#if view?.state === "ok"}
    <section class="card done">
        <span class="ready"><Icon name="check" size={22} /></span>
        <div class="what">
            <h2>{refreshed ? `${Name} has the road data of ${day(refreshed, false, "long")}` : `${Name} is baked`}</h2>
            <span class="soft">
                done at {at(new Date(Date.parse(view.started) + elapsed).toISOString())} · took {span(elapsed)}{estimate === null ? "" : ` · the plan said about ${span(estimate)}`}
            </span>
        </div>
        <span class="grow"></span>
        {#if release}<span>This computer serves it: release <code>{short(release)}</code>.</span>{/if}
        <a href="#/releases">{refreshed ? "Publish it on Releases" : "Try it on Releases"} <Icon name="arrow" size={14} /></a>
    </section>
{:else if view}
    <section class="card" aria-labelledby="baking">
        <div class="title">
            <h2 id="baking" class:missing={!live}>{live ? `Baking ${name}` : `${view.state === "failed" ? "Failed" : "Stopped"}: ${Name}`}</h2>
            <span class="soft">{headline}</span>
            <span class="grow"></span>
            {#if live && !stopping}<button type="button" class="danger" onclick={() => (stopping = true)}>Stop…</button>{/if}
        </div>

        {#if live && stopping}
            <div class="confirm">
                <p>The bake stops before its next step. What it finished stays, and the next bake reuses it.</p>
                <div class="title">
                    <Action label="Stop the bake" args={["runs", run, "--stop"]} folded ondone={() => void bake.refresh()} />
                    <button type="button" onclick={() => (stopping = false)}>Keep baking</button>
                </div>
            </div>
        {/if}

        <ol class="phases" aria-label="Phases">
            {#each PHASES as [phase, label] (phase)}
                {@const mark = phaseState(phase)}
                <li data-state={mark}>
                    <span class="dot" aria-hidden="true">{#if mark === "ok"}<Icon name="check" size={12} />{/if}</span>{label}<span class="visually-hidden"> · {mark}</span>
                </li>
            {/each}
        </ol>

        {#if view.error}
            <Failure error={view.error}>
                {#if view.error.kept.length}<p><b>Kept</b> · {list(view.error.kept)}. The next bake reuses them.</p>{/if}
                <p><button type="button" class="primary" onclick={again}>Plan it again</button></p>
            </Failure>
        {/if}

        {#if contents.length}
            <ul class="contents">
                {#each contents as row (row.id)}
                    <li>
                        <b>{row.title}</b>
                        <span class="bar" class:full={row.done === row.total} aria-hidden="true"><i style:width="{row.total ? (row.done / row.total) * 100 : 0}%"></i></span>
                        <span class="soft">{row.done === row.total ? "done" : !row.started ? "waits" : `${row.done} of ${row.total} steps`}</span>
                    </li>
                {/each}
            </ul>
        {/if}

        {#if live}
            <p class="soft">
                Now: memory {used === null ? "unknown" : `${size(used)}${machine?.memory_bytes ? ` of ${size(machine.memory_bytes)}` : ""}`} · disk {machine?.store_free_bytes == null
                    ? "free space unknown"
                    : `${size(machine.store_free_bytes)} free`} · the bake runs on when you close this page.
            </p>
        {/if}

        <details>
            <summary>Log</summary>
            <p class="soft">The last {view.log.length} lines. <a href="#/runs/{run}">The run</a> has all of it.</p>
            {#if view.log.length}<pre>{view.log.join("\n")}</pre>{/if}
        </details>
        <details>
            <summary>Where the time went</summary>
            <Timeline {view} {now} heading={false} />
            {#if running.length}
                <h3>Running</h3>
                <ul class="running-steps">
                    {#each running as step (step.step)}
                        <li>
                            <code>{step.step}</code><span class="soft">{span(now - Date.parse(view.started) - (step.start_ms ?? 0))}</span>
                        </li>
                    {/each}
                </ul>
            {/if}
            {#if finished.length}
                <h3>Steps, slowest first</h3>
                <p class="soft">{finished.length} done{running.length ? ` · ${running.length} running` : ""}{kept ? ` · ${kept} kept from earlier bakes` : ""}</p>
                <div class="table">
                    <table>
                        <thead><tr><th>Step</th><th class="num">Time</th><th class="num">CPU</th><th class="num">Peak memory</th><th class="num">Output</th></tr></thead>
                        <tbody>
                            {#each shown as step (step.step)}
                                <tr>
                                    <td><code>{step.step}</code></td>
                                    <td class="num">{span(step.wall_ms ?? 0)}</td>
                                    <td class="num">{step.cpu_ms == null ? "" : span(step.cpu_ms)} <span class="soft">{cores(step)}</span></td>
                                    <td class="num">{step.peak_rss_bytes === null ? "" : size(step.peak_rss_bytes)}</td>
                                    <td class="num">{step.bytes_out === null ? "" : size(step.bytes_out)}</td>
                                </tr>
                            {/each}
                        </tbody>
                    </table>
                </div>
                {#if finished.length > shown.length}<button type="button" onclick={() => (all = true)}>Show all {finished.length}</button>{/if}
            {/if}
        </details>
    </section>
{:else if !bake.error}
    <p class="soft">Reading the bake…</p>
{/if}

<style>
    .done {
        flex-direction: row;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 14px;
        border-color: color-mix(in srgb, var(--ready) 40%, transparent);
    }
    .what {
        display: flex;
        flex-direction: column;
        gap: 2px;
    }
    .done a {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        font-weight: 600;
    }
    .phases {
        display: flex;
        flex-wrap: wrap;
        gap: 6px 0;
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .phases li {
        display: flex;
        align-items: center;
        gap: 8px;
        padding-right: 14px;
        color: var(--ink-soft);
    }
    .phases li + li::before {
        content: "";
        width: 18px;
        height: 1px;
        margin-right: 6px;
        background: var(--line-strong);
    }
    .dot {
        display: grid;
        place-items: center;
        width: 18px;
        height: 18px;
        border: 1.5px solid var(--ink-faint);
        border-radius: 50%;
    }
    .phases li[data-state="ok"] {
        color: var(--ready);
    }
    .phases li[data-state="ok"] .dot {
        background: var(--ready);
        border-color: var(--ready);
        color: var(--panel);
    }
    .phases li[data-state="now"] {
        color: var(--running);
        font-weight: 650;
    }
    .phases li[data-state="now"] .dot {
        border-color: var(--running);
    }
    .phases li[data-state="now"] .dot::after {
        content: "";
        width: 8px;
        height: 8px;
        border-radius: 50%;
        background: var(--running);
    }
    .phases li:is([data-state="failed"], [data-state="stopped"]) {
        color: var(--missing);
    }
    .phases li:is([data-state="failed"], [data-state="stopped"]) .dot {
        border-color: var(--missing);
    }
    .contents {
        display: grid;
        grid-template-columns: minmax(0, 11rem) minmax(0, 1fr) minmax(0, max-content);
        align-items: center;
        gap: 10px 16px;
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .contents li {
        display: contents;
    }
    .contents .soft {
        font-size: 13px;
        text-align: right;
        font-variant-numeric: tabular-nums;
    }
    .bar {
        height: 6px;
        overflow: hidden;
        background: var(--parchment-2);
        border-radius: 3px;
    }
    .bar i {
        display: block;
        height: 100%;
        background: var(--running);
        border-radius: 3px;
    }
    .bar.full i {
        background: var(--ready);
    }
    details summary {
        color: var(--ink-soft);
        font-weight: 600;
    }
    details[open] {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }
    h3 {
        margin: 0;
    }
    pre {
        margin: 0;
        max-height: 320px;
        overflow: auto;
        padding: 12px;
        background: #1f1f1d;
        color: #f2f1ec;
        border: 1px solid var(--line-strong);
        border-radius: 8px;
        font: 13px/20px var(--mono);
    }
    .running-steps {
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .running-steps li {
        display: flex;
        flex-wrap: wrap;
        justify-content: space-between;
        gap: 4px 12px;
        padding: 4px 0;
        border-bottom: 1px solid var(--line);
    }
    .num {
        text-align: right;
        white-space: nowrap;
        font-variant-numeric: tabular-nums;
    }
    .confirm {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 12px 16px;
        background: color-mix(in srgb, var(--missing) 7%, var(--panel));
        border: 1px solid color-mix(in srgb, var(--missing) 45%, transparent);
        border-radius: 8px;
    }
    @media (max-width: 640px) {
        .contents {
            grid-template-columns: minmax(0, 1fr) minmax(0, max-content);
            grid-auto-flow: dense;
            gap: 4px 12px;
        }
        .bar {
            grid-column: 1 / -1;
            margin-bottom: 6px;
        }
    }
</style>
