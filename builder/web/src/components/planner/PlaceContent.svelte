<script lang="ts">
    import { LINKS } from '../../lib/constants';
    import { onlinePhoto, articleVariant, type PlaceContent } from '../../lib/planner/place-content';
    import { settings, updateSettings } from '../../lib/settings/settings.svelte';

    let { content, name }: { content: PlaceContent; name: string } = $props();
    const article = $derived(articleVariant(content));
    let failed = $state(false);
    let photoUrl = $state<string>();
    let loading = $state(false);
    /** The source of the photo that the rider asked for; the photo of the next place is asked for again. */
    let asked = $state<string>();
    // Nothing goes to Wikimedia before the rider asks for this photo, or for each photo in the settings.
    const wanted = $derived(settings.photos === 'always' || asked === content.photo?.source_url);
    $effect(() => {
        const photo = content.photo, abort = new AbortController();
        photoUrl = undefined; failed = false; loading = wanted && Boolean(photo?.online_url);
        if (photo && wanted) onlinePhoto(photo, abort.signal).then(url => {
            if (!abort.signal.aborted) photoUrl = url;
        }).catch(() => {}).finally(() => { if (!abort.signal.aborted) loading = false; });
        return () => abort.abort();
    });
</script>

<section class="place-content" aria-label={`About ${name}`}>
    {#if article}
        <p class="article" lang={article.language}>{article.text}</p>
        <p class="credit"><a href={article.attribution.source_url} target="_blank" rel="noopener noreferrer">Wikipedia contributors</a>
            · <a href={article.attribution.license_url} target="_blank" rel="noopener noreferrer">Article licence</a></p>
    {/if}
    {#if content.photo}
        {#if content.photo.online_url && !wanted}
            <div class="subs">
                <button type="button" class="sub obc-key obc-small obc-quiet" onclick={() => asked = content.photo?.source_url}>Show photo</button>
                <button type="button" class="sub obc-key obc-small obc-quiet" onclick={() => updateSettings({ photos: 'always' })}>Always show photos</button>
            </div>
            <p class="credit">The photo comes from Wikimedia Commons in the USA, which receives your IP address.
                <a href={LINKS.privacy} target="_blank" rel="noopener">Privacy notice</a></p>
        {:else}
            {#if photoUrl && !failed}
                <img src={photoUrl} alt={name} loading="lazy" referrerpolicy="no-referrer" onerror={() => failed = true} />
            {:else if loading}
                <p class="credit" role="status">Loading photo…</p>
            {:else}
                <p class="credit">Photo unavailable. Photos need an internet connection.</p>
            {/if}
            <p class="credit">{content.photo.credit.filter(Boolean).join(' · ')}
                · <a href={content.photo.source_url} target="_blank" rel="noopener noreferrer">Photo source</a>
                · <a href={content.photo.license_url} target="_blank" rel="noopener noreferrer">Photo licence</a></p>
        {/if}
    {/if}
</section>

<style>
    .place-content { display: grid; gap: 8px; }
    .article { line-height: 1.5; text-wrap: pretty; overflow-wrap: break-word; }
    img { display: block; width: 100%; max-height: 240px; object-fit: contain; }
    .credit { font-size: 11px; line-height: 1.5; color: var(--ink-soft); }
    a { color: inherit; text-underline-offset: 2px; }
    a:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px; }
</style>
