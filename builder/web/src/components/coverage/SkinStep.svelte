<script lang="ts">
    // Styles change presentation, never the selected geographic data.

    import type { CoverageStore } from "../../lib/coverage/store.svelte";
    import SkinEditor from "../skin/SkinEditor.svelte";
    import SkinPreviewThumbnail from "../skin/SkinPreviewThumbnail.svelte";
    import type { SkinEntry } from "../../lib/catalog/manifest";
    import { isCustomSkinId } from "../../lib/skin/custom";
    import { renderSkinPreviewFrames, type SkinPreviewFrame } from "../../lib/skin/preview";
    import Icon from "../../lib/ui/Icon.svelte";
    import Segmented from "../../lib/ui/Segmented.svelte";
    import Window from "../../lib/ui/Window.svelte";

    /** `plain`: each skin with its name and no note, for a window of the shell. */
    let { store, plain = false }: { store: CoverageStore; plain?: boolean } = $props();
    let previewUrls = $state<Record<string, string>>({});
    let customPreviewFrames = $state<Record<string, SkinPreviewFrame>>({});
    let editing = $state<SkinEntry | null>(null);
    /** The custom skin of the question before a delete. */
    let doomed = $state<SkinEntry | null>(null);
    let mode = $state<"light" | "dark">("light");
    const modes: { value: "light" | "dark"; label: string }[] = [{ value: "light", label: "Day" }, { value: "dark", label: "Night" }];
    const visibleSkins = $derived(mode === "light" ? store.lightSkins : store.darkSkins);
    const selected = $derived(mode === "light" ? store.lightSkin : store.darkSkin);

    $effect(() => {
        let live = true;
        const objectUrls: string[] = [];
        for (const skin of store.catalog.skins) {
            void store.client
                .skinPreview(skin.id)
                .then((bytes) => {
                    if (!bytes || !live) return;
                    // Copy into an ordinary ArrayBuffer-backed view for Blob's
                    // cross-runtime type and retain the URL for this component only.
                    const copy = Uint8Array.from(bytes);
                    const url = URL.createObjectURL(new Blob([copy], { type: "image/png" }));
                    objectUrls.push(url);
                    previewUrls = { ...previewUrls, [skin.id]: url };
                })
                .catch(() => {
                    // A failed pin is a refusal, not a reason to lose the picker:
                    // keep the neutral placeholder and let the skin remain usable.
                });
        }
        return () => {
            live = false;
            for (const url of objectUrls) URL.revokeObjectURL(url);
        };
    });

    $effect(() => {
        // A catalog skin with no stored picture is drawn here, as a custom skin is.
        const custom = store.skins.filter((skin) => isCustomSkinId(skin.id) || !skin.preview);
        const controller = new AbortController();
        let live = true;
        if (custom.length === 0) {
            customPreviewFrames = {};
        } else {
            void renderSkinPreviewFrames(store.rootBody, custom, { signal: controller.signal })
                .then((frames) => {
                    if (live) customPreviewFrames = frames;
                })
                .catch(() => {
                    // The validated skin remains selectable if wasm or the
                    // fixture cannot load; its card falls back to the neutral shot.
                    if (live) customPreviewFrames = {};
                });
        }
        return () => {
            live = false;
            controller.abort();
        };
    });

</script>

<div class="theme"><Segmented label="Map style theme" options={modes} value={mode} onChange={(value) => (mode = value)} compact /></div>
{#if !plain}<p class="small faint theme-note">Light and dark styles are included.</p>{/if}
<div class="cards" class:plain>
    {#each visibleSkins as skin (skin.id)}
        <button
            type="button"
            class="skin"
            class:selected={selected.id === skin.id}
            aria-label={skin.name}
            aria-pressed={selected.id === skin.id}
            onclick={() => mode === "light" ? (store.lightSkinId = skin.id) : (store.darkSkinId = skin.id)}
        >
            {#if customPreviewFrames[skin.id]}
                <span class="shot">
                    <SkinPreviewThumbnail
                        frame={customPreviewFrames[skin.id]}
                        label={`${skin.name} rendered over Teningen`}
                    />
                </span>
            {:else if previewUrls[skin.id]}
                <img
                    class="shot"
                    src={previewUrls[skin.id]}
                    alt={`${skin.name} rendered over Teningen`}
                    width="240"
                    height="240"
                    loading="lazy"
                />
            {:else}
                <span class="shot placeholder" aria-hidden="true"></span>
            {/if}
            {#if selected.id === skin.id}<span class="tick" aria-hidden="true"><Icon name="check" size={12} /></span>{/if}
            {#if plain || isCustomSkinId(skin.id)}
                <span class="label-line">
                    <span>{skin.name}</span>
                    {#if isCustomSkinId(skin.id)}<span class="custom-tag">custom</span>{/if}
                </span>
            {/if}
        </button>
    {/each}
</div>
<div class="actions">
    <button type="button" class="obc-key obc-small" onclick={() => (editing = selected)}>Edit the colours</button>
    {#if isCustomSkinId(selected.id)}
        <button type="button" class="obc-key obc-small obc-quiet obc-danger" onclick={() => (doomed = selected)}><Icon name="trash" size={16} />Delete</button>
    {/if}
</div>

{#if editing}
    <SkinEditor {store} base={editing} theme={mode === "light" ? "Light" : "Dark"} onclose={() => (editing = null)} />
{/if}

{#if doomed}
    {@const id = doomed.id}
    <Window title={`Delete “${doomed.name}”?`} onClose={() => (doomed = null)}>
        {#snippet children(close)}
            <p>These colours leave this browser. A map on the device keeps them.</p>
            <div class="window-buttons">
                <button type="button" class="obc-key obc-quiet" onclick={close}>Cancel</button>
                <button type="button" class="obc-key obc-danger" onclick={() => { close(); store.deleteCustomSkin(id); }}>Delete</button>
            </div>
        {/snippet}
    </Window>
{/if}

<style>
    /* The switch is as wide as its two keys. */
    .theme {
        display: flex;
    }

    .cards {
        display: flex;
        flex-wrap: wrap;
        gap: 10px;
    }

    .cards.plain {
        margin-top: 12px;
    }

    .theme-note {
        margin: 7px 0 10px;
    }

    /* A picture tile: the chosen one has an ink frame and an amber disc with a tick at its corner. */
    .skin {
        position: relative;
        width: min(100%, 144px);
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 3px;
        padding: 0;
        border: 0;
        background: none;
        color: var(--ink);
        font-size: 13px;
        font-weight: 600;
    }

    .shot {
        display: block;
        box-sizing: border-box;
        width: 100%;
        aspect-ratio: 1;
        height: auto;
        overflow: hidden;
        object-fit: cover;
        border: 1px solid var(--line-strong);
        border-radius: 4px;
        background: var(--parchment-2);
    }

    .skin:hover .shot {
        border-color: var(--ink);
    }

    .selected .shot {
        border: 2px solid var(--ink);
    }

    .tick {
        position: absolute;
        top: -5px;
        right: -5px;
        display: grid;
        place-items: center;
        box-sizing: border-box;
        width: 18px;
        height: 18px;
        border: 1.5px solid var(--ink);
        border-radius: 50%;
        background: var(--amber);
        color: var(--on-amber);
    }

    .placeholder {
        background: linear-gradient(135deg, var(--parchment-2), var(--parchment-3));
    }

    .label-line {
        display: flex;
        align-items: center;
        justify-content: center;
        width: 100%;
        gap: 6px;
    }

    /* Tells a style of the rider from a ready-made style with the same name. */
    .custom-tag {
        color: var(--ink-soft);
        font-weight: 400;
    }

    .actions {
        display: flex;
        align-items: center;
        gap: 8px;
        margin-top: 16px;
    }

    /* Beside the edit key the delete is quiet, at the far end; its window asks before it deletes. */
    .actions .obc-danger {
        margin-left: auto;
    }
</style>
