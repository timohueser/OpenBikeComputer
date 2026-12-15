<!-- The card of a route in the sidebar or over the map: its picture, its name, its figures and profile, its buttons and its facts. The link
     of the name covers the card under the buttons. The card has one width and one layout for its width in each place that
     shows it. -->
<script lang="ts">
    import type { Snippet } from 'svelte';
    import type { Summary } from '../../lib/library/records';
    import Icon from '../../lib/ui/Icon.svelte';
    import { split, type Figure } from '../../lib/ui/figure';
    import MiniProfile from './MiniProfile.svelte';

    let { name, href, onopen, icon, meta, figures = [], profile, back, reverse, state, failure, picture, mark, more, buttons, onclose }: {
        name: string;
        /** With it, the name is the link that covers the card; without it, the name is a plain heading. */
        href?: string;
        /** Runs as the link opens. */
        onopen?: () => void;
        /** The name of an icon of `Icon.svelte`, before the line under the name. */
        icon?: string;
        /** The parts of the line under the name, a part with `onclick` as a quiet button. An empty list writes no line. */
        meta: (string | false | { text: string; onclick: () => void })[];
        figures?: Figure[];
        profile?: Pick<Summary, 'line' | 'heights'>;
        back?: boolean;
        reverse?: boolean;
        state?: string;
        failure?: string;
        picture: Snippet;
        /** Before the name, on its first line. A mark that draws nothing takes no room. */
        mark?: Snippet;
        /** The facts under the figures: they scroll when the card is limited. */
        more?: Snippet;
        /** Keys of the shared parts: the one action amber, the others quiet. */
        buttons?: Snippet;
        onclose?: () => void;
    } = $props();

    const inline = $derived(!onclose);
    const metaParts = $derived(meta.filter((part): part is Exclude<typeof part, false> => !!part));
</script>

<div class="frame">
    <section class="card" class:obc-float={!inline} class:inline aria-label={name}>
        <div class="picture">{@render picture()}</div>
        <div class="text">
            <h2>{#if mark}<span class="mark">{@render mark()}</span>{/if}{#if href}<a class="open" {href} onclick={onopen}>{name}</a>{:else}{name}{/if}</h2>
            {#if metaParts.length}<p class="meta">{#if icon}<span class="icon"><Icon name={icon} size={15} /></span>{/if}{#each metaParts as part, i (i)}{i ? ' ' : ''}<span>{#if typeof part === 'string'}{part}{:else}<button type="button" class="link" onclick={part.onclick}>{part.text}</button>{/if}{i < metaParts.length - 1 ? ' ·' : ''}</span>{/each}</p>{/if}
            {#if state}<p class="state">{state}</p>{/if}
            {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
        </div>
        {#if figures.length}
            <div class="figures obc-figs">
                {#each figures as figure, i (i)}
                    {@const [value, unit] = split(figure.text)}
                    <div class="obc-fig"><b>{#if figure.climb}<Icon path="M12 5 20 19H4Z" />{:else if figure.descent}<Icon path="M12 19 20 5H4Z" />{/if}{value}{#if unit}<small>{unit}</small>{/if}</b><span>{figure.label}</span></div>
                {/each}
            </div>
        {/if}
        {#if profile}<div class="profile"><MiniProfile summary={profile} {back} {reverse} /></div>{/if}
        <div class="buttons">{@render buttons?.()}</div>
        {#if more}<div class="more">{@render more()}</div>{/if}
        {#if onclose}<button type="button" class="close" aria-label="Close" onclick={onclose}><Icon name="close" size={18} /></button>{/if}
    </section>
</div>

<style>
    /* The card changes its layout by its own width, so the same width gives the same card on the map and in a window. */
    .frame {
        max-width: 980px;
        margin: 0 auto;
        container-type: inline-size;
        transition: opacity var(--open) var(--arrive), transform var(--open) var(--arrive);
    }
    @starting-style {
        .frame {
            opacity: 0;
            transform: translateY(6px);
        }
    }
    @media (prefers-reduced-motion: reduce) {
        .frame {
            transition-property: opacity;
        }
        @starting-style {
            .frame {
                transform: none;
            }
        }
    }
    /* Beside the picture: the name and the buttons, the figures with the profile in the rest of their row, then `more`.
       A place limits the height of the card with `--card-height`: the last row, which takes the room that the picture
       leaves, gives way first and scrolls. */
    .card {
        position: relative;
        display: grid;
        grid-template-columns: 250px auto minmax(0, 1fr) auto;
        grid-template-rows: auto auto minmax(0, 1fr);
        grid-template-areas: "picture text text buttons" "picture figures profile profile" "picture more more more";
        max-height: var(--card-height, none);
        align-items: start;
        gap: 10px 18px;
        padding: 14px;
    }
    /* A low limit of the card's height makes the picture lower, so the card holds it. */
    .picture {
        position: relative;
        grid-area: picture;
        height: 166px;
        max-height: calc(var(--card-height) - 31px);
        overflow: hidden;
        border-radius: 4px;
    }
    .text {
        grid-area: text;
    }
    /* A long name has two lines; the page of the route has all of it. */
    h2 {
        display: -webkit-box;
        margin: 0;
        overflow: hidden;
        font: 800 20px/1.25 var(--sans);
        text-wrap: balance;
        -webkit-box-orient: vertical;
        -webkit-line-clamp: 2;
        line-clamp: 2;
    }
    .mark {
        display: inline-block;
        margin-right: 8px;
        vertical-align: -4px;
    }
    .mark:empty {
        display: none;
    }
    p {
        margin: 2px 0 0;
    }
    .meta, .state {
        color: var(--ink-soft);
        font-size: 14px;
    }
    /* The line wraps between two parts, and inside a part only when the part is longer than the line. */
    .meta span {
        display: inline-block;
    }
    .link {
        position: relative;
        z-index: 1;
        padding: 0;
        border: 0;
        background: none;
        color: inherit;
        font: inherit;
        text-decoration: underline;
        text-decoration-color: var(--line-strong);
        text-underline-offset: 2px;
    }
    .link:hover {
        color: var(--ink);
    }
    .meta .icon {
        display: inline-flex;
        margin-right: 5px;
        color: var(--ink);
        vertical-align: -3px;
    }
    .state {
        margin-top: 6px;
    }
    .failure {
        color: var(--coral);
    }
    /* The arrow of a climb or a descent is a filled triangle. */
    .figures {
        grid-area: figures;
        align-self: end;
    }
    .figures b :global(svg) {
        fill: currentColor;
        stroke: none;
    }
    /* The profile draws to any box, so its content gives the track no size. */
    .profile {
        grid-area: profile;
        align-self: end;
        height: 46px;
        contain: size;
    }
    .open {
        color: inherit;
        text-decoration: none;
    }
    /* The link of the name covers the whole card, under the buttons. */
    .open::after {
        position: absolute;
        inset: 0;
        border-radius: var(--radius-frame);
        content: '';
    }
    .open:focus-visible {
        outline: none;
    }
    .open:focus-visible::after {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    @media (hover: hover) {
        .open:hover {
            text-decoration: underline;
        }
    }
    .buttons, .more {
        position: relative;
        z-index: 1;
    }
    /* The buttons keep the room of the close button free, also when there are none. */
    .buttons {
        display: flex;
        grid-area: buttons;
        flex-direction: column;
        gap: 6px;
        padding-right: 38px;
    }
    .more {
        grid-area: more;
        align-self: stretch;
        min-height: 0;
        overflow-y: auto;
    }
    /* A text that goes on under the card fades out at its end, until the rider scrolls to its last line. A text that
       fits has no scroll, so the timeline does not run and nothing fades. */
    @supports (animation-timeline: scroll()) {
        .more {
            mask-image: linear-gradient(black calc(100% - var(--more-fade)), transparent);
            animation: more-fade linear both;
            animation-timeline: scroll(self);
        }
    }
    @property --more-fade {
        syntax: '<length>';
        inherits: false;
        initial-value: 0px;
    }
    @keyframes more-fade {
        from, 90% { --more-fade: 18px; }
        to { --more-fade: 0px; }
    }
    /* The close key of a window, at the end of the line of the name. */
    .close {
        position: absolute;
        z-index: 2;
        top: 14px;
        right: 14px;
        display: grid;
        place-items: center;
        width: 28px;
        height: 28px;
        padding: 0;
        border: 0;
        border-radius: 4px;
        background: none;
        color: var(--ink-soft);
        transition: background-color var(--tint) var(--arrive);
    }
    .close:hover {
        background: var(--tan-1);
        color: var(--ink);
    }
    /* A finger needs a larger area than the cross. */
    @media (pointer: coarse) {
        .close::before {
            position: absolute;
            inset: -8px;
            content: '';
        }
    }
    /* Under this width the figures have no room beside a profile, so the profile is a strip under the card, and the
       figures are one line under the name, as in a row of a list: their names are read, not shown. */
    @container (max-width: 740px) {
        .card {
            grid-template-columns: clamp(120px, 35%, 240px) minmax(0, 1fr);
            grid-template-rows: auto auto auto auto;
            grid-template-areas: "picture text" "picture figures" "picture buttons" "profile profile";
            grid-auto-rows: minmax(0, 1fr);
            gap: 10px 16px;
            padding: 10px;
        }
        .picture {
            height: auto;
            max-height: calc(var(--card-height) - 23px);
            aspect-ratio: 3 / 2;
        }
        /* The room of the close button, beside the first line. */
        h2 {
            padding-right: 22px;
        }
        .figures {
            flex-wrap: wrap;
            align-self: start;
            gap: 2px 16px;
        }
        .figures > .obc-fig {
            padding: 0;
            border: 0;
        }
        .figures b {
            font-size: 15px;
            line-height: 1.3;
        }
        .figures .obc-fig > span {
            position: absolute;
            width: 1px;
            height: 1px;
            overflow: hidden;
            clip-path: inset(50%);
            white-space: nowrap;
        }
        .buttons {
            flex-direction: row;
            flex-wrap: wrap;
            align-self: end;
            padding: 0;
        }
        .buttons:empty {
            display: none;
        }
        .profile {
            align-self: stretch;
            height: 56px;
        }
        .more {
            grid-area: auto;
            grid-row: 5;
            grid-column: 1 / -1;
        }
        .close {
            top: 4px;
            right: 4px;
        }
        /* A low window leaves too little room for the strip and three lines of `more` in each place that shows the
           card: the text keeps the room. */
        @media (max-height: 480px) {
            .card:has(.more) .profile {
                display: none;
            }
            /* The card is tighter, and the text takes the row of the strip, so no empty row and gap stay. */
            .card:has(.more) {
                grid-template-rows: auto auto auto;
                grid-template-areas: "picture text" "picture figures" "picture buttons";
                row-gap: 6px;
                padding: 6px;
            }
            .more {
                grid-row: 4;
            }
        }
    }
    @container (max-width: 480px) {
        .card {
            grid-template-columns: 120px minmax(0, 1fr);
            grid-template-areas: "picture text" "picture figures" "buttons buttons" "profile profile";
            gap: 12px 16px;
        }
        .picture {
            height: 80px;
            aspect-ratio: auto;
        }
        h2 {
            font-size: 18px;
        }
        .meta, .state {
            font-size: 13px;
        }
        .figures {
            column-gap: 12px;
        }
        .buttons {
            align-self: start;
            justify-self: start;
        }
        /* In a low window the picture is no higher than the text beside it and keeps its shape, and the figures share
           one line with a small key. */
        @media (max-height: 480px) {
            .card:has(.more) {
                grid-template-columns: 96px minmax(0, 1fr) auto;
                grid-template-rows: auto auto;
                grid-template-areas: "picture text text" "figures figures buttons";
            }
            .card:has(.more) .picture {
                height: 64px;
            }
            .card:has(.more) .figures {
                flex-wrap: nowrap;
                align-self: center;
                column-gap: 8px;
            }
            /* The key is small, as `obc-small`: a class cannot follow the width of the card. */
            .card:has(.more) .buttons :global(.obc-key) {
                height: 32px;
                padding: 0 11px;
                font-size: 14px;
            }
            /* The line under the name is one line, so the facts keep their room. */
            .card:has(.more) .meta {
                overflow: hidden;
                text-overflow: ellipsis;
                white-space: nowrap;
            }
            .more {
                grid-row: 3;
            }
        }
    }
    .card.inline {
        padding: 16px 2px;
        row-gap: 16px;
    }
    .inline h2 {
        display: block;
        overflow-wrap: anywhere;
        padding: 0;
    }
    .inline .profile {
        height: 88px;
    }
    .inline .more {
        overflow: visible;
        border-top: 1px solid var(--line);
        padding-top: 16px;
    }
    .inline .open::after {
        display: none;
    }
    .inline .open:focus-visible {
        outline: 2px solid var(--ink);
    }
</style>
