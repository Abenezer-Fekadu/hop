<script lang="ts">
  import { slide } from "svelte/transition";
  import { api } from "./api";
  import DeviceIcon from "./DeviceIcon.svelte";
  import { when } from "./format";
  import Icon from "./Icon.svelte";
  import { quick } from "./motion";
  import { hop } from "./state.svelte";
  import type { Known } from "./types";

  let { d }: { d: Known } = $props();
  let open = $state(false);
  const name = $derived(d.label || d.name);
  const save = (part: Partial<Known>) =>
    hop.edit(() => {
      const next = { ...d, ...part };
      return api.editDevice(d.id, next.label, next.favorite, next.trusted);
    });
</script>

<li>
  <div class="line">
    <button class="who" aria-expanded={open} onclick={() => (open = !open)}>
      <DeviceIcon platform={d.platform} />
      <span><span class="name">{name}</span><small class="soft">{d.trusted ? "Trusted, last" : "Last"} used {when(d.last_used)}</small></span>
    </button>
    <button class={["plain icon", { on: d.favorite }]} aria-pressed={d.favorite} aria-label="Favorite {name}" onclick={() => save({ favorite: !d.favorite })}>
      <Icon name="star" size={22} filled={d.favorite} />
    </button>
  </div>
  {#if open}
    <div class="details" transition:slide={quick()}>
      <label for="label-{d.id}">Your name for it</label>
      <input id="label-{d.id}" value={d.label} placeholder={d.name} maxlength="60" onchange={(e) => save({ label: e.currentTarget.value })} />
      <dl class="soft small">
        <dt>Last address</dt><dd class="select">{d.addresses.join(", ") || "Unknown"}</dd>
        <dt>Device ID</dt><dd class="select">{d.id.slice(0, 16)}</dd>
      </dl>
      <div class="row">
        {#if d.trusted}<button onclick={() => save({ trusted: false })}>Stop trusting</button>{/if}
        <button class="plain" onclick={() => hop.edit(() => api.forget(d.id))}>Remove</button>
      </div>
    </div>
  {/if}
</li>

<style>
  .line { display: flex; align-items: center; }
  .who { flex: 1; min-width: 0; display: flex; align-items: center; justify-content: flex-start; gap: 14px; text-align: left; border: 0; background: none; padding: 8px 0; min-height: 60px; }
  .who > span { min-width: 0; display: grid; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { font-size: 0.875rem; font-weight: 400; }
  .on { color: var(--dot); }
  .details { display: grid; gap: 10px; padding: 4px 0 16px 42px; }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 4px 16px; margin: 0; }
  dd { margin: 0; overflow-wrap: anywhere; }
</style>
