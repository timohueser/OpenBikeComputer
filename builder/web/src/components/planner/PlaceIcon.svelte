<script lang="ts" module>
    import Icon, { ICON_PATHS } from '../../lib/ui/Icon.svelte';
    import { placeIcon, type PlaceSymbol } from '../../lib/planner/poi-kinds';

    export const placePath = ({ marker, category, placeKind }: PlaceSymbol) => marker ? ICON_PATHS[marker] : placeIcon(category, placeKind);
</script>

<script lang="ts">
    let { place }: { place: PlaceSymbol } = $props();
</script>

<span class="place-icon" class:geographic={!!place.marker} class:street={place.marker === 'street'}>
    <Icon path={placePath(place)} size={place.marker ? 18 : 16} />
</span>

<style>
    .place-icon { display: grid; flex: none; place-items: center; box-sizing: border-box; width: 28px; height: 28px; border: 1.5px solid var(--ink); border-radius: 50%; background: var(--panel); color: var(--ink); }
    .place-icon:where(.geographic) { border-radius: var(--radius-frame); border-color: var(--water); background: var(--water); color: var(--panel); }
    .place-icon:where(.street) { background: var(--panel); color: var(--water); }
    .geographic :global(svg) { stroke-width: 1.9; }
</style>
