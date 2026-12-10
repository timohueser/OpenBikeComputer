<script module lang="ts">
    /** How long a key answers. */
    const ANSWER_MS = 1500;

    /** The answer of a key: `on` from `start` for ANSWER_MS, or until `stop`, such as when the reason of the answer goes. */
    export class Answer {
        on = $state(false);
        #timer: ReturnType<typeof setTimeout> | undefined;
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

    /** A key that answers in itself: it shows `word`, or with `answered` a check and `answer`. Both words hold one place,
     * so the key keeps its width when the word swaps, and its name is the word that shows. */
    let { word, answer, answered, class: classes, ...rest }: { word: string; answer: string; answered: boolean } & HTMLButtonAttributes = $props();
</script>

<button type="button" {...rest} class={['answer', classes]}>
    <span aria-hidden={answered}>{word}</span><span aria-hidden={!answered}><Icon name="check" size={16} />{answer}</span>
</button>

<style>
    /* Doubled, to outrank the display of the key. */
    .answer.answer {
        display: inline-grid;
    }
    span {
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
</style>
