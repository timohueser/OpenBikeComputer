<script lang="ts" module>
    /** What the part under the pointer does, and its key. */
    export type Hint = { text: string; key?: string };
</script>

<script lang="ts">
    import { onMount, tick, type Snippet } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';

    /** The frame of a map popup, with a close button, Escape, and the focus, which it takes on mount unless `takeFocus`
     * is false and gives back to the opener on close, or to its map when the opener has gone. It never takes the focus
     * from a control that the rider chose meanwhile. Its style gives the parts of each popup one look: a
     * `header` with a `.glyph`, the title and a `.meta` line, `.facts`, `.subs` of second actions, `.rows` of a list, and
     * a `.dock` at the bottom with the `.hint` line and the `.tiles`, which are tile keys. The part marked `data-aim` is
     * straight over the point of the popup. A part with `data-hint` gives its text to `children` while the pointer or the
     * focus is on it, and one with `data-key` takes that key; Enter takes the `.go` tile. Left and Right give `children` a
     * shift, by which a row moves its `.go` along its tiles; with no `.go`, they choose the next radio, past a radio
     * marked `data-asks`, whose choice opens a question of its own. */
    let { label, onClose, takeFocus = true, children }: {
        label: string;
        onClose: () => void;
        takeFocus?: boolean;
        children: Snippet<[Hint | null, number]>;
    } = $props();

    let root: HTMLDivElement;
    let opener: HTMLElement | null = null;
    let hint = $state<Hint | null>(null);
    let shift = $state(0);

    onMount(() => {
        opener = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null;
        // The map moves this content into its popup after mounting, in the same update. A wait for a frame would be too long:
        // the opener can be gone, so an Escape before that frame would reach the page and leave the focus nowhere.
        void tick().then(() => {
            if (!takeFocus || !root?.isConnected) return;
            const at = document.activeElement;
            if (at === opener || at === document.body || root.contains(at)) root.focus({ preventScroll: true });
        });
    });

    function close() {
        // An opener can leave before the popup mounts or while it is open, such as the mark of a place that its pin now shows.
        const back = opener?.isConnected ? opener : root.closest('.maplibregl-map')?.querySelector<HTMLElement>('.maplibregl-canvas');
        onClose();
        back?.focus({ preventScroll: true });
    }

    function key(event: KeyboardEvent) {
        const target = event.target as HTMLElement;
        if (target.closest('input, select') || event.ctrlKey || event.metaKey || event.altKey) return;
        if (event.key === 'Escape') {
            event.stopPropagation();
            close();
            return;
        }
        if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
            // The arrows on a part are its own, as in a radio group.
            if (target !== root) return;
            const step = event.key === 'ArrowRight' ? 1 : -1;
            const radios = [...root.querySelectorAll<HTMLElement>('[role="radio"]:not(:disabled, [data-asks])')];
            if (root.querySelector('.go')) shift += step;
            else if (radios.length) {
                const at = radios.findIndex(radio => radio.getAttribute('aria-checked') === 'true');
                radios[at < 0 ? (step > 0 ? 0 : radios.length - 1) : (at + step + radios.length) % radios.length].click();
            } else return;
            event.preventDefault();
            event.stopPropagation();
            return;
        }
        // Enter on a button is the click of that button.
        if (event.key === 'Enter' && target !== root) return;
        const name = event.key === 'Backspace' ? 'delete' : event.key.toLowerCase();
        const part = name === 'enter' ? root.querySelector<HTMLElement>('.go:not(:disabled)')
            : [...root.querySelectorAll<HTMLElement>('[data-key]:not(:disabled)')].find(part => part.dataset.key!.toLowerCase() === name);
        if (!part) return;
        event.preventDefault();
        part.click();
    }

    function aim(event: Event) {
        const part = (event.target as HTMLElement).closest<HTMLElement>('[data-hint]');
        hint = part && root.contains(part) ? { text: part.dataset.hint!, key: part.dataset.key } : null;
    }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<!-- The keys are taken on the popup itself: a delegated handler would see them after the map, which pans with the arrows. -->
<div class="callout" bind:this={root} tabindex="-1" role="dialog" aria-label={label}
    {@attach node => { node.addEventListener('keydown', key); return () => node.removeEventListener('keydown', key); }}
    onpointerover={aim} onfocusin={aim} onpointerleave={() => hint = null} onfocusout={() => hint = null}>
    <button type="button" class="close" onclick={close} aria-label="Close"><Icon name="close" size={16} /></button>
    {@render children(hint, shift)}
</div>

<style>
    /* The map sets the free room; the content scrolls as a last resort. With the outline of the popup it is 318 px wide. */
    .callout {
        position: relative;
        display: flex;
        flex-direction: column;
        gap: 10px;
        width: 315px;
        max-width: var(--callout-width);
        max-height: var(--callout-room);
        box-sizing: border-box;
        overflow-y: auto;
        padding: 12px 12px 0;
        color: var(--ink);
        font: 400 14px/1.4 var(--sans);
        outline: none;
    }
    .callout > :global(*) {
        flex: none;
    }
    .callout :global(button:where(:not(.obc-key))) {
        border: 0;
        background: none;
        color: inherit;
        font: inherit;
        text-decoration: none;
        cursor: pointer;
    }
    .callout :global(button:disabled) {
        cursor: default;
    }
    .close {
        position: absolute;
        top: 12px;
        right: 12px;
        z-index: 2;
        display: grid;
        place-items: center;
        width: 28px;
        height: 28px;
        padding: 0;
        border-radius: 4px;
        color: var(--ink-soft);
        transition: background-color var(--tint) var(--arrive);
    }
    .close:hover {
        background: var(--tan-1);
        color: var(--ink);
    }

    /* The symbol of the thing, its title clear of the close button, and one line under it. */
    .callout :global(header) {
        display: flex;
        align-items: center;
        gap: 8px;
        min-width: 0;
        min-height: 28px;
        padding-right: 34px;
    }
    .callout :global(header > div) {
        flex: 1;
        min-width: 0;
    }
    .callout :global(.glyph) {
        display: grid;
        place-items: center;
        flex: none;
        color: var(--ink);
    }
    /* The symbol of a thing of the map is its mark: a place, a warning, the route, the end of a day. */
    .callout :global(.glyph:is(.place, .warn, .on-route, .day)) {
        box-sizing: border-box;
        width: 30px;
        height: 30px;
        border-radius: 50%;
        font: 700 13px var(--sans);
    }
    .callout :global(.glyph.place) {
        border: 1.5px solid var(--ink);
        background: var(--place-disc);
        color: var(--on-amber);
    }
    .callout :global(.glyph.warn) {
        background: var(--coral);
        color: var(--panel);
    }
    .callout :global(.glyph.on-route) {
        background: var(--route);
        color: var(--panel);
    }
    .callout :global(.glyph.day) {
        border: 2px dashed var(--day);
        background: var(--panel);
    }
    .callout :global(h2) {
        margin: 0;
        font: 700 15px/1.25 var(--sans);
        overflow-wrap: anywhere;
    }
    .callout :global(p) {
        margin: 0;
    }
    .callout :global(.meta) {
        color: var(--ink-soft);
        font-size: 13px;
        font-variant-numeric: tabular-nums;
    }
    .callout :global(a) {
        color: var(--ink);
        text-underline-offset: 3px;
    }
    .callout :global(a:hover) {
        color: var(--link);
    }

    /* A tile is an action: a symbol over one word. The amber tile is the usual one. The tiles share the width. */
    .callout :global(.tiles) {
        display: grid;
        grid-template-columns: repeat(var(--n, 4), minmax(0, 1fr));
        gap: 6px;
    }
    .callout :global(.obc-tile) {
        min-width: 0;
        padding: 0 4px;
        line-height: 1.15;
        text-align: center;
        white-space: normal;
    }
    /* A choice of one: joined tile keys, the chosen one down. */
    .callout :global(.track) {
        display: grid;
        grid-template-columns: repeat(var(--n, 4), minmax(0, 1fr));
    }
    /* The choice and, at the far end, the tile that removes. */
    .callout :global(.split) {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 66px;
        align-items: center;
        gap: 6px;
    }

    /* The line over the tiles explains the part under the pointer; its key is at the end of the line. */
    .callout :global(.hint) {
        display: flex;
        align-items: center;
        gap: 8px;
        min-height: 22px;
        color: var(--ink-soft);
    }
    .callout :global(.hint kbd) {
        margin-left: auto;
    }
    /* The usual actions stay in view at the bottom while a long popup scrolls. */
    .callout :global(.dock) {
        position: sticky;
        bottom: 0;
        display: grid;
        gap: 8px;
        /* Its ground starts over the hint, so the text that scrolls under it ends clear of the line. */
        margin: -8px -12px 0;
        padding: 8px 12px 12px;
        background: var(--panel);
    }

    /* A second action is a small quiet key with its symbol before its name. */
    .callout :global(.subs) {
        display: grid;
        grid-template-columns: repeat(var(--n, 2), minmax(0, 1fr));
        gap: 6px;
    }
    .callout :global(.sub) {
        justify-content: flex-start;
        min-width: 0;
    }
    .callout :global(.sub svg) {
        flex: none;
        color: var(--ink-soft);
    }
    .callout :global(.sub span + svg) {
        margin-left: auto;
    }

    /* An entry of a list: a symbol, a name, and a note at the right. */
    .callout :global(.rows) {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        gap: 2px;
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .callout :global(.row) {
        display: flex;
        align-items: center;
        gap: 10px;
        width: 100%;
        min-height: 40px;
        padding: 0 8px;
        border-radius: var(--radius-control);
        font: 600 14px var(--sans);
        text-align: left;
        transition: background-color var(--tint) var(--arrive);
    }
    .callout :global(.row:hover) {
        background: var(--tan-1);
    }
    .callout :global(.row svg) {
        flex: none;
        color: var(--ink-soft);
    }
    .callout :global(.row span),
    .callout :global(.row small) {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .callout :global(.row small) {
        flex-shrink: 100;
        margin-left: auto;
        color: var(--ink-soft);
        font: 400 13px var(--sans);
    }

    /* Facts with a symbol each, one to a line. */
    .callout :global(.facts) {
        display: grid;
        gap: 6px;
        margin: 0;
        padding: 0;
        list-style: none;
        font-variant-numeric: tabular-nums;
    }
    .callout :global(.fact) {
        display: flex;
        align-items: center;
        gap: 8px;
        min-width: 0;
    }
    .callout :global(.fact > svg) {
        flex: none;
        color: var(--ink-soft);
    }
    .callout :global(.fact > a),
    .callout :global(.fact > span) {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    /* The last part holds the room under it: the dock fills that room, and a negative margin would move it as it sticks.
       After the rules of the parts, so that it sets their margin. */
    .callout > :global(:last-child) {
        margin-bottom: 12px;
    }
    .callout > :global(.dock:last-child) {
        margin-bottom: 0;
    }
    .callout :global(:focus-visible:where(:not(.obc-key))) {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    .callout :global(.row:focus-visible) {
        outline-offset: -2px;
    }
</style>
