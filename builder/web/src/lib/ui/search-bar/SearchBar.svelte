<!-- A search bar: a text field, then fixed slots as joined keys. Each slot shows its values as words and opens one panel
     under it; the list of the text field is a panel too, and one panel is open at a time. Enter in the field sends the
     words of each value to its slot. The cross in the field empties the search, and on a page that asks for it "Undo"
     brings it back for a short time. The bar lays out by its own width: a wide bar has the slots beside the field, a
     narrow bar under it, and the two share one outline. A page can let the row of the slots fold away while the rider
     does not search. -->
<script lang="ts" module>
    /** `words` are the values of the slot in their order; `unset` shows when it has none. `set` says that a value differs
     * from its default, also one with no word, so "Reset" has work. A slot with `off` is disabled and shows `off`. The
     * panel of a `wide` slot can be wider than a narrow bar, over what is beside the bar, where the window has room. */
    export interface Slot { id: string; icon: string; label: string; words: string[]; unset: string; set: boolean; off?: string; wide?: boolean }
</script>

<script lang="ts" generics="V extends Value, P extends Place">
    import { untrack, type Snippet } from 'svelte';
    import Icon from '../Icon.svelte';
    import Field, { type FieldProps, type Place } from './Field.svelte';
    import { curve, drop, pop, reveal, rise, speed, still } from '../motion';
    import type { Value } from './read';

    let { label, slots, field, panel, onreset, empty, onclear, onundo, folds = false, open = $bindable(), text: typed = $bindable('') }: {
        label: string;
        slots: Slot[];
        field: FieldProps<V, P>;
        /** The content of the panel of a slot. */
        panel: Snippet<[id: string]>;
        /** Sets the values of the slot to their defaults. */
        onreset: (id: string) => void;
        /** No slot that is on holds a value: with an empty field, the cross hides. */
        empty: boolean;
        onclear: () => void;
        /** Brings back the search that the cross emptied. Without it, the cross has no "Undo". */
        onundo?: () => void;
        /** The row of the slots of a narrow bar shows only while the rider searches: the bar has the focus, or the search
         * holds a value. */
        folds?: boolean;
        /** The id of the slot whose panel is open. */
        open?: string;
        /** The text of the field. */
        text?: string;
    } = $props();

    const UNDO_MS = 8000, SHOWN = 2;
    let bar = $state<HTMLElement>(), panelWidth = $state(0), barWidth = $state(0);
    /** The width of a narrow bar, whose panels are as wide as the bar; the CSS of the two rows has it too. */
    const NARROW_PX = 720;
    /** The room under the bar and from its left edge, less a margin: a panel fits in it. The room ends at the box that
     * clips a panel, which is the nearest box around the bar that scrolls, else the window. */
    let below = $state(0), beside = $state(0);
    function measure() {
        if (!bar) return;
        let clip = bar.parentElement;
        while (clip && getComputedStyle(clip).overflowY === 'visible') clip = clip.parentElement;
        const box = bar.getBoundingClientRect(), frame = clip?.getBoundingClientRect();
        below = Math.min(innerHeight, frame?.bottom ?? innerHeight) - box.bottom - 18;
        beside = Math.min(innerWidth, frame?.right ?? innerWidth) - box.left - 16;
    }
    /** "Undo" shows after the cross until its time ends or the search holds a value again. */
    let undoing = $state(false), timer: ReturnType<typeof setTimeout> | undefined;
    /** The text before the cross, and whether the list of the field is open. */
    let clearedText = '', listing = $state(false);
    const blank = $derived(empty && !typed);
    /** The bar has the focus, or the last press ended in it: in some browsers a click gives a button no focus. */
    let within = $state(false);
    // At the end of a press or a key, not at the blur: the slots fold after the click, so nothing moves under the pointer.
    const settle = (event: Event) => within = [document.activeElement, event.target].some(at => bar?.contains(at as Node | null));
    /** The slots show. A wide bar has them beside the field, so they take no room of their own. */
    const shown = $derived(!folds || barWidth > NARROW_PX || within || !blank);
    const current = $derived(shown ? slots.find(slot => slot.id === open && !slot.off) : undefined);
    const button = (id: string) => bar?.querySelector<HTMLElement>(`[data-slot="${CSS.escape(id)}"]`);
    /** The panel starts under its slot and stays inside the bar; a narrow bar has it at its left edge. */
    const left = $derived.by(() => {
        if (!current || !bar || barWidth <= NARROW_PX) return 0;
        const at = button(current.id)?.offsetLeft ?? 0;
        return Math.max(0, Math.min(at, barWidth - panelWidth));
    });
    /** The arrow of the panel points at the middle of its slot. */
    const arrow = $derived.by(() => {
        const key = current && button(current.id);
        return key ? key.offsetLeft + key.offsetWidth / 2 - left : 0;
    });

    const text = (words: string[]) => words.length > SHOWN ? `${words.slice(0, SHOWN).join(' · ')} +${words.length - SHOWN}` : words.join(' · ');

    function close(focus: boolean) {
        const id = open;
        open = undefined;
        if (focus && id) button(id)?.focus();
    }
    /** The cross. A page calls it for a control of its own that clears the search, so that control has "Undo" too. */
    export function clear() {
        // The press on the cross was in the bar, and the cross leaves with the focus, which no event says.
        within = false;
        open = undefined;
        [clearedText, typed] = [typed, ''];
        onclear();
        if (!onundo) return;
        undoing = true;
        clearTimeout(timer);
        timer = setTimeout(() => undoing = false, UNDO_MS);
    }
    function undo() {
        undoing = false;
        clearTimeout(timer);
        typed = clearedText;
        onundo?.();
    }
    // Any change that gives the search a value ends "Undo".
    $effect(() => {
        if (!blank) undoing = false;
    });
    // The list of the field and the panel of a slot close each other. A panel that closes ends a search.
    $effect(() => {
        if (listing) untrack(() => open = undefined);
    });
    // Before the panel or the list shows, so it comes in its final size.
    $effect.pre(() => {
        if (open || listing) untrack(measure);
    });
    let was: string | undefined;
    $effect(() => {
        const now = open;
        if (now) untrack(() => listing = false);
        if (was && now !== was) untrack(() => field.onsearch());
        was = now;
    });

    /** The words of a value that fly from the field to their slot, one after the other. `left` and `top` are in the bar. */
    let ghosts = $state<{ id: number; slot: string; label: string; left: number; top: number; from: DOMRect; to: DOMRect; delay: number }[]>([]), flights = 0;
    /** The words of a value fly from `from` to its slot, which then flashes. With reduced motion, only the slot flashes. */
    function land(value: Value, from: DOMRect | undefined, delay: number) {
        const to = button(value.slot)?.querySelector('b')?.getBoundingClientRect(), box = bar?.getBoundingClientRect();
        if (!from || !to || !box || still()) return flash(value.slot);
        ghosts.push({ id: flights++, slot: value.slot, label: value.label, left: from.left - box.left, top: from.top - box.top, from, to, delay });
    }
    function fly(node: HTMLElement, ghost: typeof ghosts[number]) {
        const { from, to, delay } = ghost;
        node.animate([{ transform: 'none', opacity: 1 }, { transform: `translate(${to.left - from.left}px, ${to.top - from.top}px) scale(0.94)`, opacity: 0.35 }],
            { duration: speed.unfold, delay, easing: curve(node, '--travel'), fill: 'backwards' }).onfinish = () => {
            ghosts = ghosts.filter(one => one.id !== ghost.id);
            flash(ghost.slot);
        };
    }
    function flash(slot: string) {
        const node = button(slot);
        if (!node) return;
        const style = getComputedStyle(node), amber = style.getPropertyValue('--amber'), face = style.getPropertyValue('--key');
        node.animate([{ backgroundColor: `color-mix(in srgb, ${amber} 40%, ${face})` }, {}], { duration: speed.unfold, easing: curve(node, '--arrive') });
    }
    $effect(() => () => clearTimeout(timer));
    // The page can turn the slot of the open panel off, and the slots can fold away.
    $effect(() => {
        if (open && !current) open = undefined;
    });

    // In the capture phase, so that Escape closes the panel before the page acts on it: page listeners skip a
    // `defaultPrevented` key. Escape in an open window closes only the window.
    function escape(event: KeyboardEvent) {
        if (event.key !== 'Escape' || !open || event.defaultPrevented || document.querySelector('dialog[open]')) return;
        event.preventDefault();
        close(!!bar?.contains(document.activeElement));
    }
</script>

<!-- A press outside the bar closes the panel and still acts where it lands, such as a pick on the map. -->
<svelte:window onkeydowncapture={escape} onresize={measure} onpointerdown={event => { if (open && !bar?.contains(event.target as Node)) close(false); }}
    onpointerup={settle} onkeyup={settle} />

<div class="search-bar" role="search" aria-label={label} bind:this={bar} bind:clientWidth={barWidth} style:--below="{below}px" style:--beside="{beside}px"
    onfocusin={() => within = true}>
    <div class="strip">
        <Field {...field} bind:text={typed} bind:listing {slots} {land}>
            {#snippet end()}
                {#if undoing && blank}
                    <button type="button" class="undo" in:pop onclick={undo}>Undo</button>
                {:else if !blank}
                    <button type="button" class="clear obc-key obc-quiet obc-square" aria-label="Clear the search" title="Clear the search" in:pop onclick={clear}><Icon name="close" size={16} /></button>
                {/if}
            {/snippet}
        </Field>
        <!-- The list of the field opens with the row, and measured its room under the folded bar. -->
        {#if shown}<div class="slots obc-join" in:reveal out:reveal onintroend={measure}>
            {#each slots as slot (slot.id)}
                <button type="button" class="slot obc-key obc-two-line" data-slot={slot.id} disabled={!!slot.off}
                    aria-expanded={open === slot.id} aria-controls="search-panel" onclick={() => open = open === slot.id ? undefined : slot.id}>
                    <!-- A label that changes, as the one that names an action, rises into its place. -->
                    <small class="label">{#key slot.label}<span in:rise>{slot.label}</span>{/key}</small>
                    <!-- A slot that gets or loses a value shows it; a value that only changes, as under a slider, stays still. -->
                    {#key slot.words.length}<b class:obc-unset={!slot.words.length || !!slot.off} in:rise>{slot.off ?? (text(slot.words) || slot.unset)}</b>{/key}
                </button>
            {/each}
        </div>{/if}
    </div>
    {#if current}
        <div class="search-panel slot-panel obc-float" class:wide={current.wide} id="search-panel" role="group" aria-label={current.label} bind:offsetWidth={panelWidth}
            style:left={barWidth > NARROW_PX ? `${left}px` : undefined} style:--arrow="{arrow}px" in:drop out:drop={{ leave: true }}>
            <div class="scroll">
                {@render panel(current.id)}
                <div class="foot">
                    <button type="button" class="obc-key obc-small obc-quiet" disabled={!current.set} onclick={() => onreset(current.id)}>Reset</button>
                    <button type="button" class="obc-key obc-small" onclick={() => close(true)}>Done</button>
                </div>
            </div>
        </div>
    {/if}
    {#each ghosts as ghost (ghost.id)}
        <span class="ghost" style:left="{ghost.left}px" style:top="{ghost.top}px" use:fly={ghost}>{ghost.label}</span>
    {/each}
</div>

<style>
    /* A query container also contains the layout in some browsers, so the ghosts are placed in the bar, not in the
       window. */
    .search-bar {
        position: relative;
        z-index: 5;
        container-type: inline-size;
    }
    /* A wide bar: the field, and the slots beside it in one outline. */
    .strip {
        display: flex;
    }
    .strip > :global(.field) {
        flex: 1.1 1 0;
        height: 50px;
        border-radius: var(--radius-control) 0 0 var(--radius-control);
    }
    /* The ring of the focus lies over the outline that the field shares with the slots. */
    .strip > :global(.field:focus-within) {
        position: relative;
        z-index: 2;
    }
    .slots {
        display: flex;
        flex: 2.4 1 0;
        min-width: 0;
        margin-left: -1px;
    }
    .slots .slot {
        flex: 1 1 0;
    }
    /* With the container, these outrank the radii and the height of the joined two-line keys. */
    .strip .slots .slot:first-child {
        border-radius: 0;
    }
    .strip .slots .slot:last-child {
        border-radius: 0 var(--radius-control) var(--radius-control) 0;
    }
    .label span {
        display: inline-block;
    }
    .search-bar .clear.obc-key {
        width: 28px;
        height: 28px;
        border-radius: 4px;
        color: var(--ink-soft);
    }
    /* As "Undo" in a notice line. */
    .undo {
        flex: none;
        padding: 4px 2px;
        border: 0;
        background: none;
        color: var(--ink);
        font: 700 14px var(--sans);
        text-decoration: underline;
        text-underline-offset: 3px;
        cursor: pointer;
    }
    .undo:focus-visible {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    /* The panel of a slot, and the list of the field. */
    .search-bar :global(.search-panel) {
        position: absolute;
        top: calc(100% + 8px);
        min-width: 340px;
        max-width: 100%;
    }
    /* The panel of a slot points at its slot. */
    .search-bar .slot-panel {
        top: calc(100% + 9px);
    }
    .slot-panel::after {
        content: "";
        position: absolute;
        top: -7.5px;
        left: calc(var(--arrow) - 6px);
        box-sizing: border-box;
        width: 12px;
        height: 12px;
        border: solid var(--ink);
        border-width: 1.5px 0 0 1.5px;
        background: var(--panel);
        transform: rotate(45deg);
    }
    .scroll {
        max-height: min(640px, max(200px, var(--below)));
        overflow: auto;
        border-radius: inherit;
    }
    .foot {
        position: sticky;
        bottom: 0;
        display: flex;
        justify-content: space-between;
        gap: 8px;
        padding: 8px 10px 10px;
        border-top: 1px solid var(--line);
        background: var(--panel);
    }
    /* The words of a value, as their mark in the field. */
    .ghost {
        position: absolute;
        z-index: 3;
        border-radius: 2px;
        background: var(--tan-1);
        box-shadow: 0 0 0 2px var(--tan-1);
        color: var(--ink);
        font: 15px var(--sans);
        white-space: nowrap;
        pointer-events: none;
    }
    :global(:root[data-theme="dark"]) .ghost {
        background: var(--tan-2);
        box-shadow: 0 0 0 2px var(--tan-2);
    }
    /* A narrow bar: the field, and the slots under it in one outline. */
    @container (max-width: 720px) {
        .strip {
            flex-direction: column;
        }
        .strip > :global(.field) {
            flex: none;
            height: 44px;
            border-radius: var(--radius-control);
        }
        .strip:has(.slots) > :global(.field) {
            border-radius: var(--radius-control) var(--radius-control) 0 0;
        }
        .slots {
            flex: none;
            margin: -1px 0 0;
        }
        /* A value takes a second line before it is cut; the row of the slots grows together. */
        .strip .slots .slot {
            justify-content: flex-start;
            height: auto;
            min-height: 50px;
            padding-block: 8px;
        }
        .slot b {
            display: -webkit-box;
            text-align: start;
            white-space: normal;
            -webkit-box-orient: vertical;
            -webkit-line-clamp: 2;
            line-clamp: 2;
        }
        .strip .slots .slot:first-child {
            border-radius: 0 0 0 var(--radius-control);
        }
        .strip .slots .slot:last-child {
            border-radius: 0 0 var(--radius-control) 0;
        }
        .search-bar :global(.search-panel) {
            right: 0;
            left: 0;
            min-width: 0;
        }
        .search-bar .wide {
            right: auto;
            width: max-content;
            min-width: 100%;
            max-width: max(100%, var(--beside));
        }
    }
</style>
