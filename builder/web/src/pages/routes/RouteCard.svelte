<!-- The card of a route over the map: its picture, its name, its numbers, its profile and its buttons. The link of the
     name covers the card under the buttons. The card has one width and one layout for its width in each place that
     shows it. -->
<script lang="ts">
    import type { Snippet } from 'svelte';
    import type { Summary } from '../../lib/library/records';
    import Icon from '../../lib/ui/Icon.svelte';
    import MiniProfile from './MiniProfile.svelte';

    let { name, href, onopen, icon, meta, numbers = [], figures, profile, state, failure, picture, mark, more, buttons, onclose }: {
        name: string;
        /** With it, the name is the link that covers the card; without it, the name is a plain heading. */
        href?: string;
        /** Runs as the link opens. */
        onopen?: () => void;
        /** The name of an icon of `Icon.svelte`, before the line under the name. */
        icon?: string;
        /** The parts of the line under the name, a part with `onclick` as a quiet button. An empty list writes no line, as
         * does an empty `numbers`. */
        meta: (string | false | { text: string; onclick: () => void })[];
        numbers?: string[];
        /** In place of `numbers`: each figure with its name under it, such as "6.3 km" over "Distance". The unit after the
         * no-break space is small; a climb and a descent have their arrow. */
        figures?: { text: string; label: string; climb?: boolean; descent?: boolean }[];
        profile?: Pick<Summary, 'line' | 'heights'>;
        state?: string;
        failure?: string;
        picture: Snippet;
        /** Before the name, on its first line. A mark that draws nothing takes no room. */
        mark?: Snippet;
        /** A second line over the full width of the card. */
        more?: Snippet;
        /** Keys of the shared parts: the one action amber, the others quiet. */
        buttons?: Snippet;
        /** With it, the card has a button that closes it. */
        onclose?: () => void;
    } = $props();

    const metaParts = $derived(meta.filter((part): part is Exclude<typeof part, false> => !!part));
</script>

<div class="frame">
    <section class="card obc-float" aria-label={name}>
        <div class="picture">{@render picture()}</div>
        <div class="text">
            <h2>{#if mark}<span class="mark">{@render mark()}</span>{/if}{#if href}<a class="open" {href} onclick={onopen}>{name}</a>{:else}{name}{/if}</h2>
            {#if metaParts.length}<p class="meta">{#if icon}<span class="icon"><Icon name={icon} size={15} /></span>{/if}{#each metaParts as part, i (i)}{i ? ' ' : ''}<span>{#if typeof part === 'string'}{part}{:else}<button type="button" class="link" onclick={part.onclick}>{part.text}</button>{/if}{i < metaParts.length - 1 ? ' ·' : ''}</span>{/each}</p>{/if}
            {#if figures?.length}
                <div class="figures obc-figs">
                    {#each figures as figure, i (i)}
                        {@const at = figure.text.lastIndexOf('\u00a0')}
                        <div class="obc-fig"><b>{#if figure.climb}<Icon path="M12 5 20 19H4Z" />{:else if figure.descent}<Icon path="M12 19 20 5H4Z" />{/if}{at < 0 ? figure.text : figure.text.slice(0, at)}{#if at >= 0}<small>{figure.text.slice(at + 1)}</small>{/if}</b><span>{figure.label}</span></div>
                    {/each}
                </div>
            {:else if numbers.length}<p class="numbers">{#each numbers as number, i (i)}<span>{number}</span>{/each}</p>{/if}
            {#if state}<p class="state">{state}</p>{/if}
            {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
        </div>
        {#if profile}<div class="profile"><MiniProfile summary={profile} /></div>{/if}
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
    /* The profile is a strip under the text and the buttons, as high as the room that they leave beside the picture. A
       place limits the height of the card with `--card-height`: the rows of the picture keep their height, and the row
       of `more` after them takes the rest and scrolls. */
    .card {
        position: relative;
        display: grid;
        grid-template-columns: 300px minmax(0, 1fr) auto;
        grid-template-rows: auto minmax(auto, 1fr);
        grid-template-areas: "picture text buttons" "picture profile profile";
        grid-auto-rows: minmax(0, auto);
        max-height: var(--card-height, none);
        align-items: start;
        gap: 10px 20px;
        padding: 10px;
    }
    /* A low limit of the card's height makes the picture lower, so the card holds it: less the padding and the borders,
       and with `more` also its gap and about three lines. */
    .picture {
        position: relative;
        grid-area: picture;
        height: 200px;
        max-height: calc(var(--card-height) - 23px);
        overflow: hidden;
        border-radius: 4px;
    }
    .card:has(.more) .picture {
        max-height: calc(var(--card-height) - 89px);
    }
    .text {
        grid-area: text;
        padding-top: 6px;
    }
    /* A long name has two lines; the page of the route has all of it. */
    h2 {
        display: -webkit-box;
        margin: 0;
        overflow: hidden;
        font: 700 18px/1.25 var(--sans);
        text-wrap: balance;
        -webkit-box-orient: vertical;
        -webkit-line-clamp: 2;
        line-clamp: 2;
    }
    .mark {
        display: inline-block;
        margin-right: 8px;
        vertical-align: -5px;
    }
    .mark:empty {
        display: none;
    }
    p {
        margin: 2px 0 0;
    }
    .meta, .state {
        color: var(--ink-soft);
        font-size: 13px;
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
    /* The figures are plain, in the face of figures. */
    .numbers {
        display: flex;
        flex-wrap: wrap;
        gap: 2px 16px;
        margin-top: 8px;
        font: 700 15px/1.3 var(--mono);
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
    }
    /* The figures wrap on a narrow card. The arrow of a climb or a descent is a filled triangle. */
    .figures {
        flex-wrap: wrap;
        row-gap: 6px;
        margin-top: 10px;
    }
    .figures b :global(svg) {
        fill: currentColor;
        stroke: none;
    }
    .state {
        margin-top: 8px;
    }
    .failure {
        color: var(--coral);
    }
    /* The profile draws to any box, so its content gives the track no size. */
    .profile {
        grid-area: profile;
        align-self: stretch;
        min-height: 40px;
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
        padding: 6px 26px 0 0;
    }
    /* Its own row, also when the card has no profile. */
    .more {
        grid-row: 3;
        grid-column: 1 / -1;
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
    /* The close key of a window. */
    .close {
        position: absolute;
        z-index: 2;
        top: 4px;
        right: 4px;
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
    /* Under this width the card has too little room beside the picture, so the strip goes under the card. */
    @container (max-width: 740px) {
        .card {
            grid-template-columns: clamp(120px, 35%, 240px) minmax(0, 1fr);
            grid-template-rows: auto auto auto;
            grid-template-areas: "picture text" "picture buttons" "profile profile";
            grid-auto-rows: minmax(0, 1fr);
            gap: 10px 16px;
        }
        .picture {
            height: auto;
            aspect-ratio: 3 / 2;
        }
        /* The room of the close button. */
        .text {
            padding: 0 22px 0 0;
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
            height: 56px;
        }
        .more {
            grid-row: 4;
        }
        /* A low window leaves too little room for the strip and three lines of `more` in each place that shows the
           card: the text keeps the room. */
        @media (max-height: 480px) {
            .card:has(.more) .profile {
                display: none;
            }
            /* The text takes the row of the strip, so no empty row and gap stay. */
            .card:has(.more) {
                grid-template-rows: auto auto minmax(0, 1fr);
            }
            .more {
                grid-row: 3;
            }
        }
    }
    /* In a low window the card is tighter, so it keeps lines of `more` on the screen. */
    @media (max-height: 480px) {
        .card:has(.more) {
            row-gap: 6px;
            padding: 6px;
        }
    }
    /* In a low window the figures are one line, as `numbers` are: their names are read, not shown. */
    @media (max-height: 480px) {
        .figures {
            gap: 2px 16px;
            margin-top: 8px;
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
    }
    @container (max-width: 480px) {
        .card {
            grid-template-columns: 120px minmax(0, 1fr);
            grid-template-areas: "picture text" "buttons buttons" "profile profile";
            gap: 12px 16px;
        }
        .picture {
            height: 80px;
            aspect-ratio: auto;
        }
        .buttons {
            align-self: start;
            justify-self: start;
        }
        /* The figures wrap, so no line stands before the first figure of a line. */
        .figures {
            column-gap: 20px;
        }
        .figures > .obc-fig {
            padding: 0;
            border: 0;
        }
        /* In a low window the picture is no higher than the text beside it, and the numbers are closer, so four of
           them are one line. */
        @media (max-height: 480px) {
            .card:has(.more) .picture {
                height: 64px;
            }
            .card:has(.more) .numbers {
                column-gap: 12px;
            }
        }
    }
</style>
