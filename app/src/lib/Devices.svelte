<script lang="ts">
  import { flip } from "svelte/animate";
  import { fly, scale } from "svelte/transition";
  import { api } from "./api";
  import DeviceIcon from "./DeviceIcon.svelte";
  import Icon from "./Icon.svelte";
  import { grow, move, rise } from "./motion";
  import { scanAndSend } from "./Scanner.svelte";
  import { hop } from "./state.svelte";

  const chosen = $derived(hop.targets.filter((t) => hop.several?.includes(t.id)).length);
</script>

<section aria-label="Send to">
  <div class="title">
    <h2>Send to</h2>
    {#if hop.targets.length > 1}
      <button class="plain small" onclick={() => (hop.several = hop.several ? null : [])}>{hop.several ? "Back to one" : "Send to several"}</button>
    {/if}
  </div>
  {#if hop.targets.length}
    <ul>
      {#each hop.targets as t (t.id)}
        <li in:scale={grow()} out:scale={grow()} animate:flip={move()}>
          <button class="device" aria-pressed={hop.several ? hop.several.includes(t.id) : undefined} onclick={() => hop.choose(t)}>
            <span class="face"><DeviceIcon platform={t.platform} /></span>
            <span class="who">
              <span class="name">{t.name}</span>
              <span class="soft small">{t.away ? "Not nearby, tries the internet" : t.trusted ? "Trusted" : "Nearby"}</span>
            </span>
            {#if hop.several}
              <span class="tick">{#if hop.several.includes(t.id)}<span in:scale={grow()}><Icon name="check" size={18} /></span>{/if}</span>
            {:else if t.favorite}
              <span class="star" aria-label="Favorite"><Icon name="star" size={18} filled /></span>
            {/if}
          </button>
        </li>
      {/each}
    </ul>
    {#if hop.several}
      <button class="go" in:fly={rise()} disabled={!chosen || !hop.tray.length} onclick={() => hop.sendToSeveral()}>
        {!hop.tray.length ? "Choose what to send first" : chosen ? `Send to ${chosen} device${chosen === 1 ? "" : "s"}` : "Choose devices"}
      </button>
    {/if}
  {:else}
    <div class="none">
      <span class="waves"><i></i><i></i><i></i></span>
      <p>Looking for devices</p>
      <p class="soft small">Open Hop on another device on the same Wi-Fi.</p>
    </div>
  {/if}
  <div class="row">
    {#if api.scan}<button onclick={scanAndSend}><Icon name="scan" size={20} />Scan a code</button>{/if}
    <button onclick={() => (hop.sheet = "code")}>Use a Hop code</button>
    <button class="plain" onclick={() => (hop.sheet = "trouble")}>Can't see it?</button>
  </div>
</section>

<style>
  section { display: grid; gap: 12px; align-content: start; }
  .title { display: flex; justify-content: space-between; align-items: center; min-height: 24px; }
  .title button { margin: -10px -12px -10px 0; color: var(--go); }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  .device {
    width: 100%; min-height: 68px; display: flex; align-items: center; gap: 14px; text-align: left; padding: 0 16px 0 10px;
    border-radius: var(--round);
  }
  .device[aria-pressed="true"] { border-color: var(--go); background: var(--tint); }
  .face { width: 48px; height: 48px; border-radius: 50%; display: grid; place-items: center; background: var(--tint); color: var(--go); flex: none; }
  .device[aria-pressed="true"] .face { background: var(--card); }
  @media (hover: hover) {
    .device:hover { border-color: var(--go); background: var(--tint); }
    .device:hover .face { background: var(--card); }
  }
  .who { flex: 1; min-width: 0; display: grid; }
  .who .small { font-weight: 400; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .star { color: var(--dot); }
  .tick { width: 28px; height: 28px; border-radius: 50%; border: 1.5px solid var(--soft); display: grid; place-items: center; }
  [aria-pressed="true"] .tick { background: var(--go); border-color: var(--go); color: var(--on-go); }
  .none { border-radius: var(--round); background: var(--tint); display: grid; justify-items: center; text-align: center; gap: 2px; padding: 24px 20px; }
  .waves { position: relative; width: 72px; height: 72px; margin-bottom: 8px; }
  .waves::after { content: ""; position: absolute; inset: 29px; border-radius: 50%; background: var(--dot); }
  i { position: absolute; inset: 0; border-radius: 50%; border: 2px solid var(--go); opacity: 0; animation: wave 2.7s ease-out infinite; }
  i:nth-child(2) { animation-delay: 0.9s; }
  i:nth-child(3) { animation-delay: 1.8s; }
  @keyframes wave { from { transform: scale(0.2); opacity: 0.9; } to { transform: scale(1); opacity: 0; } }
</style>
