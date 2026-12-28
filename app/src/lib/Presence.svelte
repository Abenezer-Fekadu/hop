<script lang="ts">
  import { scale } from "svelte/transition";
  import DeviceIcon from "./DeviceIcon.svelte";
  import Hero from "./Hero.svelte";
  import Icon from "./Icon.svelte";
  import { grow } from "./motion";
  import { hop } from "./state.svelte";

  const s = $derived(hop.settings);
  const until = $derived(hop.platform === "android" && s?.background ? "even in the background" : "while Hop is open");
  // Around this device, on its arcs. More than these wouldn't be readable.
  const places = [[-26, -78], [-81, 12], [35, -74]] as const;
  const around = $derived(hop.nearby.slice(0, places.length));
</script>

{#if s}
  <Hero title={s.discoverable ? "Ready to receive" : "Hidden"} center quiet={!s.discoverable}>
    {#snippet scene()}
      <span class="me"><DeviceIcon platform={hop.platform} size={28} /></span>
      {#each around as d, i (d.id)}
        <span class="other" style:left="{places[i]![0]}px" style:top="{places[i]![1]}px" in:scale={grow()} out:scale={grow()}><DeviceIcon platform={d.platform} size={20} /></span>
      {/each}
    {/snippet}
    {#if s.discoverable}
      <p>Others nearby see you as <b>{s.device_name}</b> {until}.</p>
      <button onclick={() => (hop.sheet = "code")}><Icon name="scan" size={20} />My code</button>
    {:else}
      <p>Only people with your code can send to you.</p>
      <button onclick={() => hop.change({ discoverable: true })}>Show me</button>
    {/if}
  </Hero>
{/if}

<style>
  b { color: #fff; font-weight: 650; }
  button { margin-top: 8px; border-color: transparent; background: rgb(255 255 255 / 0.16); color: #fff; }
  @media (hover: hover) { button:hover { border-color: transparent; background: rgb(255 255 255 / 0.26); } }
  span { position: absolute; translate: -50% -50%; border-radius: 50%; display: grid; place-items: center; }
  .me { width: 60px; height: 60px; background: var(--dot); color: #2a1d00; }
  .other { width: 40px; height: 40px; background: #fff; color: var(--deeper); }
</style>
