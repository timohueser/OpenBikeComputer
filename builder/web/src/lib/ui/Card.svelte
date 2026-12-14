<script lang="ts">
    import type { Snippet } from 'svelte';

    let { children }: { children: Snippet } = $props();
</script>

<section class="obc-frame">
    {@render children()}
</section>

<style>
    section {
        padding: 16px;
    }
</style>
