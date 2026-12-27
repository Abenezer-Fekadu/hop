<script lang="ts">
  import { flip } from "svelte/animate";
  import { fly, slide } from "svelte/transition";
  import Fleet from "./Fleet.svelte";
  import Flight from "./Flight.svelte";
  import Landed from "./Landed.svelte";
  import { move, quick, rise } from "./motion";
  import { hop, isRunning } from "./state.svelte";

  const running = $derived(hop.transfers.filter(isRunning));
  const landed = $derived(hop.transfers.filter((t) => !isRunning(t)));
</script>

{#if running.length || landed.length}
  <section aria-label="Transfers">
    {#if running.length > 1}
      <div in:fly={rise(-20)}><Fleet list={running} /></div>
    {:else if running[0]}
      {#key running[0].id}<div in:fly={rise(-20)}><Flight t={running[0]} /></div>{/key}
    {/if}
    {#each landed as t (t.id)}
      <div in:fly={rise(-12)} out:slide={quick()} animate:flip={move()}><Landed {t} /></div>
    {/each}
  </section>
{/if}

<style>
  section { display: grid; gap: 10px; grid-template-columns: minmax(0, 1fr); }
</style>
