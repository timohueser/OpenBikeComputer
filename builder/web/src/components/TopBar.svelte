<script lang="ts">
    import Icon from '../lib/ui/Icon.svelte';
    import { ROUTES } from '../lib/routes';

    let { links, device, onsync, settings }: {
        links: { href: string; label: string; current: boolean }[];
        /** The remembered device; null before a first connection. `sync` is `problem` after a problem of the last sync. */
        device: { name: string; connected: boolean; sync: 'running' | 'problem' | null } | null;
        onsync: () => void;
        settings: boolean;
    } = $props();
    // A host that the browser tests do not stub fails the request test, so the address is not `LINKS`.
    const siteBase = import.meta.env.VITE_SITE_BASE || '/';

    let nav: HTMLElement;
    let width = $state(0);
    // The device name can arrive after the current tab. Keep the scroll inside the row.
    $effect(() => {
        const index = links.findIndex(link => link.current);
        if (!width) return;
        const link = nav.querySelector('a:focus') ?? nav.children[index];
        if (!link) return;
        const tab = link.getBoundingClientRect();
        const bar = nav.getBoundingClientRect();
        const inset = parseFloat(getComputedStyle(nav).paddingInlineStart);
        nav.scrollLeft += Math.min(0, tab.left - bar.left - inset) + Math.max(0, tab.right - bar.right + inset);
    });
</script>

<header>
    <a class="brand" href={ROUTES.home}><img src={`${siteBase}brand/app-icon.svg`} alt="" /><span>OpenBikeComputer</span></a>
    <!-- The browser scrolls a focused tab into view only when none of it shows, so a tab cut at the edge would stay cut. -->
    <nav bind:this={nav} bind:clientWidth={width} aria-label="Pages" onfocusin={(event) => (event.target as Element).scrollIntoView({ block: 'nearest', inline: 'nearest' })}>
        {#each links as link (link.href)}
            <a href={link.href} aria-current={link.current ? 'page' : undefined}>{link.label}</a>
        {/each}
    </nav>
    <div class="end">
        {#if device}
            <a class="chip" href={ROUTES.device} aria-label={device.name} title={device.connected ? 'Connected' : 'Not connected'}>
                <span class="dot" class:connected={device.connected}></span><span class="name">{device.name}</span>
            </a>
            {#if device.sync === 'running'}
                <span class="sync obc-turning" role="img" aria-label="Syncing"><Icon name="sync" /></span>
            {:else if device.sync === 'problem'}
                <button type="button" class="sync problem" aria-label="Sync again" title="The last sync had a problem. Sync again." onclick={onsync}><Icon name="sync" /></button>
            {/if}
        {/if}
        <a class="settings" href={ROUTES.settings} aria-label="Settings" aria-current={settings ? 'page' : undefined}><Icon name="gear" size={22} /></a>
    </div>
</header>

<style>
    header {
        display: flex;
        align-items: center;
        gap: 28px;
        height: 56px;
        flex: none;
        padding: 0 24px;
        background: var(--rust);
        color: var(--cream);
    }
    .brand {
        display: flex;
        flex: none;
        align-items: center;
        gap: 11px;
        color: inherit;
        text-decoration: none;
    }
    .brand img {
        width: 30px;
        height: 30px;
        border-radius: var(--radius-frame);
    }
    .brand span {
        font: 700 17px var(--mono);
    }
    /* The pages are folder tabs that stand on the page: the current one takes the colour of the page. */
    nav {
        display: flex;
        align-self: stretch;
        align-items: flex-end;
        gap: 4px;
        min-width: 0;
        overflow-x: auto;
        padding-inline: 4px;
        font-size: 15px;
        white-space: nowrap;
    }
    nav a {
        display: flex;
        align-items: center;
        height: 40px;
        padding: 0 15px;
        scroll-margin-inline: 4px;
        border-radius: var(--radius-frame) var(--radius-frame) 0 0;
        color: inherit;
        text-decoration: none;
        transition: background-color var(--tint) var(--arrive);
    }
    nav a:hover, .chip:hover, .settings:hover, .settings[aria-current="page"] {
        background: color-mix(in srgb, var(--rust) 80%, var(--on-amber));
    }
    nav a[aria-current="page"] {
        background: var(--parchment);
        color: var(--ink);
        font-weight: 700;
    }
    .end {
        display: flex;
        flex: none;
        align-items: center;
        gap: 8px;
        margin-left: auto;
    }
    .chip {
        display: flex;
        align-items: center;
        gap: 7px;
        padding: 4px 10px;
        border: 1px solid color-mix(in srgb, var(--cream) 70%, transparent);
        border-radius: var(--radius-frame);
        color: inherit;
        font-size: 13px;
        text-decoration: none;
    }
    .dot {
        width: 8px;
        height: 8px;
        border: 1.5px solid var(--cream);
        border-radius: 50%;
    }
    .dot.connected {
        border-color: var(--connected-on-rust);
        background: var(--connected-on-rust);
    }
    .sync {
        display: grid;
        place-items: center;
        width: 32px;
        height: 32px;
        padding: 0;
        border: 0;
        border-radius: var(--radius-frame);
        background: none;
        color: inherit;
    }
    .problem {
        position: relative;
        background: var(--cream);
        color: var(--rust);
    }
    /* The mark of a sync that needs the rider. */
    .problem::after {
        position: absolute;
        top: -3px;
        right: -3px;
        width: 8px;
        height: 8px;
        border: 2px solid var(--rust);
        border-radius: 50%;
        background: var(--cream);
        content: '';
    }
    .settings {
        display: grid;
        place-items: center;
        width: 40px;
        height: 40px;
        border-radius: var(--radius-frame);
        color: inherit;
        transition: background-color var(--tint) var(--arrive);
    }
    @media (max-width: 1150px) {
        .brand span { font-size: 14px; }
    }
    @media (max-width: 760px) {
        header { gap: 12px; padding-inline: 12px; }
        .brand span { display: none; }
        nav { gap: 2px; font-size: 13px; }
        nav a { padding: 0 9px; }
    }
    /* The Device page carries the full name. Tighten the gaps while the sync control needs room. */
    @media (max-width: 480px) {
        header:has(.chip) { gap: 8px; padding-inline: 8px; }
        header:has(.chip) nav a { padding-inline: 7px; }
        .chip .name { display: none; }
        .chip { height: 30px; }
        header:has(.sync) nav a { padding-inline: 5px; }
        .end:has(.sync) { gap: 2px; }
        .end:has(.sync) .chip { padding-inline: 7px; }
    }
    /* A low window, such as a phone on its side, keeps its height for the page. */
    @media (max-height: 480px) {
        header { height: 48px; }
    }
</style>
