<script lang="ts" generics="T">
    import { command, runCli, type CliError } from "../../lib/data/cli";
    import Failure from "./Failure.svelte";

    // The page can do only what the CLI can: a button runs exactly the command it shows.
    let {
        args,
        label,
        ondone,
        disabled = false,
        primary = false,
        folded = false,
        onerror,
    }: {
        args: readonly string[];
        label: string;
        ondone: (output: T) => void;
        disabled?: boolean;
        primary?: boolean;
        /** The command shows under "Command" instead of beside the button. */
        folded?: boolean;
        onerror?: (error: CliError) => void;
    } = $props();

    let running = $state(false);
    let error = $state<CliError | null>(null);

    async function run() {
        running = true;
        error = null;
        const result = await runCli<T>(args);
        running = false;
        if (result.ok) ondone(result.output);
        else {
            error = result.error;
            onerror?.(error);
        }
    }
</script>

<div class="action">
    <button type="button" class:primary disabled={running || disabled} aria-busy={running} onclick={run}>{label}</button>
    {#if folded}
        <details class="terminal"><summary>Command</summary><code>{command(args)}</code></details>
    {:else}
        <code>{command(args)}</code>
    {/if}
    {#if error}<Failure {error} />{/if}
</div>

<style>
    .action {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 12px;
        min-width: 0;
    }
    code {
        min-width: 0;
        padding: 8px 10px;
        background: var(--panel);
        border: 1px solid var(--line-strong);
        border-radius: 6px;
    }
    .terminal summary {
        color: var(--ink-soft);
        font-size: 13px;
        cursor: pointer;
    }
    .terminal code {
        display: block;
        margin-top: 8px;
    }
    .action > :global(.failure) {
        flex-basis: 100%;
    }
</style>
