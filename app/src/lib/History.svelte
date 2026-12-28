<script lang="ts">
  import { flip } from "svelte/animate";
  import { slide } from "svelte/transition";
  import { api } from "./api";
  import { bytes, when } from "./format";
  import Hero from "./Hero.svelte";
  import Icon from "./Icon.svelte";
  import { baseName, describe, summaryIcon } from "./kinds";
  import { move, quick } from "./motion";
  import Segments from "./Segments.svelte";
  import { hop } from "./state.svelte";
  import type { HistoryRecord } from "./types";

  type Filter = "all" | "received" | "sent";
  let filter = $state<Filter>("all");
  let open = $state("");
  const shown = $derived(hop.history.filter((h) => filter === "all" || h.sending === (filter === "sent")));
  const done = $derived(hop.history.filter((h) => !h.problem));
  const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;
  const groups = $derived.by(() => {
    const today = new Date().setHours(0, 0, 0, 0) / 1000;
    const rest = shown.filter((h) => !h.pinned);
    return [
      ["Pinned", shown.filter((h) => h.pinned)],
      ["Today", rest.filter((h) => h.at >= today)],
      ["Earlier", rest.filter((h) => h.at < today)],
    ].filter(([, list]) => list!.length) as [string, HistoryRecord[]][];
  });
  const title = (h: HistoryRecord) => {
    const [first] = h.summary.names;
    const more = h.summary.files + h.summary.folders - 1;
    if (!first) return describe(h.summary);
    return h.summary.folders || more < 1 ? first : `${first} and ${more} more`;
  };
</script>

<div class="page">
  <Hero title="History">
    {#if hop.history.length}<p>{count(done.length, "transfer")} with {count(new Set(done.map((h) => h.peer.id)).size, "device")}, {bytes(done.reduce((n, h) => n + h.summary.bytes, 0))} in all.</p>{/if}
    {#snippet scene()}<span class="stamp"><Icon name="history" size={28} /></span>{/snippet}
  </Hero>
  {#if hop.history.length}
    <Segments label="Show" options={[["all", "All"], ["received", "Received"], ["sent", "Sent"]]} value={filter} onchange={(f) => (filter = f)} />
    {#each groups as [name, list] (name)}
      <section aria-label={name}>
        <h2>{name}</h2>
        <ul>
          {#each list as h (h.id)}
            <li animate:flip={move()}>
              <button class="line" aria-expanded={open === h.id} onclick={() => (open = open === h.id ? "" : h.id)}>
                <span class="picture"><Icon name={summaryIcon(h.summary)} /></span>
                <span class="what">
                  <span class="name">{title(h)}</span>
                  <span class={["small", h.problem ? "bad" : "soft"]}>{h.sending ? "To" : "From"} {h.peer.name}, {h.problem ? "didn't finish" : when(h.at)}</span>
                </span>
                {#if h.pinned}<span class="pin"><Icon name="pin" size={18} filled /></span>{/if}
              </button>
              {#if open === h.id}
                <div class="details" transition:slide={quick()}>
                  <p class="soft small">
                    {describe(h.summary)}{h.problem ? `. ${h.problem}, ${when(h.at)}.` : h.seconds >= 1 && h.summary.bytes ? ` in ${Math.round(h.seconds)} s, ${bytes(h.summary.bytes / h.seconds)}/s` : ""}
                    {#if h.paths[0]}<br />{h.paths.length > 1 ? `${baseName(h.paths[0])} and others` : h.paths[0]}{/if}
                  </p>
                  <div class="row">
                    {#if h.paths[0] && !(h.problem && !h.sending)}
                      <button onclick={() => hop.try(() => api.reveal(h.paths[0]!))}>{hop.openLabel(h.paths[0])}</button>
                    {/if}
                    <button onclick={() => hop.edit(() => api.pin(h.id, !h.pinned))}><Icon name="pin" size={18} />{h.pinned ? "Unpin" : "Pin"}</button>
                    <button class="plain" onclick={() => hop.edit(() => api.clearHistory(h.id))}>Remove</button>
                  </div>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {:else}<p class="soft">Nothing {filter} yet.</p>{/each}
  {:else}
    <div class="empty">
      <Icon name="history" size={40} />
      <p>What you send and receive appears here.</p>
      <button onclick={() => (hop.tab = "send")}>Send something</button>
    </div>
  {/if}
</div>

<style>
  section { display: grid; gap: 8px; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  li { background: var(--card); border-radius: var(--round); overflow: hidden; }
  .line {
    width: 100%; display: flex; align-items: center; gap: 14px; text-align: left; border: 0; background: none;
    min-height: 68px; padding: 8px 16px 8px 10px; border-radius: var(--round); font-weight: 400;
  }
  @media (hover: hover) { .line:hover { background: var(--tint); } }
  .picture { width: 46px; height: 46px; border-radius: 13px; background: var(--tint); color: var(--go); display: grid; place-items: center; flex: none; }
  .what { flex: 1; min-width: 0; display: grid; }
  .name { font-weight: 550; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bad { color: var(--bad); }
  .pin { color: var(--go); }
  .details { display: grid; gap: 10px; padding: 4px 16px 16px 70px; }
  .details p { overflow-wrap: anywhere; }
  .empty { display: grid; justify-items: center; gap: 14px; padding: 64px 20px; text-align: center; color: var(--soft); }
  .empty button { color: var(--ink); }
  @media (max-width: 480px) { .details { padding-left: 16px; } }
</style>
