<script module lang="ts">
    /** How long a key answers. */
    const ANSWER_MS = 1500;

    /** The answer of a key: `on` from `start` for ANSWER_MS, or until `stop`, such as when the reason of the answer goes.
     * Made while a component starts, it stops when the component goes. */
    export class Answer {
        on = $state(false);
        #timer: ReturnType<typeof setTimeout> | undefined;
        constructor() {
            $effect(() => () => this.stop());
        }
        start() {
            clearTimeout(this.#timer);
            this.on = true;
            this.#timer = setTimeout(() => { this.on = false; }, ANSWER_MS);
        }
        stop() {
            clearTimeout(this.#timer);
            this.on = false;
        }
    }
</script>

<script lang="ts">
    import type { HTMLButtonAttributes } from 'svelte/elements';
    import Icon from './Icon.svelte';

    /** A key that answers in itself: it shows `word`, or while `answering` is on a check and `answer`. Both words hold
     * one place, so the key keeps its width when the word swaps, and its name is the word that shows. A hidden status
     * beside it says the answer once. With `lasting`, the key shows the answer without saying it, as a state, such as
     * a stored route with nothing to save. */
    let { word, answer, answering, lasting = false, class: classes, ...rest }:
        { word: string; answer: string; answering: Answer; lasting?: boolean } & HTMLButtonAttributes = $props();
    const shown = $derived(answering.on || lasting);
</script>

<button type="button" {...rest} class={['answer', classes]}>
    <span aria-hidden={shown}>{word}</span><span aria-hidden={!shown}><Icon name="check" size={16} />{answer}</span>
</button>
<span class="status" role="status">{answering.on ? answer : ''}</span>

<style>
    /* Doubled, to outrank the display of the key. */
    .answer.answer {
        display: inline-grid;
    }
    .answer span {
        display: inline-flex;
        grid-area: 1 / 1;
        align-items: center;
        justify-content: center;
        gap: 6px;
        transition: opacity var(--tint) var(--arrive);
    }
    [aria-hidden="true"] {
        opacity: 0;
    }
    .status {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
        white-space: nowrap;
    }
</style>
