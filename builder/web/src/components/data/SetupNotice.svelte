<script lang="ts">
    import { command } from "../../lib/data/cli";
    import type { Setup } from "../../lib/data/shapes";
    import Icon from "../../lib/ui/Icon.svelte";

    // What this computer lacks, each with the command that fixes it in a terminal: every missing tool
    // of a main job of `obc data setup`, and every missing access key of the sources of the area.
    let {
        setup,
        keys,
        check,
    }: {
        setup: Setup | null;
        /** Each source whose key is missing, and what of the area waits for it. */
        keys: { source: string; waits: string; prepared: boolean }[];
        check: () => void;
    } = $props();

    const items = $derived([
        ...(setup?.tools ?? []).filter((tool) => tool.state === "missing").map((tool) => {
            // A tool that is too old has its version and what it needs before the command.
            const [, found, needs, install] = /^(.*); (needs .* or newer): (.*)$/.exec(tool.detail) ?? [];
            const why = `needed for ${tool.needed_for}${found ? `; this computer has ${found}, it ${needs}` : ""}.`;
            return { what: tool.name, why, fix: install ?? tool.detail };
        }),
        ...keys.map((key) => ({
            what: `The access key of ${key.source}`,
            why: `${key.waits} cannot be ${key.prepared ? "prepared" : "fetched"} without it.`,
            fix: command(["source", "credential", key.source]),
        })),
    ]);
    const COUNT = ["", "One thing is", "Two things are", "Three things are", "Four things are", "Five things are"];

    let copied = $state<string | null>(null);
    async function copy(text: string) {
        await navigator.clipboard?.writeText(text);
        copied = text;
    }
</script>

{#if items.length}
    <section class="card warn notice" aria-label="Missing on this computer">
        <div class="head">
            <Icon name="warning" size={18} />
            <h2>{COUNT[items.length] ?? `${items.length} things are`} missing on this computer</h2>
            <button type="button" onclick={check}>Check again</button>
        </div>
        <ul>
            {#each items as item (item.fix)}
                <li>
                    <span><b>{item.what}</b><span class="soft">: {item.why}</span></span>
                    <code>{item.fix}</code>
                    <button type="button" aria-label="Copy the command" onclick={() => copy(item.fix)}>{copied === item.fix ? "Copied" : "Copy"}</button>
                </li>
            {/each}
        </ul>
    </section>
{/if}

<style>
    .notice {
        padding: 14px 18px;
    }
    .head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 10px;
    }
    .head :global(svg) {
        color: var(--stale);
    }
    .head h2 {
        flex: 1 1 14rem;
    }
    ul {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto auto;
        align-items: center;
        gap: 6px 14px;
        margin: 4px 0 0;
        padding: 0;
        list-style: none;
    }
    li {
        display: contents;
    }
    code {
        padding: 5px 10px;
        background: var(--panel);
        border: 1px solid var(--line);
        border-radius: 6px;
    }
    @media (max-width: 760px) {
        ul {
            grid-template-columns: minmax(0, 1fr) auto;
        }
        li > span {
            grid-column: 1 / -1;
        }
    }
</style>
