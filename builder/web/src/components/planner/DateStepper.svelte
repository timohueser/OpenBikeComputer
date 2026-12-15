<script module lang="ts">
    import { addDays, addMonths } from '../../lib/planner/layers/data-layer';

    /** Arrow keys step a day, with Shift a week; Page Up and Page Down a month; Home and End go to the ends of the year. */
    export function dayKey(event: KeyboardEvent, date: string, onDate: (date: string) => void): void {
        const year = date.slice(0, 4);
        if (event.key === 'Home' || event.key === 'End') onDate(`${year}-${event.key === 'Home' ? '01-01' : '12-31'}`);
        else if (event.key === 'PageUp' || event.key === 'PageDown') onDate(addMonths(date, event.key === 'PageUp' ? 1 : -1));
        else {
            const days = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[event.key];
            if (!days) return;
            onDate(addDays(date, event.shiftKey ? days * 7 : days));
        }
        event.preventDefault();
    }
</script>

<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import DateCalendar from './DateCalendar.svelte';

    /** The previous day, the date that opens the calendar, and the next day. `label` names the date button for a screen reader. */
    let { date, text, label, onDate, below = false, months = false }: { date: string; text: string; label: string; onDate: (date: string) => void; below?: boolean; months?: boolean } = $props();

    let open = $state(false);
    let picker: HTMLElement;
    let toggle: HTMLButtonElement;
    // The calendar closes at each new date, so it never shows a stale month.
    $effect(() => {
        void date;
        open = false;
    });
    function close() {
        open = false;
        toggle.focus();
    }
</script>

<svelte:window onpointerdown={(event) => { if (open && !picker.contains(event.target as Node)) open = false; }} />

<div class="stepper obc-join" bind:this={picker}>
    {#if months}
        <button type="button" class="obc-key obc-small obc-square" aria-label="Previous month" title="Previous month"
            onclick={() => onDate(addMonths(date, -1))}><Icon path="m12 6-6 6 6 6m6-12-6 6 6 6" /></button>
    {/if}
    <button type="button" class="obc-key obc-small obc-square" title="Previous day" aria-label="Previous day" onclick={() => onDate(addDays(date, -1))}><Icon path="m15 5-7 7 7 7" /></button>
    <button type="button" class="date obc-key obc-small" bind:this={toggle} aria-haspopup="dialog" aria-expanded={open} aria-label={label}
        title="Choose a day. Arrow keys change the day, Shift the week" onclick={() => open = !open} onkeydown={(event) => dayKey(event, date, onDate)}>{text}<Icon name="calendar" size={14} /></button>
    <button type="button" class="obc-key obc-small obc-square" title="Next day" aria-label="Next day" onclick={() => onDate(addDays(date, 1))}><Icon name="chevron" /></button>
    {#if months}
        <button type="button" class="obc-key obc-small obc-square" aria-label="Next month" title="Next month"
            onclick={() => onDate(addMonths(date, 1))}><Icon path="m6 6 6 6-6 6m6-12 6 6-6 6" /></button>
    {/if}
    {#if open}
        <div class="popover" class:below><DateCalendar {date} onPick={(day) => { onDate(day); close(); }} onClose={close} /></div>
    {/if}
</div>

<style>
    .stepper { position: relative; flex: none; }
    .date { flex: 1; min-width: 84px; padding: 0 8px; gap: 6px; font-variant-numeric: tabular-nums; }
    .date :global(svg) { color: var(--ink-soft); }
    .popover { position: absolute; left: 0; bottom: calc(100% + 12px); z-index: 1; }
    .popover.below { top: calc(100% + 8px); bottom: auto; }
</style>
