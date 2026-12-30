<script lang="ts">
  import { slide } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { quick } from "./motion";
  import { hop } from "./state.svelte";

  // Installing restarts Hop, so it waits for what is still moving.
  const u = $derived(hop.running || hop.update?.version === hop.later ? null : hop.update);
</script>

<!-- Next to the navigation, on every page: within reach of the thumb. -->
{#if u}
  <section class={["update", { ready: u.phase !== "downloading" }]} aria-label="Update" aria-live="polite" transition:slide={quick()}>
    <span class="mark"><Icon name="download" size={22} /></span>
    {#if u.phase === "downloading"}
      <p><strong>Getting Hop {u.version}</strong><span>{u.percent}%</span></p>
      <i class="bar" style:--done="{u.percent}%"></i>
    {:else}
      <p><strong>Hop {u.version} is ready</strong><span>Takes a few seconds</span></p>
      <button class="now" disabled={u.phase === "installing"} onclick={() => hop.installUpdate()}>{u.phase === "installing" ? "Updating" : "Update"}</button>
      <button class="plain icon later" onclick={() => (hop.later = u.version)} aria-label="Later"><Icon name="close" size={18} /></button>
    {/if}
  </section>
{/if}

<style>
  .update {
    position: relative; overflow: hidden; display: grid; grid-template-columns: auto minmax(0, 1fr) auto auto; align-items: center; gap: 10px;
    padding: 10px 6px 10px 10px; border-radius: 26px; background: var(--card); box-shadow: 0 10px 28px -8px rgb(0 0 0 / 0.45), inset 0 0 0 1px var(--line);
  }
  .ready { background: var(--dot); color: #2a1d00; box-shadow: 0 10px 28px -8px rgb(0 0 0 / 0.45); }
  .mark { width: 40px; height: 40px; border-radius: 50%; display: grid; place-items: center; background: var(--dot); color: #2a1d00; }
  .ready .mark { background: #2a1d00; color: var(--dot); animation: drop 0.7s 0.2s cubic-bezier(0.3, 1.7, 0.5, 1) backwards; }
  @keyframes drop { from { transform: translateY(-16px) scale(0.7); } }
  p { display: grid; line-height: 1.3; }
  p span { font-size: 0.8125rem; }
  strong { font-weight: 650; }
  .now { background: #2a1d00; border-color: #2a1d00; color: #fff; border-radius: 22px; }
  .later { color: inherit; }
  .later:hover { background: rgb(42 29 0 / 0.12); }
  .bar { position: absolute; left: 0; bottom: 0; height: 4px; width: var(--done); background: var(--dot); transition: width 0.2s; }
  /* Under the navigation at the side, where it is narrow. */
  @media (min-width: 720px) {
    .update { grid-template-columns: auto minmax(0, 1fr); padding: 14px; box-shadow: none; border-radius: 24px; }
    .now { grid-column: 1 / -1; }
    .later { position: absolute; top: 2px; right: 2px; }
    .ready p { grid-column: 1 / -1; }
  }
</style>
