<!-- A field that finds places near the map view and offers them to choose. -->
<script lang="ts">
    import { onDestroy } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { findPlaces, type Box, type FoundPlace } from './filter';

    let { view, label, placeholder, autofocus = false, onchoose }: {
        view?: Box;
        label: string;
        placeholder: string;
        autofocus?: boolean;
        onchoose: (place: FoundPlace) => void;
    } = $props();

    const WAIT_MS = 300;
    let query = $state(''), found = $state.raw<FoundPlace[] | null>(null), failure = $state('');
    let timer: ReturnType<typeof setTimeout> | undefined, controller: AbortController | undefined;

    function search() {
        clearTimeout(timer);
        controller?.abort();
        const text = query.trim();
        [found, failure] = [null, ''];
        if (!text) return;
        timer = setTimeout(() => {
            const current = controller = new AbortController();
            findPlaces(text, view ?? [-180, -85, 180, 85], current.signal).then(
                places => { if (!current.signal.aborted) found = places; },
                reason => { if (!current.signal.aborted) failure = reason instanceof Error ? reason.message : String(reason); });
        }, WAIT_MS);
    }

    onDestroy(() => { clearTimeout(timer); controller?.abort(); });
</script>

<div class="place-search">
    <label class="obc-field">
        <Icon name="search" size={18} />
        <!-- svelte-ignore a11y_autofocus -->
        <input type="search" aria-label={label} {placeholder} {autofocus} bind:value={query} oninput={search} />
    </label>
    {#if failure || found}
        <div class="found">
            {#each found ?? [] as place (place.box.join() + place.name)}
                <button type="button" class="obc-item" onclick={() => onchoose(place)}>
                    {place.name}<small>{[place.kind.replaceAll('_', ' '), place.region].filter(Boolean).join(' · ')}</small>
                </button>
            {:else}
                <p class="note">{failure || 'No place found.'}</p>
            {/each}
        </div>
    {/if}
</div>

<style>
    .place-search {
        display: flex;
        flex-direction: column;
    }
    .obc-field {
        min-width: 240px;
        margin: 2px 2px 4px;
    }
    .found {
        display: flex;
        flex-direction: column;
    }
    button {
        display: flex;
        flex-direction: column;
        justify-content: center;
        white-space: nowrap;
    }
    small, .note {
        color: var(--ink-soft);
    }
    small {
        font-size: 12px;
        font-weight: 400;
    }
    .note {
        margin: 4px 8px 6px;
    }
</style>
