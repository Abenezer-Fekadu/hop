<script lang="ts">
  import DeviceIcon from "./DeviceIcon.svelte";
  import { hop } from "./state.svelte";

  let { onconnect, ontrouble }: { onconnect: () => void; ontrouble: () => void } = $props();
  const ready = $derived(hop.tray.length > 0);
</script>

<section aria-label="Send to">
  <h2>Send to</h2>
  {#if hop.nearby.length}
    <ul>
      {#each hop.nearby as d (d.id)}
        <li>
          <button class="device" disabled={!ready} onclick={() => hop.send(d.id, d)}>
            <DeviceIcon platform={d.platform} />
            <span class="name">{d.name}</span>
            {#if d.trusted}<span class="soft small">Trusted</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
    {#if !ready}<p class="soft small">Add something first, then choose a device.</p>{/if}
  {:else}
    <div class="none">
      <p>Looking for devices</p>
      <p class="soft small">Open Hop on another device on the same Wi-Fi.</p>
    </div>
  {/if}
  <div class="row">
    <button onclick={onconnect}>Use a Hop code</button>
    <button class="plain" onclick={ontrouble}>Can't see it?</button>
  </div>
</section>

<style>
  section { display: flex; flex-direction: column; gap: 12px; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  .device {
    width: 100%; min-height: 60px; display: flex; align-items: center; gap: 12px; text-align: left;
    border-radius: var(--round);
  }
  .device:hover:not(:disabled) { border-color: var(--go); background: var(--tint); }
  .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .none {
    flex: 1; min-height: 168px; border-radius: var(--round); background: var(--tint);
    display: grid; place-content: center; text-align: center; gap: 2px; padding: 20px;
  }
</style>
