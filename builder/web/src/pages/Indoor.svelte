<!-- A ride on the trainer: the page of a ride, from the library of those rides. -->
<script lang="ts">
    import { indoor } from '../lib/trailview/ride/indoor';
    import Ride from './Ride.svelte';

    let { active }: { active: boolean } = $props();
</script>

<Ride library={indoor} {active} indoors />
