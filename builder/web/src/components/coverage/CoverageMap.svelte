<script lang="ts">
    // The coverage step's map pane: tool rail, quiet region affordances, each
    // part's true stair outline, and hatched not-baked ground.
    //
    // Division of labour: `CoverageMapView` owns Leaflet, `CoverageStore` owns the
    // selection, and this component is the adapter that turns one into drawing
    // instructions for the other. The one piece of real work it keeps is the ring
    // cache — stair outlines are geometry over every cell of a part, worth
    // computing once per distinct cell set rather than once per resolution object.
    //
    // The region tool is armed by default: an empty builder whose map answers no
    // click looks broken, and picking a region is the first thing almost every map
    // starts with.

    import { onDestroy, onMount, tick, untrack } from "svelte";
    import { coverageRings, mergeCellRects } from "../../lib/catalog/outline";
    import type { RegionEntry } from "../../lib/catalog/manifest";
    import { cellSize, GRID_ORIGIN } from "../../lib/core/grid";
    import {
        degreesToUbox,
        detailBandId,
        mergeMixedCellRects,
        parseCells,
        ringToDegrees,
        uboxToDegrees,
    } from "../../lib/coverage/shape";
    import type { CoverageStore } from "../../lib/coverage/store.svelte";
    import { ledgerForRegion } from "../../lib/catalog/ledger";
    import { formatBytes } from "../../lib/format";
    import {
        CoverageMapView,
        type DegPoint,
        type RenderedPart,
        type RenderedWarning,
    } from "../../lib/map/coverageMap";
    import ToolIcon from "./ToolIcon.svelte";

    type Tool = "none" | "region" | "box";
    let { store, active = true, tool = $bindable("region"), rail = true, pale = false, routes = [] }: {
        store: CoverageStore;
        active?: boolean;
        tool?: Tool;
        /** The tool rail, the region list and the hints. A page with its own controls for `tool` has none of them. */
        rail?: boolean;
        /** The look of a page of the shell: the ground outside the selection is grey and a little pale, one line goes
         *  around the selection, and the lines of the map cells show faintly. */
        pale?: boolean;
        /** The lines of the rider's routes, each as `[lat, lon]` degrees. */
        routes?: DegPoint[][];
    } = $props();

    let mapEl: HTMLDivElement;
    let view = $state<CoverageMapView | null>(null);

    const detailBand = $derived(detailBandId(store.catalog));

    // Keyed by part id, validated by comparing the cell list itself: the resolver
    // hands fresh array copies every resolve, so identity is useless but content
    // comparison is O(n) over short strings — far cheaper than re-walking the
    // boundary of a country-sized part.
    const ringCache = new Map<string, { cells: string[]; rings: DegPoint[][] }>();

    /** The cache key of the rings of the whole selection; a part id is never this. */
    const PALE = "pale";

    function sameCells(a: string[], b: string[]): boolean {
        if (a.length !== b.length) return false;
        for (let k = 0; k < a.length; k++) if (a[k] !== b[k]) return false;
        return true;
    }

    function ringsFor(key: string, cells: string[]): DegPoint[][] {
        const hit = ringCache.get(key);
        if (hit && sameCells(hit.cells, cells)) return hit.rings;
        const rings = coverageRings(parseCells(cells)).map(ringToDegrees);
        ringCache.set(key, { cells, rings });
        return rings;
    }

    onMount(() => {
        view = new CoverageMapView(mapEl, {
            onRegionPick(regionId) {
                store.addRegion(regionId);
            },
            onRegionLadder(regionIds, defaultId, x, y) {
                openLadder(regionIds, defaultId, x, y);
            },
            onBoxDrawn(south, west, north, east) {
                store.addBox(degreesToUbox(south, west, north, east));
            },
            boxDragLabel(south, west, north, east) {
                return priceBox(south, west, north, east);
            },
            onDrawEnd() {
                // With no rail the box tool stays for the next box: the region tool would take the click that ends this one.
                if (!rail) view?.armBoxDraw();
                else if (tool === "box") tool = "none";
            },
            onWarningClick(kind) {
                store.focusWarnings(kind);
            },
        });
        view.setRegions(
            store.catalog.regions.map((r) => ({
                id: r.id,
                name: r.name,
                rings: r.boundary.rings.map(ringToDegrees),
            })),
        );
        const band = store.catalog.schema.bands.find((entry) => entry.id === detailBand);
        if (pale && band) view.setGrid(cellSize(band.cell_log2) / 1e6, GRID_ORIGIN / 1e6);
        // The zoom buttons of Leaflet are two joined keys of the page; without `leaflet-bar` no rule of Leaflet draws them.
        const zoom = mapEl.querySelector(".leaflet-control-zoom");
        zoom?.classList.remove("leaflet-bar");
        zoom?.querySelectorAll("a").forEach((key) => key.classList.add("obc-key", "obc-square"));
    });

    onDestroy(() => view?.destroy());

    // The pane lives inside a display-toggled route, so a re-activation rechecks the
    // size. Element resizes are the view's own ResizeObserver's job.
    $effect(() => {
        if (active) view?.invalidateSize();
    });

    // --- selection → drawing ---------------------------------------------

    $effect(() => {
        const resolution = store.resolution;
        if (!view) return;
        if (pale) view.setPale(ringsFor(PALE, resolution?.cellsByBand.get(detailBand) ?? []));
        const parts: RenderedPart[] = [];
        const live = new Set<string>();
        for (const partRes of resolution?.parts ?? []) {
            const id = partRes.part.id;
            live.add(id);
            const cells = partRes.cellsByBand.get(detailBand) ?? [];
            parts.push({
                id,
                kind: partRes.part.kind,
                rings: ringsFor(id, cells),
                highlighted: store.highlightPartId === id,
            });
        }
        for (const key of [...ringCache.keys()]) {
            if (key !== PALE && !live.has(key)) ringCache.delete(key);
        }
        view.setParts(parts);
    });

    // Warnings, hatched inside the selection. Holes come from **every** band: a
    // missing coarse cell is a map with no zoomed-out context there, as real as a
    // missing street grid. Partial cells stay the detail band's, and only where they
    // abut a hole — `store.partialHatchCells` owns that rule. The hole hatch stays
    // the louder of the two; the partial hatch reads as its quieter margin.
    $effect(() => {
        if (!view) return;
        const warnings: RenderedWarning[] = [];
        for (const rect of mergeMixedCellRects(store.holeCells())) {
            warnings.push({ bounds: uboxToDegrees(rect), kind: "hole" });
        }
        for (const rect of mergeCellRects(parseCells(store.partialHatchCells()))) {
            warnings.push({ bounds: uboxToDegrees(rect), kind: "partial" });
        }
        view.setWarnings(warnings);
    });

    // A warning row (here or in the summary card) asked for a look.
    $effect(() => {
        const box = store.focus;
        if (!box || !view) return;
        const [[s, w], [n, e]] = uboxToDegrees(box);
        view.flyTo(s, w, n, e);
        store.focus = null;
    });

    $effect(() => {
        view?.setRoutes(routes);
    });

    $effect(() => {
        if (!view) return;
        view.setRegionToolArmed(tool === "region");
        if (tool === "box") view.armBoxDraw();
        else view.cancelBoxDraw();
        if (tool !== "region") untrack(closeLadder);
    });

    // --- the ancestor ladder ----------------------------------------------

    /** The click's chain of nested regions, awaiting a pick. `x`/`y` are
     *  container pixels, already clamped into the pane. */
    let ladder = $state<{ ids: string[]; defaultId: string; x: number; y: number } | null>(null);
    let ladderEl = $state<HTMLDivElement>();

    function openLadder(ids: string[], defaultId: string, x: number, y: number) {
        const paneW = mapEl?.clientWidth ?? 0;
        const paneH = mapEl?.clientHeight ?? 0;
        const width = 250;
        const height = 40 + ids.length * 34;
        ladder = {
            ids,
            defaultId,
            x: Math.max(8, Math.min(x, paneW - width - 8)),
            y: Math.max(8, Math.min(y, paneH - height - 8)),
        };
        // The zoom-matched rung takes focus so Enter confirms the suggestion
        // and arrows walk the chain.
        void tick().then(() => {
            ladderEl?.querySelector<HTMLButtonElement>("button.default")?.focus();
        });
    }

    function closeLadder() {
        if (!ladder) return;
        ladder = null;
        view?.emphasizeRegion(null);
    }

    function pickLadder(regionId: string) {
        const visible = view?.regionVisible(regionId) ?? false;
        store.addRegion(regionId);
        // Show what was just added when it reaches beyond the current view —
        // a rung the user can already see needs no camera move.
        if (!visible) view?.fitRegion(regionId);
        closeLadder();
    }

    /** A rung's label: the region, and its price beside it. */
    function ladderRegion(id: string): RegionEntry | undefined {
        return store.region(id);
    }

    // --- the region popover: search + tree --------------------------------

    let query = $state("");
    /** Expanded tree rows, by region id. Replaced wholesale so `$derived`
     *  consumers re-fire. */
    let expanded = $state<ReadonlySet<string>>(new Set());

    const byParent = $derived.by(() => {
        const children = new Map<string | null, RegionEntry[]>();
        for (const region of store.catalog.regions) {
            const list = children.get(region.parent) ?? [];
            list.push(region);
            children.set(region.parent, list);
        }
        for (const list of children.values()) list.sort((a, b) => a.name.localeCompare(b.name));
        return children;
    });

    /** The tree flattened for rendering: each visible row with its depth. */
    const treeRows = $derived.by(() => {
        const rows: { region: RegionEntry; depth: number }[] = [];
        const walk = (parent: string | null, depth: number) => {
            for (const region of byParent.get(parent) ?? []) {
                rows.push({ region, depth });
                if (expanded.has(region.id)) walk(region.id, depth + 1);
            }
        };
        walk(null, 0);
        return rows;
    });

    /** Search results: a flat match over every level, each with its parent
     *  named — "baden" must be findable without knowing where it nests. */
    const searchRows = $derived.by(() => {
        const q = query.trim().toLowerCase();
        if (q.length < 2) return null;
        return store.catalog.regions
            .filter((region) => region.name.toLowerCase().includes(q))
            .slice(0, 30);
    });

    function toggleExpanded(regionId: string) {
        const next = new Set(expanded);
        if (next.has(regionId)) next.delete(regionId);
        else next.add(regionId);
        expanded = next;
    }

    function pickFromList(region: RegionEntry) {
        if (store.hasRegion(region.id)) return;
        store.addRegion(region.id);
        view?.fitRegion(region.id);
    }

    function parentName(region: RegionEntry): string | null {
        return region.parent ? (store.region(region.parent)?.name ?? null) : null;
    }

    // --- tools ------------------------------------------------------------

    function setTool(next: Tool) {
        tool = tool === next ? "none" : next;
    }

    function onKey(e: KeyboardEvent) {
        if (e.key !== "Escape") return;
        // The ladder is the innermost thing open: Esc peels it first, and only
        // a second Esc disarms the tool.
        if (ladder) {
            closeLadder();
            return;
        }
        // With no rail nothing arms a tool again, so the region tool stays.
        tool = rail ? "none" : "region";
    }

    // The rail is a toolbar, and a toolbar is ONE tab stop: Tab lands on the
    // remembered tool, arrows walk the tools, Tab leaves. Vertical rail, so Up/Down
    // are the axis.
    let railEl = $state<HTMLDivElement>();
    let railAt = $state(0);

    function onRailKey(e: KeyboardEvent) {
        const keys = ["ArrowDown", "ArrowUp", "Home", "End"];
        if (!keys.includes(e.key) || !railEl) return;
        const buttons = [...railEl.querySelectorAll("button")];
        const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
        const next =
            e.key === "ArrowDown"
                ? Math.min(buttons.length - 1, at + 1)
                : e.key === "ArrowUp"
                  ? Math.max(0, at - 1)
                  : e.key === "Home"
                    ? 0
                    : buttons.length - 1;
        buttons[next]?.focus();
        e.preventDefault();
    }

    /** The live pricing chip under a box being drawn: the store prices the drag
     *  through the same resolver and ledger as the released part, so the chip's number
     *  is the row's number by construction. */
    function priceBox(south: number, west: number, north: number, east: number): string {
        return priceLabel(store.priceDraggedBox(degreesToUbox(south, west, north, east)));
    }

    function priceLabel(priced: { bytes: number; cells: number } | { refused: true } | null): string {
        if (!priced) return "";
        if ("refused" in priced) return "too large for one map";
        if (priced.cells === 0) return "Map data is not available here";
        return `≈ ${formatBytes(priced.bytes)} total`;
    }

    const partCount = $derived(store.selection.parts.length);
</script>

<svelte:window onkeydown={onKey} />

<div class="map-wrap" class:card={rail} class:railed={rail}>
    <div class="map" bind:this={mapEl}></div>

    {#if rail}
    <!-- The tool rail: the map owns selection. -->
    <div class="overlay rail-wrap">
        <div
            class="rail"
            role="toolbar"
            aria-label="Selection tools"
            aria-orientation="vertical"
            bind:this={railEl}
        >
            <button
                type="button"
                class:active={tool === "region"}
                aria-pressed={tool === "region"}
                title="Add a region"
                aria-label="Add a region"
                tabindex={railAt === 0 ? 0 : -1}
                onkeydown={onRailKey}
                onfocus={() => (railAt = 0)}
                onclick={() => setTool("region")}><ToolIcon kind="region" /></button
            >
            <button
                type="button"
                class:active={tool === "box"}
                aria-pressed={tool === "box"}
                title="Draw a box"
                aria-label="Draw a box"
                tabindex={railAt === 1 ? 0 : -1}
                onkeydown={onRailKey}
                onfocus={() => (railAt = 1)}
                onclick={() => setTool("box")}><ToolIcon kind="box" /></button
            >
        </div>
    </div>

    {#if tool === "region"}
        <div class="overlay region-list">
            <input
                type="search"
                placeholder="Search regions…"
                aria-label="Search regions"
                bind:value={query}
            />
            {#if searchRows}
                {#if searchRows.length === 0}
                    <p class="small faint head">No regions found.</p>
                {/if}
                {#each searchRows as region (region.id)}
                    {@const added = store.hasRegion(region.id)}
                    {@const parent = parentName(region)}
                    <div class="row" style:padding-left="8px">
                        <button
                            type="button"
                            class="name"
                            class:added
                            aria-label={added
                                ? `${region.name} is already in the map`
                                : `Add ${region.name} (${formatBytes(ledgerForRegion(store.catalog, region).totalBytes)})`}
                            onclick={() => pickFromList(region)}
                        >
                            <span
                                >{added ? "✓ " : ""}{region.name}{#if parent}<span class="faint small">
                                        · {parent}</span
                                    >{/if}</span
                            >
                            <span class="mono faint">{formatBytes(ledgerForRegion(store.catalog, region).totalBytes)}</span>
                        </button>
                    </div>
                {/each}
            {:else}
                <p class="small faint head">Choose a region</p>
                {#each treeRows as row (row.region.id)}
                    {@const added = store.hasRegion(row.region.id)}
                    {@const kids = byParent.get(row.region.id)?.length ?? 0}
                    <div class="row" style:padding-left={`${row.depth * 16}px`}>
                        {#if kids > 0}
                            <button
                                type="button"
                                class="chev"
                                class:open={expanded.has(row.region.id)}
                                aria-label={expanded.has(row.region.id)
                                    ? `Collapse ${row.region.name}`
                                    : `Expand ${row.region.name} (${kids} inside)`}
                                aria-expanded={expanded.has(row.region.id)}
                                onclick={() => toggleExpanded(row.region.id)}
                            >
                                <svg viewBox="0 0 12 12" aria-hidden="true"
                                    ><path
                                        d="M3 2 L8 6 L3 10"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="1.8"
                                        stroke-linecap="round"
                                    /></svg
                                >
                            </button>
                        {:else}
                            <span class="chev-spacer"></span>
                        {/if}
                        <button
                            type="button"
                            class="name"
                            class:added
                            aria-label={added
                                ? `${row.region.name} is already in the map`
                                : `Add ${row.region.name} (${formatBytes(ledgerForRegion(store.catalog, row.region).totalBytes)})`}
                            onclick={() => pickFromList(row.region)}
                        >
                            <span>{added ? "✓ " : ""}{row.region.name}</span>
                            <span class="mono faint">{formatBytes(ledgerForRegion(store.catalog, row.region).totalBytes)}</span>
                        </button>
                    </div>
                {/each}
            {/if}
        </div>
    {/if}
    {/if}

    {#if ladder}
        <div
            class="overlay ladder obc-float"
            style:left={`${ladder.x}px`}
            style:top={`${ladder.y}px`}
            bind:this={ladderEl}
            role="menu"
            aria-label="Add to the map"
        >
            <p class="small faint head">Add to the map — smallest first</p>
            {#each ladder.ids as id (id)}
                {@const region = ladderRegion(id)}
                {#if region}
                    <button
                        type="button"
                        role="menuitem"
                        class:default={id === ladder.defaultId}
                        class:added={store.hasRegion(id)}
                        onmouseenter={() => view?.emphasizeRegion(id)}
                        onmouseleave={() => view?.emphasizeRegion(null)}
                        onfocus={() => view?.emphasizeRegion(id)}
                        onclick={() => pickLadder(id)}
                    >
                        <span>{store.hasRegion(id) ? "✓ " : ""}{region.name}</span>
                        <span class="mono faint">{formatBytes(ledgerForRegion(store.catalog, region).totalBytes)}</span>
                    </button>
                {/if}
            {/each}
        </div>
    {/if}

    {#if store.drawError}
        <div class="overlay bottom-left chip error">{store.drawError}</div>
    {:else if rail && tool === "box"}
        <div class="overlay bottom-left chip">Drag a box. Esc to cancel.</div>
    {:else if rail && tool === "region"}
        <div class="overlay bottom-left chip">Click a region to add it.</div>
    {:else if rail && partCount === 0 && tool === "none"}
        <div class="overlay bottom-left chip">
            Choose a region or draw an area.
        </div>
    {/if}
</div>

<style>
    .map-wrap {
        position: relative;
        padding: 0;
        overflow: hidden;
        height: 100%;
        min-height: 0;
    }

    @media (max-width: 940px) {
        .railed {
            min-height: 480px;
        }
    }

    .map {
        position: absolute;
        inset: 0;
    }

    .overlay {
        position: absolute;
        z-index: 1000;
    }

    /* Only the rail takes pointer events; the map stays interactive around it. */
    .rail-wrap {
        top: 12px;
        left: 12px;
        display: flex;
        align-items: flex-start;
        gap: 8px;
        pointer-events: none;
    }

    .rail {
        pointer-events: auto;
        display: flex;
        flex-direction: column;
        gap: 4px;
        background: var(--panel);
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
        padding: 4px;
    }

    .rail button {
        width: 40px;
        height: 40px;
        border: none;
        border-radius: var(--radius-control);
        background: var(--parchment);
        color: var(--ink-soft);
        display: inline-flex;
        align-items: center;
        justify-content: center;
        transition:
            background-color var(--tint) var(--arrive),
            color var(--tint) var(--arrive);
    }

    .rail button:hover:not(.active) {
        background: var(--parchment-2);
        color: var(--ink);
    }

    .rail button.active {
        background: var(--amber);
        color: var(--on-amber);
    }

    .rail button:focus-visible {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }


    .region-list {
        top: 12px;
        left: 72px;
        width: min(300px, calc(100% - 84px));
        max-height: min(440px, calc(100% - 24px));
        overflow: auto;
        background: var(--panel);
        border: 1.5px solid var(--ink);
        border-radius: var(--radius-frame);
        display: flex;
        flex-direction: column;
        padding: 6px;
    }

    .region-list input {
        margin: 2px 2px 6px;
        padding: 6px 10px;
        font-size: 13px;
    }

    .region-list .head {
        margin: 4px 8px 6px;
    }

    .region-list .row {
        display: flex;
        align-items: center;
        gap: 2px;
    }

    .region-list .chev {
        flex: none;
        width: 20px;
        height: 20px;
        border: none;
        background: none;
        color: var(--ink-faint);
        padding: 0;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        border-radius: 3px;
    }

    .region-list .chev svg {
        width: 11px;
        height: 11px;
        transition: transform var(--tint) var(--arrive);
    }

    .region-list .chev.open svg {
        transform: rotate(90deg);
    }

    .region-list .chev:hover {
        background: var(--tan-1);
        color: var(--ink);
    }

    .chev-spacer {
        flex: none;
        width: 20px;
    }

    .region-list button.name {
        flex: 1;
        display: flex;
        justify-content: space-between;
        gap: 12px;
        background: none;
        border: none;
        text-align: left;
        padding: 6px 8px;
        border-radius: 3px;
        font-size: 13px;
        color: var(--ink);
        min-width: 0;
    }

    .region-list button.name > span:first-child {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .region-list button.name > span:last-child { white-space: nowrap; }

    .region-list button.name:hover {
        background: var(--tan-1);
    }

    .region-list button.name.added {
        color: var(--forest-deep);
        font-weight: 600;
        cursor: default;
    }

    .ladder {
        width: 250px;
        padding: 4px;
        display: flex;
        flex-direction: column;
    }

    .ladder .head {
        margin: 3px 8px 4px;
        color: var(--ink-faint);
        font-size: 12.5px;
    }

    .ladder button span:last-child {
        color: var(--ink-faint);
    }

    .ladder button {
        display: flex;
        justify-content: space-between;
        align-items: baseline;
        gap: 10px;
        background: none;
        border: none;
        text-align: left;
        padding: 7px 10px;
        border-radius: 3px;
        font-size: 14px;
        color: var(--ink);
        transition: background-color var(--tint) var(--arrive);
    }

    .ladder button:hover,
    .ladder button:focus-visible {
        background: var(--tan-1);
        outline: none;
    }

    .ladder button.default {
        font-weight: 600;
    }

    .ladder button.added {
        color: var(--forest-deep);
        cursor: default;
    }

    /* Purely informational: the chip must never eat a click or a draw that
       starts under it — same discipline as the rail wrap above. */
    .bottom-left {
        bottom: 12px;
        left: 12px;
        max-width: min(420px, calc(100% - 24px));
        pointer-events: none;
    }

    /* At phone widths the attribution line spans nearly the whole pane, so
       the chip moves up a line instead of sitting on top of it. */
    @media (max-width: 940px) {
        .bottom-left {
            bottom: 38px;
        }
    }

    .chip.error {
        padding: 4px 10px;
        border: 1px solid var(--coral);
        border-radius: 999px;
        background: var(--parchment);
        color: var(--coral);
        font-size: 13px;
    }

    /* Leaflet's zoom control stands under the rail: 2 × 40px buttons, the gap, the padding and 12px at the top
       are about 106px. */
    .railed :global(.leaflet-top.leaflet-left) {
        top: 116px;
    }

    /* Joined one over the other, as the map keys of the planner: the upper key has no ledge. */
    .map-wrap :global(.leaflet-control-zoom) {
        display: flex;
        flex-direction: column;
    }
    .map-wrap :global(.leaflet-control-zoom .obc-key) {
        font: 400 22px/1 var(--sans);
    }
    .map-wrap :global(.leaflet-control-zoom .obc-key:first-child) {
        border-radius: var(--radius-control) var(--radius-control) 0 0;
        box-shadow: none;
    }
    .map-wrap :global(.leaflet-control-zoom .obc-key + .obc-key) {
        margin-top: -1px;
        border-radius: 0 0 var(--radius-control) var(--radius-control);
    }
    .map-wrap :global(.leaflet-control-zoom .leaflet-disabled) {
        color: var(--ink-faint);
        cursor: default;
    }
</style>
