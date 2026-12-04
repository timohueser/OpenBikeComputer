<script lang="ts">
    let { text }: { text: string } = $props();
</script>

{#each text.split(/(https:\/\/[^\s<>"();]*[^\s<>"();.,])/g) as part, i (i)}{#if i % 2}<a href={part} target="_blank" rel="noreferrer">{part}</a>{:else}{part}{/if}{/each}

<style>
    a { color: inherit; }
</style>
