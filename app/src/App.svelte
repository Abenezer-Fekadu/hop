<script lang="ts">
  import { prefersReducedMotion } from "svelte/motion";
  import { fly, slide } from "svelte/transition";
  import AppsSheet from "./lib/AppsSheet.svelte";
  import Compose from "./lib/Compose.svelte";
  import Connect from "./lib/Connect.svelte";
  import Devices from "./lib/Devices.svelte";
  import Flights from "./lib/Flights.svelte";
  import History from "./lib/History.svelte";
  import Icon from "./lib/Icon.svelte";
  import { quick, rise } from "./lib/motion";
  import Presence from "./lib/Presence.svelte";
  import Prompt from "./lib/Prompt.svelte";
  import Scanner from "./lib/Scanner.svelte";
  import Settings from "./lib/Settings.svelte";
  import { hop, type Tab } from "./lib/state.svelte";
  import TextSheet from "./lib/TextSheet.svelte";
  import Trouble from "./lib/Trouble.svelte";
  import Update from "./lib/Update.svelte";
  import WhatSheet from "./lib/WhatSheet.svelte";

  const tabs: [Tab, string][] = [["send", "Send"], ["history", "History"], ["settings", "Settings"]];
  let page = $state<HTMLElement>();
  let moved = $state(false);
  let dock = $state(0);
  const seize = (e: HTMLElement) => { if (hop.tv) e.focus(); };
  function go(tab: Tab) {
    moved = true;
    hop.tab = tab;
    hop.section = null;
  }
  function close() {
    hop.sheet = null;
    hop.aim = null;
  }
  void hop.start();

  // The phone's back button closes what is open, then returns to Send, then
  // leaves. One history entry stands for "something is open".
  const deep = $derived(hop.tab !== "send" || hop.sheet !== null || hop.stopScan !== null);
  $effect(() => {
    if (deep && !history.state?.deep) history.pushState({ deep: true }, "");
    else if (!deep && history.state?.deep) history.back();
  });
  function back() {
    if (!deep || history.state?.deep) return;
    if (hop.stopScan) hop.stopScan();
    else if (hop.sheet) close();
    else if (hop.tab === "settings" && hop.section) hop.section = null;
    else hop.tab = "send";
    if (deep) history.pushState({ deep: true }, "");
  }
  $effect(() => {
    void hop.tab;
    void hop.section;
    page?.scrollTo(0, 0);
  });
  // A new transfer appears at the top, so that is where to look.
  $effect(() => {
    if (hop.running) page?.scrollTo({ top: 0, behavior: prefersReducedMotion.current ? "auto" : "smooth" });
  });
</script>

<svelte:window onpopstate={back} />

<div class={["shell", { dragging: hop.dragging }]} style:--dock="{dock}px">
  <div class="dock" bind:clientHeight={dock}>
  {#if hop.notice}
    <section class="alert notice" role="alert" transition:slide={quick()}>
      <span>{hop.notice}</span>
      <button {@attach seize} onclick={() => (hop.notice = "")}>OK</button>
    </section>
  {/if}
  <Update />
  <nav aria-label="Main" style:--at={tabs.findIndex(([tab]) => tab === hop.tab)}>
    <span class="logo">
      <svg viewBox="0 0 40 24" width="40" height="24" aria-hidden="true">
        <path d="M6 19C10 3 30 3 34 19" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" />
        <circle cx="20" cy="7" r="5" fill="var(--dot)" />
      </svg>
      Hop
    </span>
    <div class="tabs">
      <!-- The ball hops to the page you choose. -->
      <span class="track" aria-hidden="true">{#key hop.tab}<i class={{ hops: moved }}></i>{/key}</span>
      {#each tabs as [tab, label] (tab)}
        <button class="tab" aria-current={hop.tab === tab ? "page" : undefined}
          aria-label={tab === "settings" && hop.update?.phase === "ready" ? "Settings, an update is ready" : undefined} onclick={() => go(tab)}>
          <span class="mark"><Icon name={tab} />{#if tab === "send" ? hop.running : tab === "settings" && hop.update?.phase === "ready"}<i></i>{/if}</span>{label}
        </button>
      {/each}
    </div>
  </nav>
  </div>

  <main bind:this={page}>
    {#if hop.startError}
      <section class="alert" role="alert">
        <strong>{hop.startError.message}</strong>
        <span>{hop.startError.hint} <span class="soft">{hop.startError.code}</span></span>
      </section>
    {/if}

    {#key hop.tab}
      <div class="view" in:fly={rise()}>
        {#if hop.tab === "send"}
          {#if !hop.running}<div in:fly={rise(-14)}><Presence /></div>{/if}
          <Flights />
          <div class="columns"><Compose /><Devices /></div>
        {:else if hop.tab === "history"}
          <History />
        {:else if hop.settings}
          <Settings s={hop.settings} />
        {/if}
      </div>
    {/key}
  </main>
</div>

<Scanner />
{#if hop.sheet === "code"}<Connect onclose={close} />{/if}
{#if hop.sheet === "trouble"}<Trouble onclose={close} oncode={() => (hop.sheet = "code")} />{/if}
{#if hop.sheet === "text"}<TextSheet onclose={close} />{/if}
{#if hop.sheet === "apps"}<AppsSheet onclose={close} />{/if}
{#if hop.sheet === "what"}<WhatSheet onclose={close} />{/if}
{#if hop.questions[0]}
  {#key hop.questions[0]}<Prompt q={hop.questions[0]} />{/key}
{/if}

<style>
  .shell {
    position: relative; height: 100vh; height: 100dvh; display: flex;
    background: radial-gradient(70% 45% at 100% 38%, var(--tint), transparent), radial-gradient(80% 45% at 0% 92%, var(--glow), transparent), var(--paper);
  }
  .dragging { box-shadow: inset 0 0 0 3px var(--go); }
  main {
    flex: 1; min-width: 0; overflow: hidden auto;
    padding: max(16px, env(safe-area-inset-top)) max(16px, env(safe-area-inset-right)) calc(var(--dock) + 30px + env(safe-area-inset-bottom)) max(16px, env(safe-area-inset-left));
  }
  .view, .columns { display: grid; gap: 24px; grid-template-columns: minmax(0, 1fr); align-content: start; }
  .view { max-width: 960px; margin: 0 auto; }

  /* Floats above the page, which scrolls on behind it. */
  .dock {
    position: absolute; z-index: 1; bottom: calc(14px + env(safe-area-inset-bottom)); left: 50%; translate: -50%; width: min(400px, calc(100% - 32px));
    display: grid; gap: 10px; grid-template-columns: minmax(0, 1fr);
  }
  nav {
    padding: 6px; border-radius: 30px; color: #fff; background: radial-gradient(120% 200% at 50% 0%, var(--deep), var(--deeper));
    box-shadow: 0 10px 28px -8px rgb(0 0 0 / 0.45), inset 0 0 0 1px rgb(255 255 255 / 0.09);
  }
  .logo { display: none; align-items: center; gap: 8px; font-size: 1.375rem; font-weight: 650; letter-spacing: -0.02em; }
  .tabs { position: relative; display: grid; grid-template-columns: repeat(3, 1fr); }
  .tab {
    position: relative; min-height: 62px; display: grid; justify-items: center; align-content: center; gap: 1px;
    border: 0; background: none; font-size: 0.8125rem; color: rgb(255 255 255 / 0.84); padding: 0;
  }
  .mark { position: relative; width: 40px; height: 40px; display: grid; place-items: center; transition: color 0.2s 0.14s; }
  .tab[aria-current] { color: #fff; }
  .tab[aria-current] .mark { color: #2a1d00; }
  .mark i { position: absolute; top: 3px; right: 3px; width: 11px; height: 11px; border-radius: 50%; background: var(--dot); border: 2px solid var(--deeper); }
  .tab[aria-current] .mark i { display: none; }
  .track {
    position: absolute; top: 0; left: 0; width: calc(100% / 3); display: grid; justify-items: center;
    transform: translateX(calc(var(--at) * 100%)); transition: transform 0.4s cubic-bezier(0.4, 0, 0.3, 1);
  }
  .track i { width: 40px; height: 40px; margin-top: 1px; border-radius: 50%; background: var(--dot); }
  .hops { animation: hop 0.52s; }
  @keyframes hop {
    0% { transform: scale(1.12, 0.86); animation-timing-function: cubic-bezier(0.2, 0.7, 0.4, 1); }
    42% { transform: translateY(-26px) scale(0.96, 1.05); animation-timing-function: cubic-bezier(0.6, 0, 0.8, 0.4); }
    76% { transform: scale(1.14, 0.84); animation-timing-function: ease-out; }
  }

  @media (min-width: 720px) {
    main { padding: 24px 28px 40px 20px; }
    /* Some TVs cut off the edges of the picture. */
    :global(.tv) main { padding: 32px 52px 48px 26px; }
    :global(.tv) .dock { margin: 27px 0 27px 40px; }
    .columns { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 32px; }
    .dock { position: static; translate: none; width: 188px; flex: none; margin: 14px 0 14px 14px; grid-template-rows: minmax(0, 1fr) auto; }
    .dock :global(.update) { order: 1; }
    .notice { position: fixed; z-index: 2; right: 24px; bottom: 24px; width: min(440px, 60vw); }
    nav {
      padding: 22px 12px;
      border-radius: 28px; box-shadow: none; background: radial-gradient(160% 80% at 0% 100%, var(--deep), var(--deeper));
    }
    .logo { display: flex; margin: 0 0 22px 8px; }
    .tabs { grid-template-columns: none; gap: 6px; }
    .tab { min-height: 52px; display: flex; align-items: center; justify-content: flex-start; gap: 10px; padding: 0 6px; font-size: 1rem; border-radius: 26px; }
    .tab[aria-current] { background: rgb(255 255 255 / 0.11); }
    .track { width: auto; left: 6px; z-index: 1; top: 6px; transform: translateY(calc(var(--at) * 58px)); }
    .track i { margin: 0; }
    .mark { z-index: 2; }
    .hops { animation-name: hop-aside; }
    @keyframes hop-aside {
      0% { transform: scale(0.86, 1.12); }
      42% { transform: translateX(24px) scale(1.05, 0.96); }
      76% { transform: scale(0.86, 1.12); }
    }
  }
  @media (min-width: 720px) and (hover: hover) { .tab:hover { background: rgb(255 255 255 / 0.11); } }

  .alert {
    display: flex; gap: 4px 12px; flex-wrap: wrap; align-items: center; justify-content: space-between; max-width: 960px;
    margin: 0 auto; padding: 12px 16px; border-radius: var(--round); background: var(--card); border: 1px solid var(--bad);
  }
  main > .alert { margin-bottom: 20px; }
  .notice { margin: 0; flex-wrap: nowrap; padding: 10px 10px 10px 16px; border-width: 2px; box-shadow: 0 10px 28px -8px rgb(0 0 0 / 0.45); overflow-wrap: anywhere; }
  .notice span { min-width: 0; }
</style>
