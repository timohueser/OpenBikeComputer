<script lang="ts">
    import { onMount } from "svelte";
    import { nameOf, type Areas } from "../../lib/data/areas";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { runAt, SCREENS, screenAt } from "../../lib/data/screens";
    import { count, free, PLACES, short, title, type RunList, type RunSummary, type Status } from "../../lib/data/shapes";
    import { getsOf } from "../../lib/data/sources";
    import { appearance, startTheme, toggleTheme } from "../../lib/theme.svelte";
    import Icon from "../../lib/ui/Icon.svelte";
    import Bake from "./Bake.svelte";
    import Data from "./Data.svelte";
    import Failure from "./Failure.svelte";
    import Releases from "./Releases.svelte";
    import Run from "./Run.svelte";

    const status = new CliQuery<Status>([]);
    const runs = new CliQuery<RunList>(["runs"]);
    const areas = new CliQuery<Areas>(["areas"]);
    const machine = $derived(status.output?.machine ?? null);
    const here = $derived(runs.output?.runs.filter((run) => run.state === "running" || run.state === "starting") ?? []);
    /** What a run does, as the bar of the page says it. */
    function doing(run: RunSummary): string {
        const [command, name] = run.args;
        const place = PLACES[name] ?? name;
        if (command === "update" && run.args.includes("--dry-run")) return "Planning a bake";
        if (command === "update") return `Baking ${run.region ? (run.region === "box" ? "a box" : nameOf(run.region, areas.output)) : place}`;
        if (command === "publish") return `Publishing to ${place}`;
        if (command === "rollback") return `Rolling back ${place}`;
        if (command === "serve" && name === "local") {
            const serving = status.output?.targets.find((at) => at.target === "local")?.release?.serving.id;
            return `Local server${serving ? `: ${short(serving)}` : ""}`;
        }
        if (command === "get") return `Getting ${count(getsOf(run.args).length, "source")}`;
        if (command === "source" && run.args[1] === "prepare") return `Preparing ${run.args[2]}`;
        return title(run.args);
    }
    let hash = $state(location.hash);
    const screen = $derived(screenAt(hash));
    // The Bake tab opens the last bake again, also after a prepare or a run that it linked to.
    let lastBake = $state("#/bake");
    $effect(() => {
        if (screen.id === "bake") lastBake = hash || "#/bake";
    });

    onMount(startTheme);
    onMount(() => {
        const follow = () => (hash = location.hash);
        window.addEventListener("hashchange", follow);
        // A run fills the store, so the free space in the header is read again each minute.
        const stops = [status.poll(60_000), runs.poll(10_000)];
        void areas.refresh();
        return () => {
            stops.forEach((stop) => stop());
            window.removeEventListener("hashchange", follow);
        };
    });
</script>

<header class="site">
    <a class="brand" href="#/">
        <svg viewBox="0 0 128 128" aria-hidden="true">
            <rect width="128" height="128" rx="24" fill="#f4f2eb" />
            <g transform="translate(6.5 8.8) scale(1.15)">
                <path fill="#5c5a2e" d="M44 10H56V91H44Z" />
                <path fill="#f4a81d" d="M13.1 26.4 27.8 16.4l50.9 3.6-1.5 21.9-50.9-3.6Z" />
                <path fill="#f4a81d" d="M21.3 54 73.2 50.4l14.7 10-13.2 11.9-51.9 3.6Z" />
            </g>
        </svg>
        <span>OBC data</span>
    </a>
    <nav aria-label="Main">
        {#each SCREENS.filter((item) => !("nav" in item)) as item (item.id)}
            <a href={item.id === "bake" && screen.id !== "bake" ? lastBake : item.hash} aria-current={item.id === screen.id || (screen.id === "runs" && item.id === "bake") ? "page" : undefined}>{item.label}</a>
        {/each}
    </nav>
    <span class="doing">
        {#each here as run (run.id)}<a class="run" href="#/runs/{run.id}"><span class="pulse"></span>{doing(run)}</a>{/each}
        {#if machine}<span class="free">{free(machine.store_free_bytes)}</span>{/if}
    </span>
    <button type="button" class="theme" aria-label={appearance.dark ? "Use light theme" : "Use dark theme"} onclick={toggleTheme}>
        <Icon name={appearance.dark ? "sun" : "moon"} />
    </button>
</header>

<main>
    {#if runs.error}<Failure error={runs.error} />{/if}
    {#if status.error}<Failure error={status.error} />{/if}
    {#if screen.id === "bake"}
        <Bake changed={() => { void status.refresh(); void runs.refresh(); }} {hash} status={status.output} {areas} runs={runs.output?.runs ?? []} />
    {:else if screen.id === "runs"}
        {@const id = runAt(hash)}
        {#if id}{#key id}<Run {id} status={status.output} />{/key}{:else}<p class="soft">Each run of this machine opens from Past bakes on <a href="#/bake">Bake</a>.</p>{/if}
    {:else if screen.id === "releases"}
        <Releases {status} {runs} />
    {:else}
        <Data {hash} status={status.output} {areas} {runs} />
    {/if}
</main>

<style>
    /* The header of the route planner. */
    .site {
        position: sticky;
        top: 0;
        z-index: 1000;
        display: flex;
        align-items: center;
        gap: 28px;
        height: 48px;
        padding: 0 20px;
        background: #2a2923;
        color: #fff;
    }
    .brand {
        display: flex;
        flex: none;
        align-items: center;
        gap: 10px;
        color: inherit;
        font: 700 16px var(--mono);
        text-decoration: none;
    }
    .brand svg {
        width: 28px;
        height: 28px;
        border-radius: 6px;
    }
    nav {
        display: flex;
        align-self: stretch;
        gap: 22px;
        min-width: 0;
        overflow-x: auto;
        scrollbar-width: none;
        font-size: 13px;
        white-space: nowrap;
    }
    nav a {
        display: flex;
        align-items: center;
        color: inherit;
        text-decoration: none;
        border-block: 3px solid transparent;
    }
    nav a:hover {
        border-bottom-color: rgb(255 255 255 / 0.35);
    }
    nav a[aria-current="page"] {
        font-weight: 700;
        border-bottom-color: var(--amber);
    }
    .site :focus-visible {
        outline-color: #fff;
    }
    .theme {
        display: grid;
        flex: none;
        place-items: center;
        width: 32px;
        height: 32px;
        padding: 0;
        background: none;
        border: 0;
        border-radius: 6px;
        color: inherit;
    }
    .theme:hover {
        background: rgb(255 255 255 / 0.12);
    }
    /* What runs on this machine, and the free space of its store. */
    .doing {
        display: inline-flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: flex-end;
        gap: 4px 18px;
        margin-left: auto;
        font-size: 13px;
    }
    .free {
        color: rgb(255 255 255 / 0.75);
    }
    .run {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--running-on-dark);
        font-weight: 600;
        text-decoration: none;
    }
    .run:hover {
        text-decoration: underline;
        text-underline-offset: 3px;
    }
    .pulse {
        width: 8px;
        height: 8px;
        border-radius: 999px;
        background: currentColor;
        animation: pulse 1.6s ease-out infinite;
    }
    @keyframes pulse {
        0% {
            box-shadow: 0 0 0 0 color-mix(in srgb, currentColor 45%, transparent);
        }
        100% {
            box-shadow: 0 0 0 7px transparent;
        }
    }
    @media (prefers-reduced-motion: reduce) {
        .pulse {
            animation: none;
        }
    }
    main {
        max-width: 1320px;
        margin: 0 auto;
        padding: 24px 20px 48px;
        display: flex;
        flex-direction: column;
        gap: 16px;
    }
    @media (max-width: 760px) {
        .site {
            flex-wrap: wrap;
            gap: 0 16px;
            height: auto;
            padding: 0 16px;
        }
        .doing { flex: 1; min-width: 0; gap: 0 10px; }
        .brand {
            min-height: 44px;
        }
        nav {
            order: 3;
            width: 100%;
            min-height: 40px;
            gap: 18px;
        }
        main {
            padding-inline: 16px;
        }
    }
</style>
