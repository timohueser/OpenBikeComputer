<script lang="ts">
    const id = $props.id();
</script>

<!-- Each ridge repeats after two dial widths. The signpost stays in the foreground. -->
<div class="scene">
    <svg viewBox="0 0 132 132">
        <circle cx="87" cy="40" r="13" fill="var(--amber)" />
    </svg>
    <div class="far">
        <svg viewBox="0 0 528 132">
            <path id="{id}-far" d="M0 78L23 56 32 59 51 35 71 59 80 54 94 67 113 48 132 65 159 32 174 53 187 49 213 73 233 51 264 78V132H0Z" />
            <use href="#{id}-far" x="264" />
        </svg>
    </div>
    <div class="near">
        <svg viewBox="0 0 528 132">
            <path id="{id}-near" d="M0 75L18 71 39 80 51 76 63 81 94 63 109 68 123 61 141 66 166 81 194 74 221 82 245 68 264 75V132H0Z" />
            <use href="#{id}-near" x="264" />
        </svg>
    </div>
    <svg viewBox="0 0 132 132">
        <path class="hill" d="M0 92L19 87 49 91 73 99 111 88 132 78V132H0Z" />
        <path fill="var(--ink-faint)" d="M40 48h6v43h-6Z" />
        <path fill="var(--amber)" d="M24 56l7-5 27 2-1 11-27-2ZM28 71l27-2 7 5-7 6-26 2Z" />
        <path class="trail" d="M0 104L24 89 45 88 92 107 132 104V132H0Z" />
    </svg>
</div>

<style>
    .scene {
        position: absolute;
        inset: 0;
        background: var(--parchment);
        clip-path: circle(56px);
    }
    svg, .far, .near { position: absolute; inset: 0; }
    /* Move whole HTML layers so the compositor can scroll during shader compilation. */
    .far, .near { width: 400%; }
    .far { fill: var(--tan-2); animation: pass 12s linear infinite; }
    .near { fill: var(--line-strong); animation: pass 6s linear infinite; }
    .hill { fill: var(--ink-faint); }
    .trail { fill: var(--ink-soft); }
    :global([data-theme=dark]) .scene { background: var(--line-strong); }
    :global([data-theme=dark]) .far { fill: var(--tan-1); }
    :global([data-theme=dark]) .near { fill: var(--key); }
    :global([data-theme=dark]) .hill { fill: var(--parchment-2); }
    :global([data-theme=dark]) .trail { fill: var(--parchment); }
    @keyframes pass {
        to { transform: translate3d(-50%, 0, 0); }
    }
    @media (prefers-reduced-motion: reduce) {
        .far, .near { animation: none; }
    }
</style>
