<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import MapControlPanel from './MapControlPanel.svelte';
    import { placeCategories, placeGroups, type PlaceCategory } from '../../lib/planner/poi-kinds';
    import { placeChoice, toggleHighlight } from '../../lib/planner/place-choice.svelte';

    /** `preview` is the kind under the pointer or the focus, which the map highlights meanwhile. */
    let { preview = $bindable(null) }: { preview?: PlaceCategory | null } = $props();

    function highlight(button: HTMLButtonElement, kind: PlaceCategory) {
        let timer: ReturnType<typeof setTimeout>;
        const show = () => {
            clearTimeout(timer);
            timer = setTimeout(() => preview = kind, 200);
        };
        const clear = () => {
            clearTimeout(timer);
            if (preview === kind) preview = null;
        };
        button.onpointerenter = button.onfocus = show;
        button.onpointerleave = button.onblur = clear;
        button.onclick = () => { clear(); toggleHighlight(kind); };
        return clear;
    }
</script>

<MapControlPanel label="Highlight places">
    {#snippet button()}
        {#if placeChoice.highlight}
            <span class="lit"><Icon path={placeCategories[placeChoice.highlight].icon} size={14} /></span>
        {:else}
            <Icon name="place" />
        {/if}
    {/snippet}
    <div class="places">
        <h2>Highlight places</h2>
        <div class="groups">
            {#each placeGroups as { label, categories } (label)}
                <div class="group" role="group" aria-label={label}>
                    <h3>{label}</h3>
                    {#each categories as kind (kind)}
                        {@const { icon, plural } = placeCategories[kind]}
                        {@const on = placeChoice.highlight === kind}
                        <button type="button" class={['obc-key obc-tile', on && 'obc-amber']} aria-pressed={on} {@attach button => highlight(button, kind)}><Icon path={icon} size={20} />{plural}</button>
                    {/each}
                </div>
            {/each}
        </div>
        <p>A highlighted kind shows from further out.</p>
    </div>
</MapControlPanel>

<style>
    .places { width: 500px; max-width: 100%; box-sizing: border-box; padding: 12px; }
    h2 { margin: 0 0 10px; font-size: 15px; line-height: 1.3; }
    .groups { display: grid; grid-template-columns: repeat(auto-fill, minmax(84px, 1fr)); gap: 14px 8px; }
    .group { display: grid; gap: 8px; align-content: start; }
    h3 { margin: 0; font-size: 12px; font-weight: 600; line-height: 1.3; color: var(--ink-soft); }
    .group > button { min-width: 0; padding: 0 4px; line-height: 1.15; text-align: center; white-space: normal; }
    p { margin: 12px 0 0; font-size: 12px; line-height: 1.45; color: var(--ink-soft); }

    /* The key of the panel while a kind is highlighted: the disc of that kind on the map. */
    .lit {
        display: grid; place-items: center; box-sizing: border-box; width: 26px; height: 26px; border: 1.5px solid var(--ink); border-radius: 50%;
        background: var(--amber); color: var(--on-amber);
    }
</style>
