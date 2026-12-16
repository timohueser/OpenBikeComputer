<!-- The frame of a page with a list beside a map: the head, the list, the map in a frame, and the card of the selected item
     in the sidebar or over the map. The tabs of the page are the title of the head, since the top bar names the page; a page with no tabs
     shows its title there. On a phone the map is under the list, and the card is at the bottom of the screen. A row and
     the lines of its row light together: under the pointer on either side, or when a key focuses the row. -->
<script lang="ts">
    import { tick, untrack, type Snippet } from 'svelte';
    import { on } from 'svelte/events';
    import { MediaQuery } from 'svelte/reactivity';
    import type { TransitionConfig } from 'svelte/transition';
    import Icon from '../../lib/ui/Icon.svelte';
    import { arrive, speed, still } from '../../lib/ui/motion';
    import type { Box, Item } from './filter';
    import type { MapOverlay } from './RoutesMap.svelte';
    import { HoverState } from './hover.svelte';

    let { title, wide = false, sidebar = false, failure, items, shown, selected, marked, fit, place, look, credits, together, onselect, onview, overlay, pick, tabs, actions, bar, list, mapButtons, card }: {
        title: string;
        wide?: boolean;
        /** In a two-column view the selection can take the place of the list. */
        sidebar?: boolean;
        failure?: string;
        /** The props of the map. */
        items: Item[];
        shown: Item[];
        selected: string[];
        marked?: string[];
        fit: number;
        place?: { lon: number; lat: number; box?: Box };
        look: 'route' | 'ride' | 'signed';
        /** The credits that the map shows after its own: of the pictures that the page shows, of the sources of its routes. */
        credits: string[];
        /** The lines of the row of a line, its lead line first: the row has it as `data-line`. */
        together: (id: string) => string[];
        onselect: (id: string | undefined) => void;
        onview: (view: Box) => void;
        overlay?: MapOverlay;
        pick?: { text: string; cancel: () => void; onpick: (at: [number, number]) => void };
        /** `Tabs` with `title`: they stand for the title, which stays for a screen reader. */
        tabs?: Snippet;
        /** The keys at the end of the head: small ones (`obc-small`) when `small` is true. */
        actions: Snippet<[small: boolean]>;
        /** Over the list and the map, as wide as the page. */
        bar?: Snippet;
        /** The content of the list. Each row has the id of its lead line in `data-line`. */
        list: Snippet;
        /** At the top right of the map, left of its zoom buttons. */
        mapButtons?: Snippet;
        /** The card of the selected item. The page gives it only while an item is selected. It gets a function that
         * moves the focus to the current row of the list: a card that closes itself calls it first, because its close
         * button goes with it. */
        card?: Snippet<[() => void, boolean?]>;
    } = $props();

    /** The card leaves faster than it comes: it sinks a little, and with reduced motion it only fades. */
    const leave = (_node: Element): TransitionConfig => ({ duration: speed.openOut, easing: arrive, css: t => `opacity: ${t}; transform: translateY(${still() ? 0 : (1 - t) * 4}px)` });

    // The phone layout of the styles: the keys have a row of their own, with small keys.
    const phone = new MediaQuery('max-width: 760px');
    const roomy = new MediaQuery('(min-width: 761px) and (height > 480px)');
    const detail = $derived(sidebar && roomy.current && !!card);
    let backButton = $state<HTMLButtonElement>();
    /** The height of the selected card when it covers the bottom of the map. */
    let cardHeight = $state(0);
    let mapBox: HTMLElement, backTo: (() => void) | undefined;
    let mapButton = $state<HTMLButtonElement>();
    function scrollToMap() {
        mapBox.scrollIntoView({ block: 'start', behavior: 'instant' });
    }
    function showMap() {
        scrollToMap();
        mapBox.querySelector('canvas')?.focus({ preventScroll: true });
    }
    function showResults() {
        backTo = undefined;
        pick?.cancel();
        if (card) onselect(undefined);
        window.scrollTo({ top: 0, behavior: 'instant' });
        mapButton?.focus({ preventScroll: true });
    }
    // On a phone, moving the start can change the height of the list above the map.
    const inspecting = $derived(phone.current && !!overlay && !!(card || pick));
    $effect(() => {
        if (inspecting) {
            const top = window.scrollY;
            backTo = mapBox.getBoundingClientRect().top < window.innerHeight / 2
                ? scrollToMap : () => window.scrollTo({ top, behavior: 'instant' });
            scrollToMap();
        } else if (backTo) {
            backTo();
            backTo = undefined;
        }
    });
    /** The width of the buttons of the page on the map: the credits of the map end before them. */
    let buttonsWidth = $state(0);
    let listBox = $state<HTMLElement>();
    const hover = new HoverState();
    /** The lead line of the lit row: another line of the same row changes nothing on the map or in the list. */
    const lead = $derived(hover.id === undefined ? undefined : together(hover.id)[0]);
    /** The focus that `toRow` moves lights nothing: after the close button the rider sees nothing lit. */
    let quiet = false;
    // With no scroll: on a phone the list is above the map, and the rider who closes the card looks at the map.
    function toRow() {
        quiet = true;
        listBox?.querySelector<HTMLElement>('[aria-current="true"]')?.focus({ preventScroll: true });
        quiet = false;
    }

    // Keep the list mounted at its scroll position, including the same route on multiple shelves.
    $effect.pre(() => {
        if (!detail) return;
        const opener = document.activeElement;
        untrack(() => hover.leave('list'));
        hover.blur();
        void tick().then(() => backButton?.focus({ preventScroll: true }));
        return () => {
            if (!backButton?.parentElement?.contains(document.activeElement)) return;
            void tick().then(() => {
                if (opener instanceof HTMLElement && opener.isConnected && opener.matches('[data-line], canvas')) {
                    opener.focus({ preventScroll: true });
                } else if (listBox?.querySelector('[aria-current="true"]')) toRow();
                else mapBox?.querySelector('canvas')?.focus({ preventScroll: true });
            });
        };
    });

    const lineOf = (target: EventTarget | null) => (target as Element | null)?.closest<HTMLElement>('[data-line]')?.dataset.line;
    /** A tap lights nothing: it selects. */
    const mouse = (event: PointerEvent) => event.pointerType === 'mouse' || event.pointerType === 'pen';
    /** The last place of the pointer in the list, to find the row under it when the list moves under a still pointer. */
    let pointer: { x: number; y: number } | undefined, frame = 0;
    function onpointerover(event: PointerEvent) {
        if (!mouse(event)) return;
        pointer = { x: event.clientX, y: event.clientY };
        hover.point(lineOf(event.target), 'list');
    }
    function onpointermove(event: PointerEvent) {
        if (mouse(event)) pointer = { x: event.clientX, y: event.clientY };
    }
    function onpointerleave() {
        pointer = undefined;
        hover.leave('list');
    }
    function lookup() {
        const at = pointer;
        if (at) hover.lookup(() => lineOf(document.elementFromPoint(at.x, at.y)));
    }
    function onscroll() {
        if (pointer && !frame) frame = requestAnimationFrame(() => { frame = 0; lookup(); });
    }
    // A click or a tap on a row does not match `:focus-visible`, a key does.
    function onfocusin(event: FocusEvent) {
        const row = (event.target as Element).closest<HTMLElement>('[data-line]');
        if (quiet || !row?.matches(':focus-visible')) hover.blur();
        else hover.focus(row.dataset.line!);
    }
    $effect(() => {
        void shown;
        void tick().then(lookup);
    });
    // The listeners only watch the rows: the list box is no control, so they are not attributes that ask for a role.
    $effect(() => {
        const box = listBox;
        if (!box) return;
        const stops = [on(box, 'pointerover', onpointerover), on(box, 'pointermove', onpointermove), on(box, 'pointerleave', onpointerleave),
            on(box, 'scroll', onscroll, { capture: true }), on(box, 'focusin', onfocusin), on(box, 'focusout', () => hover.blur())];
        return () => { for (const stop of stops) stop(); cancelAnimationFrame(frame); };
    });

    /** The rows that have `data-hover`. The marks change outside the state of the rows, so only those rows change. A
     * row that the list draws later gets its mark at the next change. */
    let lit: Element[] = [];
    $effect(() => {
        const line = lead;
        for (const row of lit) row.removeAttribute('data-hover');
        lit = line === undefined || !listBox ? [] : [...listBox.querySelectorAll(`[data-line="${CSS.escape(line)}"]`)];
        for (const row of lit) row.setAttribute('data-hover', '');
    });

    // A card that is fixed at the bottom of the screen covers the end of the document: the document gets its height
    // as room there. The rule of the phone layout reads it.
    $effect(() => {
        if (!phone.current || !card || !cardHeight) return;
        document.body.style.setProperty('--card-room', `${cardHeight + 24}px`);
        return () => { document.body.style.removeProperty('--card-room'); };
    });
</script>

<!-- Escape closes the card as the close button does, and lights nothing either: the row that a key focused goes dark until
     the next key moves the focus. Escape in an open window closes only the window. -->
<svelte:window onkeydown={event => { if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('dialog[open]')) hover.blur(); }} />

<div class="routes-page">
    <header>
        <h1 class:visually-hidden={tabs}>{title}</h1>
        {#if tabs}<div class="tabs">{@render tabs()}</div>{/if}
        <nav class="buttons" aria-label={title}>
            {@render actions(phone.current)}
            {#if phone.current && overlay}
                <button bind:this={mapButton} class="obc-key obc-small obc-square" type="button" aria-label="Show map" title="Show map" onclick={showMap}><Icon name="map" size={18}/></button>
            {/if}
        </nav>
    </header>
    <div class="body">
        {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
        {@render bar?.()}
        <div class="cards" class:wide>
            <div class="list" inert={detail} bind:this={listBox}>{@render list()}</div>
            {#if detail && card}
                <div class="details">
                    <button bind:this={backButton} type="button" class="obc-key obc-quiet obc-small" onclick={() => onselect(undefined)}><Icon name="back" size={16}/>Back to results</button>
                    {#key selected[0]}<div class="reading">{@render card(toRow, true)}</div>{/key}
                </div>
            {/if}
            {#if phone.current && overlay}
                <button class="obc-key obc-small obc-quiet return" type="button" onclick={showResults}><Icon name="up" size={16}/>Back to results</button>
            {/if}
            <div class="map" bind:this={mapBox} style:--map-buttons={mapButtons ? `${buttonsWidth + 10}px` : null}>
                {#await import('./RoutesMap.svelte') then { default: RoutesMap }}
                    <RoutesMap {items} {shown} {selected} {marked} {fit} {place} covered={!card || detail ? 0 : cardHeight ? cardHeight + 12 : null} {credits}
                        {look} {together} {overlay} {pick} hovered={lead} onhover={id => id === undefined ? hover.leave('map') : hover.point(id, 'map')} {onselect} {onview} />
                {:catch error}
                    <p class="note">{error instanceof Error ? error.message : String(error)}</p>
                {/await}
                {#if mapButtons}<div class="map-buttons" bind:clientWidth={buttonsWidth}>{@render mapButtons()}</div>{/if}
                {#if card && !detail}
                    <div class="selected" bind:offsetHeight={cardHeight} out:leave>{@render card(toRow)}</div>
                {/if}
            </div>
        </div>
    </div>
</div>

<style>
    /* The picture box of a row of the list. */
    .routes-page {
        --row-picture-width: 116px;
        --row-picture-height: 84px;
        display: flex;
        flex-direction: column;
        height: 100%;
    }
    /* The head is on the page. Its texts stand on one line: on the last baseline, since the first baseline of a key with
       an icon is the bottom of the icon. The title or the tabs reach down to the line of the head. */
    header {
        display: flex;
        flex: none;
        align-items: center;
        align-items: last baseline;
        gap: 20px;
        padding: 0 24px;
        border-bottom: 1px solid var(--line);
    }
    /* A title is as an open tab, so the head has one form with tabs and with none. */
    h1, .tabs {
        margin: 0;
        font: 800 24px/1 var(--sans);
        letter-spacing: -.01em;
    }
    h1, .tabs :global([role="tab"]) {
        padding: 16px 0 22px;
    }
    .buttons {
        display: flex;
        gap: 8px;
        margin-left: auto;
    }
    .body {
        display: flex;
        flex: 1;
        flex-direction: column;
        gap: 14px;
        min-height: 0;
        padding: 16px 24px;
        background: var(--panel);
    }
    .failure {
        margin: 0;
        color: var(--coral);
    }
    .cards {
        display: grid;
        flex: 1;
        grid-template-columns: 400px minmax(0, 1fr);
        grid-template-rows: minmax(0, 1fr);
        gap: 16px;
        min-height: 0;
    }
    @media (min-width: 1000px) and (height > 480px) {
        .cards.wide {
            grid-template-columns: min(52%, clamp(640px, 46%, 720px)) minmax(0, 1fr);
        }
    }
    .list {
        display: flex;
        flex-direction: column;
        min-height: 0;
    }
    .list[inert] {
        grid-area: 1 / 1;
        visibility: hidden;
    }
    .details {
        display: flex;
        grid-area: 1 / 1;
        flex-direction: column;
        align-items: flex-start;
        gap: 8px;
        min-height: 0;
    }
    .reading {
        width: 100%;
        overflow-y: auto;
        border-top: 1px solid var(--line);
    }
    /* A size container, so the height limit of the card over it follows its height. */
    .map {
        position: relative;
        overflow: hidden;
        container-type: size;
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
        background: var(--parchment);
    }
    .note {
        margin: 32px 16px;
        color: var(--ink-soft);
    }
    .map-buttons {
        position: absolute;
        z-index: 2;
        /* Beside the zoom keys of the map: their margin of 12 px, their width of 38 px, and 10 px. */
        top: 12px;
        right: 60px;
        display: flex;
        flex-direction: column;
        align-items: flex-end;
        gap: 6px;
    }
    @container (min-width: 480px) {
        .map-buttons { flex-direction: row; }
    }
    /* The whole card with its close button stays in the map: its long text scrolls inside it. A card with a long text
       leaves a third of the map free for the line of its route, unless that leaves the card too little room. */
    .selected {
        position: absolute;
        z-index: 2;
        right: 12px;
        bottom: 12px;
        left: 12px;
        --card-height: min(100cqh - 24px, max(65cqh, 330px));
    }
    /* A low window, such as a phone on its side: the head and the page are tighter, so the card keeps room for its text. */
    @media (max-height: 480px) and (min-width: 761px) {
        header {
            padding-top: 4px;
        }
        h1, .tabs {
            font-size: 20px;
        }
        h1, .tabs :global([role="tab"]) {
            padding-block: 4px 17px;
        }
        .body {
            gap: 6px;
            padding-block: 6px;
        }
        .selected {
            right: 8px;
            bottom: 8px;
            left: 8px;
            --card-height: calc(100cqh - 16px);
        }
    }
    @media (max-width: 760px) {
        .routes-page {
            height: auto;
        }
        /* The title or the tabs have the first row and the line of the head. The keys are under the line, on the page,
           on either tab in the same place. In a narrow window the words are smaller and nearer, so that long counts have
           room: the gap goes from 16 px at 320 px to 26 px from 360 px. */
        header {
            flex-wrap: wrap;
            gap: 0;
            padding: 0;
            border-bottom: 0;
        }
        h1, .tabs {
            box-sizing: border-box;
            width: 100%;
            padding-inline: 16px;
            border-bottom: 1px solid var(--line);
            font-size: clamp(20px, 6.2vw, 24px);
        }
        h1, .tabs :global([role="tab"]) {
            padding-block: 14px;
        }
        .tabs :global([role="tablist"]) {
            column-gap: clamp(16px, 25vw - 64px, 26px);
        }
        .buttons {
            flex-wrap: wrap;
            box-sizing: border-box;
            width: 100%;
            margin: 0;
            padding: 12px 16px 0;
            background: var(--panel);
        }
        .body {
            padding: 12px 16px;
        }
        .cards {
            grid-template-columns: 1fr;
            grid-template-rows: auto;
        }
        .map {
            height: 70vh;
            /* Some browsers give a size container layout containment, which makes the map the containing block of the
               fixed card. */
            container-type: normal;
        }
        .return {
            justify-self: start;
        }
        .wide .map {
            height: calc(100svh - 80px);
            scroll-margin-top: 64px;
        }
        /* The map is under the list, so a card over the map is below the screen after a tap on a row. */
        .selected {
            position: fixed;
            z-index: 20;
            --gap: max(12px, env(safe-area-inset-bottom));
            bottom: var(--gap);
            /* The card is never higher than the screen, and leaves a part of the page over it: its long text scrolls
               inside it, so its buttons stay on the screen. On a high screen it leaves more of the page. */
            --card-height: min(100dvh - 96px - env(safe-area-inset-top) - env(safe-area-inset-bottom), max(60dvh, 360px));
        }
        /* Keep the last strip of a row from showing below the fixed card as the list scrolls. */
        .selected::after {
            content: '';
            position: absolute;
            inset: 100% -12px auto;
            height: var(--gap);
            background: var(--panel);
        }
        :global(body) {
            padding-bottom: var(--card-room, 0);
        }
    }
</style>
