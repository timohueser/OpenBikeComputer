<script lang="ts">
    import Check from '../../lib/ui/Check.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import MapControlPanel from './MapControlPanel.svelte';
    import { categoryIds, placeCategories, type PlaceCategory } from '../../lib/planner/poi-kinds';
    import { placeChoice, toggleHighlight, toggleKind } from '../../lib/planner/place-choice.svelte';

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

<MapControlPanel label="Kinds of places">
    {#snippet button()}
        {#if placeChoice.highlight}
            <span class="mark lit"><Icon path={placeCategories[placeChoice.highlight].icon} size={14} /></span>
        {:else}
            <Icon name="place" />
        {/if}
    {/snippet}
    <div class="places">
        <div class="head" aria-hidden="true"><span>Show</span><strong>Places</strong><span class="end">Highlight</span></div>
        <ul>
            {#each categoryIds as kind (kind)}
                {@const { icon, plural } = placeCategories[kind]}
                {@const shown = placeChoice.kinds.includes(kind)}
                <li>
                    <Check checked={shown} label={plural} onchange={() => toggleKind(kind)} />
                    <!-- The highlight key is the mark of the kind on the map. -->
                    <button type="button" class="highlight" aria-pressed={placeChoice.highlight === kind} aria-label={`Highlight ${plural}`} {@attach button => highlight(button, kind)}>
                        <span class="mark" class:lit={(preview ?? placeChoice.highlight) === kind} class:hidden={!shown && preview !== kind}><Icon path={icon} size={15} /></span>
                    </button>
                </li>
            {/each}
        </ul>
        <p>Icons show when you zoom in. A highlighted kind shows from further out.</p>
    </div>
</MapControlPanel>

<style>
    .places { width: 250px; max-width: 100%; box-sizing: border-box; padding: 6px 4px; }
    .head { display: flex; align-items: center; height: 24px; padding: 0 10px; color: var(--ink-soft); font-size: 12px; }
    .head strong { margin-left: 4px; color: var(--ink); font-size: 15px; }
    .head .end { margin-left: auto; }
    ul { margin: 0; padding: 0; list-style: none; }
    li { display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 10px; font-size: 14px; }
    li > :global(label) { flex: 1; min-width: 0; }

    /* The highlight key of a kind, and the key of the panel while a kind is highlighted: a disc, white with a hairline,
       or amber with an ink outline, as a place of the highlighted kind on the map. */
    .mark {
        display: grid; flex: none; place-items: center; box-sizing: border-box; width: 26px; height: 26px; border-radius: 50%;
        border: 1px solid var(--line-strong); background: var(--key); color: var(--ink-soft);
        transition: transform var(--press) var(--arrive);
    }
    .mark.lit { border: 1.5px solid var(--ink); background: var(--amber); color: var(--on-amber); }
    .mark.hidden { opacity: .45; }
    .highlight { display: grid; place-items: center; width: 32px; height: 32px; margin-right: -3px; padding: 0; border: 0; border-radius: 50%; background: none; cursor: pointer; }
    .highlight:active .mark { transform: scale(.95); }
    p { margin: 6px 10px 4px; font-size: 12px; line-height: 1.45; color: var(--ink-soft); }

    @media (hover: hover) and (pointer: fine) {
        .highlight:hover .mark:not(.lit) { border-color: var(--ink-soft); color: var(--ink); }
    }
    @media (prefers-reduced-motion: reduce) {
        .mark { transition: none; }
        .highlight:active .mark { transform: none; }
    }
</style>
