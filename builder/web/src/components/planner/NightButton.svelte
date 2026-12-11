<!-- Opens a night to choose where it is: "Choose" on a suggested night, a quiet "Change" on a night that the rider set. -->
<script lang="ts">
    let { night, set, onclick }: { night: number; set: boolean; onclick: () => void } = $props();
</script>

<button type="button" class={['obc-key', 'obc-small', { 'obc-quiet': set }]} data-night={night} aria-label={`${set ? 'Change' : 'Choose'} night ${night}`} {onclick}>{set ? 'Change' : 'Choose'}</button>

<style>
    button { flex: none; }
</style>
