<script lang="ts">
  import Icon from "./Icon.svelte";
  import { hop } from "./state.svelte";

  const s = $derived(hop.settings);
  const until = $derived(hop.platform === "android" && s?.background ? "even in the background" : "while Hop is open");
</script>

{#if s}
  <section class={{ hidden: !s.discoverable }} aria-label="Receiving">
    <span class="light"><i></i></span>
    <div>
      {#if s.discoverable}
        <strong>Ready to receive</strong>
        <p class="soft small">Others nearby see you as {s.device_name} {until}.</p>
      {:else}
        <strong>Hidden from nearby devices</strong>
        <p class="soft small">Only people with your code can send to you.</p>
      {/if}
    </div>
    {#if s.discoverable}
      <button onclick={() => (hop.sheet = "code")}><Icon name="scan" size={20} />My code</button>
    {:else}
      <button onclick={() => hop.change({ discoverable: true })}>Show me</button>
    {/if}
  </section>
{/if}

<style>
  section { display: flex; align-items: center; gap: 14px; }
  div { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  strong { font-size: 1.25rem; font-weight: 650; letter-spacing: -0.015em; }
  .light { position: relative; width: 14px; height: 14px; flex: none; border-radius: 50%; background: var(--go); }
  .hidden .light { background: var(--soft); }
  i { position: absolute; inset: 0; border-radius: 50%; background: var(--go); animation: breathe 2.6s ease-out infinite; }
  .hidden i { display: none; }
  @keyframes breathe { from { transform: scale(1); opacity: 0.55; } 70%, to { transform: scale(2.6); opacity: 0; } }
</style>
