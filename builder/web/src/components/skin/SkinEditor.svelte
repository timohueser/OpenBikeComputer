<script lang="ts">
    import { untrack } from "svelte";
    import { LINE_STYLES } from "../../lib/catalog/manifest";
    import type { LineStyle, SkinEntry, SkinStyle } from "../../lib/catalog/manifest";
    import type { CoverageStore } from "../../lib/coverage/store.svelte";
    import { cloneSkin, isCustomSkinId } from "../../lib/skin/custom";
    import Window from "../../lib/ui/Window.svelte";
    import OptionalSkinColor from "./OptionalSkinColor.svelte";
    import SkinColorControl from "./SkinColorControl.svelte";
    import SkinLivePreview from "./SkinLivePreview.svelte";

    let {
        store,
        base,
        theme,
        onclose,
    }: {
        store: CoverageStore;
        base: SkinEntry;
        theme: "Light" | "Dark";
        onclose: () => void;
    } = $props();

    const initial = untrack(() => base);
    let draft = $state(cloneSkin(initial));
    let name = $state(isCustomSkinId(initial.id) ? initial.name : `My ${initial.name}`);
    let query = $state("");
    let saveError = $state<string | null>(null);

    interface StyleGroup {
        name: string;
        rows: Array<{ index: number; label: string; style: SkinStyle }>;
    }

    const groups = $derived.by<StyleGroup[]>(() => {
        const needle = query.trim().toLocaleLowerCase();
        const byName = new Map<string, StyleGroup>();
        draft.styles.forEach((style, index) => {
            const dot = style.feature_type.indexOf(".");
            const groupName = dot < 0 ? "other" : style.feature_type.slice(0, dot);
            const label = dot < 0 ? style.feature_type : style.feature_type.slice(dot + 1);
            if (needle && !style.feature_type.toLocaleLowerCase().includes(needle)) return;
            let group = byName.get(groupName);
            if (!group) {
                group = { name: groupName, rows: [] };
                byName.set(groupName, group);
            }
            group.rows.push({ index, label, style });
        });
        return [...byName.values()];
    });

    function integer(raw: string, min: number, max: number): number {
        const value = Number.parseInt(raw, 10);
        return Math.max(min, Math.min(max, Number.isFinite(value) ? value : 0));
    }

    function save(close: () => void) {
        saveError = null;
        try {
            store.saveCustomSkin(draft, name, base.id);
            close();
        } catch (cause) {
            saveError = cause instanceof Error ? cause.message : String(cause);
        }
    }
</script>

<Window title={`The colours of the ${theme === "Light" ? "day" : "night"}`} wide onClose={onclose}>
    {#snippet children(close)}
        <div class="body">
            <aside>
                <div class="sticky">
                    <SkinLivePreview
                        schemaJson={store.rootBody}
                        lightSkin={theme === "Light" ? draft : store.lightSkin}
                        darkSkin={theme === "Dark" ? draft : store.darkSkin}
                        dark={theme === "Dark"}
                    />
                    <!-- The window opens with the focus on the name. -->
                    <label class="name-field">
                        <span class="small">Name</span>
                        <!-- svelte-ignore a11y_autofocus -->
                        <span class="obc-field"><input bind:value={name} maxlength="64" autofocus /></span>
                    </label>
                    <div class="marker-row">
                        <span class="small">Position marker</span>
                        <SkinColorControl
                            value={draft.marker_color}
                            label="position marker"
                            onchange={(value) => (draft.marker_color = value)}
                        />
                    </div>
                </div>
            </aside>

            <main>
                <label class="search">
                    <span class="small">Find a feature</span>
                    <span class="obc-field"><input type="search" bind:value={query} placeholder="road, water, forest…" /></span>
                </label>

                <div class="table-head small faint" aria-hidden="true">
                    <span>Feature</span><span>Colour</span><span>Colour 2</span><span>Width</span><span>Order</span><span>Line</span>
                </div>
                {#each groups as group (group.name)}
                    <section class="group">
                        <h3>{group.name}</h3>
                        {#each group.rows as row (row.style.feature_type)}
                            <div class="style-row">
                                <span class="feature mono" title={row.style.feature_type}>{row.label}</span>
                                <SkinColorControl
                                    value={row.style.color}
                                    label={`${row.style.feature_type} color`}
                                    onchange={(value) => (draft.styles[row.index].color = value)}
                                />
                                <OptionalSkinColor
                                    value={row.style.color2}
                                    label={`${row.style.feature_type} second color`}
                                    onchange={(value) => (draft.styles[row.index].color2 = value)}
                                />
                                <input
                                    class="num"
                                    type="number"
                                    min="0"
                                    max="255"
                                    value={row.style.weight}
                                    aria-label={`${row.style.feature_type} width`}
                                    oninput={(event) =>
                                        (draft.styles[row.index].weight = integer(event.currentTarget.value, 0, 255))}
                                />
                                <input
                                    class="num"
                                    type="number"
                                    min="-128"
                                    max="127"
                                    value={row.style.z_index}
                                    aria-label={`${row.style.feature_type} z index`}
                                    oninput={(event) =>
                                        (draft.styles[row.index].z_index = integer(event.currentTarget.value, -128, 127))}
                                />
                                <select
                                    class="check"
                                    value={row.style.line_style}
                                    aria-label={`${row.style.feature_type} line style`}
                                    onchange={(event) =>
                                        (draft.styles[row.index].line_style = event.currentTarget
                                            .value as LineStyle)}
                                >
                                    {#each LINE_STYLES as style (style)}
                                        <option value={style}>{style}</option>
                                    {/each}
                                </select>
                            </div>
                        {/each}
                    </section>
                {:else}
                    <p class="empty small faint">No feature matches “{query}”.</p>
                {/each}
            </main>
        </div>

        <footer>
            {#if saveError}<p class="save-error small" role="alert">{saveError}</p>{/if}
            <span class="spacer"></span>
            <button type="button" class="obc-key obc-quiet" onclick={close}>Cancel</button>
            <button type="button" class="obc-key" onclick={() => (draft = cloneSkin(base))}>Reset</button>
            <button type="button" class="obc-key obc-amber" disabled={!name.trim()} onclick={() => save(close)}>Save</button>
        </footer>
    {/snippet}
</Window>

<style>
    /* The editor fills the window to its edges; its keys stay at the foot of the window while the list scrolls. */
    .small {
        font-size: 13px;
    }
    .faint {
        color: var(--ink-soft);
    }
    .mono {
        font-family: var(--mono);
    }
    .num,
    select {
        padding: 5px 8px;
        border: 1px solid var(--line-strong);
        border-radius: var(--radius-control);
        background: var(--panel);
        color: var(--ink);
    }

    .body {
        display: grid;
        grid-template-columns: minmax(270px, 360px) minmax(520px, 1fr);
        margin: -16px -16px 0;
    }

    aside {
        padding: 18px;
        background: var(--parchment);
        border-right: 1px solid var(--line);
    }

    /* Under the header of the window, which is 48 px high. */
    .sticky {
        position: sticky;
        top: 66px;
    }

    .name-field,
    .search {
        display: grid;
        gap: 5px;
        color: var(--ink-soft);
    }

    .name-field {
        margin-top: 18px;
    }

    .marker-row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        margin-top: 12px;
        padding-top: 12px;
        border-top: 1px solid var(--line);
    }

    main {
        min-width: 0;
        padding: 18px;
    }

    .search {
        margin-bottom: 16px;
    }

    .table-head,
    .style-row {
        display: grid;
        grid-template-columns: minmax(130px, 1fr) 46px 64px 56px 56px 92px;
        align-items: center;
        gap: 8px;
    }

    .table-head {
        padding: 0 8px 6px;
        text-align: center;
    }

    .table-head span:first-child {
        text-align: left;
    }

    .group {
        margin-bottom: 16px;
        overflow: hidden;
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
    }

    .group h3 {
        margin: 0;
        padding: 7px 9px;
        font: 600 13px/1.4 var(--sans);
        text-transform: capitalize;
        color: var(--ink-soft);
        background: var(--parchment-2);
        border-bottom: 1px solid var(--line);
    }

    .style-row {
        min-height: 38px;
        padding: 4px 8px;
        border-bottom: 1px solid var(--line);
    }

    .style-row:last-child {
        border-bottom: 0;
    }

    .feature {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font-size: 12px;
    }

    .num {
        min-width: 0;
        width: 100%;
        box-sizing: border-box;
        padding: 5px;
        text-align: center;
    }

    .check {
        min-width: 0;
        width: 100%;
    }

    .empty {
        padding: 30px;
        text-align: center;
    }

    footer {
        position: sticky;
        bottom: 0;
        display: flex;
        align-items: center;
        gap: 8px;
        margin: 0 -16px -16px;
        padding: 12px 16px 16px;
        border-top: 1px solid var(--line);
        background: var(--panel);
    }

    .spacer {
        flex: 1;
    }

    .save-error {
        margin: 0;
        color: var(--coral);
    }

    @media (max-width: 840px) {
        .body {
            display: block;
            overflow-x: auto;
        }

        aside {
            border-right: 0;
            border-bottom: 1px solid var(--line);
        }

        .sticky {
            position: static;
        }

        :global(.preview) {
            margin-inline: auto;
        }

        main {
            min-width: 720px;
        }

        footer {
            flex-wrap: wrap;
        }
    }
</style>
