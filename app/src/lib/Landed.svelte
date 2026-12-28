<script lang="ts">
  import { api } from "./api";
  import Icon from "./Icon.svelte";
  import { baseName, describe, isLink, summaryIcon } from "./kinds";
  import { hop, type Transfer } from "./state.svelte";
  import { headline, saved } from "./transfers";

  let { t }: { t: Transfer } = $props();
  let copied = $state("");
  const failed = $derived(t.phase === "failed");

  const first = $derived(t.paths[0] ?? [...t.ready][0]);

  async function copy(text: string) {
    await navigator.clipboard.writeText(text);
    copied = text;
    setTimeout(() => (copied = ""), 1500);
  }
</script>

<article>
  <span class={["badge", { failed }]}><Icon name={failed ? "close" : "check"} size={24} /></span>
  <div class="body">
    <h2 aria-live="polite">{headline(t)}</h2>
    {#if failed}
      <p class="soft small">{t.failure!.hint} {t.failure!.code}</p>
      {#if saved(t)}<p class="soft small">{saved(t)}. They stay on this device.</p>{/if}
    {:else}
      <p class="soft small sum"><Icon name={summaryIcon(t.summary)} size={18} />{describe(t.summary)}</p>
      {#if t.paths[0]}<p class="soft small">{t.paths.slice(0, 3).map(baseName).join(", ")}{t.paths.length > 3 ? ` and ${t.paths.length - 3} more` : ""}</p>{/if}
    {/if}
    {#each t.texts as text, i (i)}
      <div class="text"><p class={["select", { link: isLink(text) }]}>{text}</p><button onclick={() => copy(text)}>{copied === text ? "Copied" : "Copy"}</button></div>
    {/each}
    {#if failed && t.again}<button class="go" onclick={() => hop.again(t)}>Send again</button>{/if}
    {#if first}<button class="go" onclick={() => hop.try(() => api.reveal(first))}>{hop.openLabel(first)}</button>{/if}
  </div>
  <button class="plain icon" onclick={() => hop.clear(t.id)} aria-label="Clear"><Icon name="close" size={20} /></button>
</article>

<style>
  article { display: flex; align-items: start; gap: 14px; background: var(--card); border-radius: 24px; padding: 14px 8px 16px 16px; }
  .badge { position: relative; width: 48px; height: 48px; border-radius: 50%; flex: none; display: grid; place-items: center; background: var(--go); color: var(--on-go); animation: land 0.5s cubic-bezier(0.3, 1.7, 0.5, 1); }
  .badge::after { content: ""; position: absolute; inset: 0; border-radius: 50%; border: 2px solid var(--go); opacity: 0; animation: ripple 0.9s 0.15s ease-out; }
  .failed { background: var(--bad); color: var(--card); animation: none; }
  .failed::after { content: none; }
  @keyframes land { from { transform: translateY(-18px) scale(0.6); } }
  @keyframes ripple { from { opacity: 0.8; } to { transform: scale(1.9); opacity: 0; } }
  .body { flex: 1; min-width: 0; display: grid; gap: 4px; grid-template-columns: minmax(0, 1fr); padding-top: 2px; overflow-wrap: anywhere; }
  .body > button { justify-self: start; margin-top: 8px; }
  .sum { display: flex; align-items: center; gap: 6px; }
  .text { display: flex; gap: 12px; align-items: start; background: var(--tint); border-radius: 14px; padding: 10px 10px 10px 14px; margin-top: 8px; }
  .text p { flex: 1; white-space: pre-wrap; max-height: 200px; overflow-y: auto; }
  .link { color: var(--go); }
</style>
