<script lang="ts">
  import { flip } from "svelte/animate";
  import { prefersReducedMotion } from "svelte/motion";
  import { fly, slide } from "svelte/transition";
  import AppsSheet from "./lib/AppsSheet.svelte";
  import Compose from "./lib/Compose.svelte";
  import Connect from "./lib/Connect.svelte";
  import Devices from "./lib/Devices.svelte";
  import History from "./lib/History.svelte";
  import Icon from "./lib/Icon.svelte";
  import { move, quick, rise } from "./lib/motion";
  import Prompt from "./lib/Prompt.svelte";
  import Scanner from "./lib/Scanner.svelte";
  import Settings from "./lib/Settings.svelte";
  import { hop, type Tab } from "./lib/state.svelte";
  import TextSheet from "./lib/TextSheet.svelte";
  import Transfer from "./lib/Transfer.svelte";
  import Trouble from "./lib/Trouble.svelte";
  import WhatSheet from "./lib/WhatSheet.svelte";

  const tabs: [Tab, string][] = [["send", "Send"], ["history", "History"], ["settings", "Settings"]];
  let page = $state<HTMLElement>();
  function close() {
    hop.sheet = null;
    hop.aim = null;
  }
  void hop.start();

  // The phone's back button closes what is open, then returns to Send, then
  // leaves. One history entry stands for "something is open".
  const deep = $derived(hop.tab !== "send" || hop.sheet !== null);
  $effect(() => {
    if (deep && !history.state?.deep) history.pushState({ deep: true }, "");
    else if (!deep && history.state?.deep) history.back();
  });
  function back() {
    if (!deep || history.state?.deep) return;
    if (hop.sheet) close();
    else hop.tab = "send";
    if (deep) history.pushState({ deep: true }, "");
  }
  $effect(() => {
    void hop.tab;
    page?.scrollTo(0, 0);
  });
  // A new transfer appears at the top, so that is where to look.
  $effect(() => {
    if (hop.running) page?.scrollTo({ top: 0, behavior: prefersReducedMotion.current ? "auto" : "smooth" });
  });
</script>

<svelte:window onpopstate={back} />

<div class={["shell", { dragging: hop.dragging }]}>
  <nav aria-label="Main">
    <span class="logo">
      <svg viewBox="0 0 40 24" width="40" height="24" aria-hidden="true">
        <path d="M6 19C10 3 30 3 34 19" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" />
        <circle cx="20" cy="7" r="5" fill="var(--dot)" />
      </svg>
      Hop
    </span>
    {#each tabs as [tab, label] (tab)}
      <button class="tab" aria-current={hop.tab === tab ? "page" : undefined} onclick={() => (hop.tab = tab)}>
        <span class="mark"><Icon name={tab} />{#if tab === "send" && hop.running}<i></i>{/if}</span>{label}
      </button>
    {/each}
  </nav>

  <main bind:this={page}>
    {#if hop.startError}
      <section class="alert" role="alert">
        <strong>{hop.startError.message}</strong>
        <span>{hop.startError.hint} <span class="soft">{hop.startError.code}</span></span>
      </section>
    {/if}
    {#if hop.notice}
      <section class="alert" role="alert" transition:slide={quick()}>
        <span>{hop.notice}</span>
        <button class="plain" onclick={() => (hop.notice = "")}>Dismiss</button>
      </section>
    {/if}

    {#key hop.tab}
      <div class="view" in:fly={rise()}>
        {#if hop.tab === "send"}
          {#if hop.update}
            <section class="alert update" aria-live="polite">
              {#if hop.update.phase === "downloading"}
                <span>Downloading Hop {hop.update.version}, {hop.update.percent}%</span>
              {:else}
                <span>Hop {hop.update.version} is ready</span>
                <button class="go" disabled={hop.update.phase === "installing"} onclick={() => hop.installUpdate()}>
                  {hop.update.phase === "installing" ? "Installing" : hop.platform === "android" ? "Install" : "Restart to update"}
                </button>
              {/if}
            </section>
          {/if}
          {#each hop.transfers as t (t.id)}
            <div in:fly={rise(-20)} out:slide={quick()} animate:flip={move()}><Transfer {t} /></div>
          {/each}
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
  .shell { height: 100vh; height: 100dvh; display: flex; flex-direction: column; }
  .dragging { box-shadow: inset 0 0 0 3px var(--go); }
  main {
    flex: 1; min-height: 0; overflow: hidden auto; order: 0;
    padding: max(18px, env(safe-area-inset-top)) max(18px, env(safe-area-inset-right)) 28px max(18px, env(safe-area-inset-left));
  }
  .view, .columns { display: grid; gap: 24px; grid-template-columns: minmax(0, 1fr); align-content: start; }
  .view { max-width: 960px; margin: 0 auto; }

  nav {
    order: 1; display: flex; justify-content: space-around; background: var(--card); border-top: 1px solid var(--line);
    padding: 6px 8px max(6px, env(safe-area-inset-bottom));
  }
  .logo { display: none; align-items: center; gap: 8px; font-size: 1.375rem; font-weight: 650; letter-spacing: -0.02em; }
  .tab {
    flex: 1; max-width: 140px; min-height: 56px; display: grid; justify-items: center; align-content: center; gap: 2px;
    border: 0; background: none; font-size: 0.875rem; color: var(--soft); padding: 0;
  }
  .mark { position: relative; padding: 3px 18px; border-radius: 16px; transition: background 0.2s; }
  .tab[aria-current] { color: var(--ink); }
  .tab[aria-current] .mark { background: var(--tint); color: var(--go); }
  .mark i { position: absolute; top: 3px; right: 14px; width: 9px; height: 9px; border-radius: 50%; background: var(--dot); }

  @media (min-width: 720px) {
    .shell { flex-direction: row; }
    main { padding: 28px 32px 40px; }
    .columns { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 32px; }
    nav { order: 0; flex-direction: column; justify-content: flex-start; gap: 4px; width: 188px; flex: none; padding: 24px 14px; border-width: 0 1px 0 0; }
    .logo { display: flex; margin: 0 0 18px 8px; }
    .tab { flex: none; max-width: none; min-height: 48px; display: flex; align-items: center; justify-content: flex-start; gap: 12px; padding: 0 12px; font-size: 1rem; border-radius: 14px; }
    .tab:hover, .tab[aria-current] { background: var(--tint); }
    .mark { padding: 0; }
    .mark i { top: -3px; right: -3px; }
  }

  .alert {
    display: flex; gap: 4px 12px; flex-wrap: wrap; align-items: center; justify-content: space-between; max-width: 960px;
    margin: 0 auto; padding: 12px 16px; border-radius: var(--round); background: var(--card); border: 1px solid var(--bad);
  }
  main > .alert { margin-bottom: 20px; }
  .update { border-color: var(--go); width: 100%; }
</style>
