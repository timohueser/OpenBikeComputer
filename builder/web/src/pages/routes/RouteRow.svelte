<!-- A row of a list of routes: a picture, the name, the figures, a line of tags, the activity and the date, and a badge.
     The row shows its picture only while it is near the view, so a long list draws few pictures. -->
<script module lang="ts">
    const rows = new WeakMap<Element, (near: boolean) => void>();
    let observer: IntersectionObserver | undefined;
</script>

<script lang="ts">
    import type { Snippet } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';

    let { name, icon, activity, current, line, onclick, fresh = false, figures, tags = [], date, lead = '', parts, tail, badge, room, picture, children }: {
        name: string;
        /** The name of an icon of `Icon.svelte`: the activity. */
        icon?: string;
        /** The name of the activity, after its icon. */
        activity?: string;
        current: boolean;
        /** The id of the lead line of the row on the map: the row and its lines light together. */
        line?: string;
        onclick: () => void;
        /** The row has the tag "New". */
        fresh?: boolean;
        /** The figures, such as "57.3 km": in figures, with the unit after the space small. A climb and a descent have
         * their icons. */
        figures?: { text: string; climb?: boolean; descent?: boolean }[];
        /** The tags of the line under the figures, such as "2 days". */
        tags?: string[];
        /** At the end of the line under the figures. */
        date?: string;
        /** A line of text in place of the figures: `lead` (such as a date), each part in its own span, so the line wraps
         * between two parts and never inside one, then `tail` as plain text. */
        lead?: string;
        parts?: (string | false)[];
        tail?: string;
        badge?: { text: string; kind: string };
        /** The text of a button that lies on the top right of the row. The line of the name keeps its room with the same
         * text, hidden, so the name does not run under it. */
        room?: string;
        /** A cover, whose root has the class `cover`. */
        picture: Snippet;
        /** Lines under the numbers, of phrasing content: the row is a button. */
        children?: Snippet;
    } = $props();

    let near = $state(false);
    function watch(node: Element) {
        observer ??= new IntersectionObserver(entries => {
            for (const { target, isIntersecting } of entries) rows.get(target)?.(isIntersecting);
        }, { rootMargin: '200px' });
        rows.set(node, value => near = value);
        observer.observe(node);
        return { destroy: () => observer!.unobserve(node) };
    }

    /** "57.3 km" as the figure and its unit. */
    const split = (text: string) => {
        const at = text.lastIndexOf('\u00a0');
        return at < 0 ? [text, ''] : [text.slice(0, at), text.slice(at + 1)];
    };
    const meta = $derived(tags.length || activity || date || badge);
</script>

<button type="button" class="row" aria-current={current} data-line={line} {onclick} use:watch>
    <span class="thumb">{#if near}{@render picture()}{/if}</span>
    <span class="text">
        <strong><span class="name">{name}</span>{#if fresh}<span class="obc-tag obc-amber">New</span>{/if}{#if room}<span class="room" aria-hidden="true">{room}</span>{/if}</strong>
        {#if figures}
            <span class="figures">
                {#each figures as figure, i (i)}
                    {@const [value, unit] = split(figure.text)}
                    {i ? ' ' : ''}<span>{#if figure.climb}<Icon name="ascent" size={12} />{:else if figure.descent}<Icon name="descent" size={12} />{/if}{value}<small>{unit}</small>{#if figure.climb || figure.descent}<span class="hidden">{figure.climb ? ' up' : ' down'}</span>{/if}</span>
                {/each}
            </span>
        {/if}
        {#if parts}
            <span class="parts">{lead}{#each parts.filter(Boolean) as part, i (i)}{i || lead ? ' · ' : ''}<span>{part}</span>{/each}{#if tail}{' · '}{tail}{/if}</span>
        {/if}{#if children}{@render children()}{/if}
        {#if meta}
            <span class="meta">
                {#each tags as tag (tag)}<span class="obc-tag">{tag}</span>{/each}
                {#if activity}<span class="activity">{#if icon}<Icon name={icon} size={15} />{/if}{activity}</span>{/if}
                {#if badge}<span class="badge {badge.kind}">{badge.text}</span>{/if}
                {#if date}<span class="date">{date}</span>{/if}
            </span>
        {/if}
    </span>
</button>

<style>
    /* One row under the other, with a line between two rows. */
    .row {
        display: grid;
        grid-template-columns: var(--row-picture-width) minmax(0, 1fr);
        align-items: start;
        gap: 12px;
        width: 100%;
        padding: 10px;
        border: 0;
        border-top: 1px solid var(--line);
        background: none;
        color: var(--ink);
        text-align: left;
    }
    :global(li:first-child) > .row {
        border-top: 0;
    }
    /* Inside the row: the scroll box of a list cuts a ring around it. */
    .row:focus-visible {
        outline-offset: -2px;
    }
    /* `data-hover`: the pointer is on a line of the row on the map, or a key focused the row. The frame sets it. A press
       answers at once: a tap has no hover. */
    .row:hover, .row:global([data-hover]), .row[aria-current="true"], .row:active {
        background: var(--tan-1);
    }
    .thumb {
        height: var(--row-picture-height);
        overflow: hidden;
        border-radius: 4px;
        background: var(--tan-1);
    }
    .thumb :global(.cover) {
        background: none;
    }
    .text {
        display: flex;
        flex-direction: column;
        gap: 3px;
        min-width: 0;
    }
    /* A long name has two lines. */
    strong {
        display: flex;
        align-items: flex-start;
        gap: 8px;
        font-size: 16px;
        font-weight: 700;
    }
    .name {
        display: -webkit-box;
        overflow: hidden;
        -webkit-box-orient: vertical;
        -webkit-line-clamp: 2;
        line-clamp: 2;
    }
    strong .obc-tag {
        flex: none;
        margin-top: 2px;
    }
    /* The figures are one line where they fit and wrap where they do not: none is cut. */
    .figures {
        display: flex;
        flex-wrap: wrap;
        gap: 2px 12px;
        font: 700 14px/1.45 var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .figures > span {
        display: inline-flex;
        align-items: baseline;
        white-space: nowrap;
    }
    .figures small {
        margin-left: 2px;
        font-size: 11px;
    }
    .figures :global(svg) {
        align-self: center;
        margin-right: 2px;
    }
    .hidden {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
        white-space: nowrap;
    }
    .meta, .parts, .room {
        color: var(--ink-soft);
        font-size: 13px;
    }
    .meta {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px 6px;
        margin-top: 3px;
    }
    .activity {
        display: inline-flex;
        align-items: center;
        gap: 5px;
    }
    .date {
        margin-left: auto;
    }
    .badge, .parts span, .room, .date {
        white-space: nowrap;
    }
    /* The one state that waits for the rider to connect the device has a dot. */
    .badge.waiting::before {
        display: inline-block;
        width: 6px;
        height: 6px;
        margin-right: 5px;
        border-radius: 50%;
        background: var(--amber);
        vertical-align: 1px;
        content: '';
    }
    /* The padding and the place of the button that lies on the row. */
    .room {
        flex: none;
        margin-left: auto;
        padding: 2px 4px;
        font-weight: 400;
        line-height: 1.45;
        visibility: hidden;
    }
    @media (max-width: 760px) {
        .row {
            gap: 10px;
        }
    }
</style>
