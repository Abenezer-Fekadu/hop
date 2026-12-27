<script lang="ts">
  import { api } from "./api";
  import Icon from "./Icon.svelte";
  import type { Transfer } from "./state.svelte";
  let { t }: { t: Transfer } = $props();
</script>

<div>
  {#if t.phase !== "waiting" && t.total}
    <button class="icon" onclick={() => api.pause(t.id, !t.here)} aria-label={t.here ? "Continue" : "Pause"}><Icon name={t.here ? "play" : "pause"} size={20} /></button>
  {/if}
  <button class="icon" onclick={() => api.cancel(t.id)} aria-label="Cancel"><Icon name="close" size={20} /></button>
</div>

<style>
  div { display: flex; gap: 8px; }
  button { background: rgb(255 255 255 / 0.14); border-color: transparent; color: inherit; }
</style>
