<script lang="ts" module>
    export interface Choice {
        title: string;
        text: string;
        action: string;
        apply(): void;
    }
</script>

<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';

    let { container, covered, x, y, choice, route, close }: {
        container: HTMLElement;
        covered: number;
        x: number;
        y: number;
        choice: Choice;
        route?: { title: string; open(): void };
        close: () => void;
    } = $props();

    let panel: HTMLDialogElement;
    let height = $state(0);
    const space = $derived(container.clientHeight - covered);
    const top = $derived(y >= height + 24 ? y - height - 16 : Math.max(8, Math.min(y + 16, space - height - 8)));

    function focusClose(button: HTMLButtonElement) {
        button.focus({ preventScroll: true });
    }

    function dismiss() {
        container.querySelector('canvas')?.focus({ preventScroll: true });
        close();
    }
</script>

<svelte:window onkeydown={event => {
    if (event.key === 'Escape' && !event.defaultPrevented) {
        event.preventDefault();
        dismiss();
    }
}} onpointerdown={event => {
    const target = event.target as Node;
    if (!panel.contains(target) && !container.contains(target)) close();
}} />

<dialog open bind:this={panel} bind:offsetHeight={height} class="obc-float" aria-label={choice.title}
    style:left="clamp(8px, {x - 130}px, 100% - 268px)" style:top="{top}px" style:max-height="{space - 16}px">
    <header>
        <strong>{choice.title}</strong>
        <button type="button" class="obc-key obc-quiet obc-small obc-square" aria-label="Close place" onclick={dismiss}
            use:focusClose><Icon name="close" size={16}/></button>
    </header>
    {#if route}
        <button type="button" class="obc-key obc-small route" onclick={() => { route.open(); dismiss(); }}>
            <Icon name="route" size={16}/><span>View {route.title}</span>
        </button>
    {/if}
    {#if choice.text}<p>{choice.text}</p>{/if}
    <button type="button" class="obc-key obc-small" class:obc-quiet={!!route} onclick={() => { choice.apply(); dismiss(); }}>{choice.action}</button>
</dialog>

<style>
    dialog {
        position: absolute;
        z-index: 3;
        margin: 0;
        padding: 10px 12px 12px;
        width: min(260px, 100% - 16px);
        overflow: auto;
        font: 14px/1.35 var(--sans);
        color: var(--ink);
    }
    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        overflow-wrap: anywhere;
    }
    p {
        margin: 8px 0 2px;
        color: var(--ink-soft);
    }
    dialog > button {
        width: 100%;
        min-height: 36px;
        margin-top: 6px;
    }
    @media (pointer: coarse) {
        dialog > button, header button {
            min-height: 44px;
        }
        header button {
            min-width: 44px;
        }
    }
    .route span {
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }
</style>
