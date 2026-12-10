<script lang="ts">
    import { onMount, type Snippet } from 'svelte';
    import Icon from './Icon.svelte';
    import { speed } from './motion';

    /**
     * `children` gets `close`, which closes the dialog as Esc and the close button do: the focus goes back.
     * A `large` window is a page over the page: a click on the dimmed page closes it, and on a phone it fills the screen.
     * A `wide` window is a large window for a content that needs the width, such as a line over a distance.
     * `beside` stands after the title, such as the way back from a closer view of the content.
     * `onClose` also runs, in a microtask, when the window goes while it is open, for example at Back. So it must do
     * nothing when the owner already closed the window.
     */
    let { title, large = false, wide = false, onClose, children, beside }: {
        title: string; large?: boolean; wide?: boolean; onClose: () => void; children: Snippet<[() => void]>; beside?: Snippet;
    } = $props();
    const page = $derived(large || wide);
    let dialog: HTMLDialogElement;
    const heading = $props.id();
    onMount(() => {
        const before = document.activeElement;
        dialog.showModal();
        // A window that goes while open, for example at Back, gets no `close`, so it tells its owner and gives the focus back.
        // It tells the owner in a microtask: Svelte gives a teardown the values from before the change, so a direct call
        // would see the window still open. It does not call `dialog.close()`: the `close` event of that call comes a
        // frame later, when the owner can have opened the window again.
        return () => {
            if (!dialog.open) return;
            queueMicrotask(onClose);
            if (before instanceof HTMLElement) before.focus();
        };
    });
    const close = () => dialog.close();
    // A click on the backdrop has the dialog as its target, as a click on its padding does. A press in the window
    // that ends on the backdrop, as a text selection does, is no click on the backdrop.
    const outside = (event: MouseEvent) => {
        if (event.target !== dialog) return false;
        const box = dialog.getBoundingClientRect();
        return event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom;
    };
    let pressedOutside = false;
    // The owner removes the window at `close`. A window that the rider closed stays while its leave plays; one that goes
    // while open, as at Back, goes at once.
    const leave = (node: HTMLDialogElement) => ({ duration: node.open ? 0 : speed.openOut });
</script>

<!-- Esc closes a modal dialog by itself, and each way in which the rider closes the window ends in `onclose`. -->
<dialog bind:this={dialog} class="obc-float" class:large={page} class:wide aria-labelledby={heading} onclose={onClose} out:leave onpointerdown={page ? event => pressedOutside = outside(event) : undefined}
    onclick={page ? event => { if (pressedOutside && outside(event)) close(); } : undefined}>
    <header>
        <h2 id={heading}>{title}</h2>
        {@render beside?.()}
        <button type="button" class="close" aria-label="Close" onclick={close}><Icon name="close" /></button>
    </header>
    <div class="body">{@render children(close)}</div>
</dialog>

<style>
    dialog {
        width: min(560px, calc(100vw - 32px));
        max-height: calc(100dvh - 64px);
        padding: 0;
        font-family: var(--sans);
    }
    /* The window rises from the centre, because it belongs to the page, while the page behind it dims. Both leave
       in `open-out`; `display` and `overlay` keep a closing window in the top layer until then. */
    dialog, dialog::backdrop {
        opacity: 0;
        transition: opacity var(--open-out) var(--arrive), display var(--open-out) allow-discrete, overlay var(--open-out) allow-discrete;
    }
    dialog[open] {
        opacity: 1;
        transition: opacity var(--rise) var(--arrive), transform var(--rise) var(--arrive);
    }
    dialog[open]::backdrop {
        opacity: 1;
        transition: opacity var(--open) var(--arrive);
    }
    @starting-style {
        dialog[open] {
            opacity: 0;
            transform: translateY(8px);
        }
        dialog[open]::backdrop {
            opacity: 0;
        }
    }
    @media (prefers-reduced-motion: reduce) {
        dialog[open], dialog[open]::backdrop {
            transition: opacity var(--tint) var(--arrive);
        }
    }
    .large {
        overscroll-behavior: contain;
        width: min(640px, calc(100vw - 48px));
        max-height: calc(100dvh - 48px);
    }
    .wide {
        width: min(1000px, calc(100vw - 48px));
    }
    @media (max-width: 760px) {
        .large {
            width: 100vw;
            max-width: none;
            height: 100dvh;
            max-height: none;
            margin: 0;
            border: 0;
            border-radius: 0;
        }
    }
    dialog::backdrop {
        background: var(--dim);
    }
    /* The text starts under the title, and the row of keys ends the window, on the right: the same in each window. */
    .body {
        padding: 16px;
    }
    .body > :global(p) { margin: 0; }
    dialog :global(.window-buttons) {
        display: flex;
        justify-content: flex-end;
        gap: 8px;
        margin-top: 16px;
    }
    /* The header stays at the top while the window scrolls. */
    header {
        position: sticky;
        top: 0;
        z-index: 1;
        display: flex;
        align-items: center;
        gap: 12px;
        height: 48px;
        padding: 0 8px 0 16px;
        border-bottom: 1px solid var(--line);
        background: var(--panel);
    }
    h2 {
        margin: 0;
        font: 700 17px/1.3 var(--sans);
    }
    .close {
        display: grid;
        place-items: center;
        width: 28px;
        height: 28px;
        margin-left: auto;
        padding: 0;
        border: 0;
        border-radius: 4px;
        background: none;
        color: var(--ink-soft);
        transition: background-color var(--tint) var(--arrive);
    }
    .close:hover { background: var(--tan-1); color: var(--ink); }
</style>
