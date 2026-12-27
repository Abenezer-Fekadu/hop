<script lang="ts">
  import Compose from "./lib/Compose.svelte";
  import Connect from "./lib/Connect.svelte";
  import Devices from "./lib/Devices.svelte";
  import Prompt from "./lib/Prompt.svelte";
  import Scanner from "./lib/Scanner.svelte";
  import Settings from "./lib/Settings.svelte";
  import Transfer from "./lib/Transfer.svelte";
  import Trouble from "./lib/Trouble.svelte";
  import { hop } from "./lib/state.svelte";

  let sheet = $state<"code" | "settings" | "trouble" | null>(null);
  const close = () => (sheet = null);
  void hop.start();
</script>

<main class={{ dragging: hop.dragging }}>
  <header>
    <svg viewBox="0 0 40 24" width="40" height="24" aria-hidden="true">
      <path d="M6 19C10 3 30 3 34 19" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" />
      <circle cx="20" cy="7" r="5" fill="var(--dot)" />
    </svg>
    <h1>Hop</h1>
    <nav class="row">
      <button class="plain" onclick={() => (sheet = "trouble")}>Fix a problem</button>
      <button class="plain" onclick={() => (sheet = "settings")}>Settings</button>
    </nav>
  </header>

  {#if hop.startError}
    <section class="alert" role="alert">
      <strong>{hop.startError.message}</strong>
      <span>{hop.startError.hint} <span class="soft">{hop.startError.code}</span></span>
    </section>
  {/if}
  {#if hop.notice}
    <section class="alert" role="alert">
      <span>{hop.notice}</span>
      <button class="plain" onclick={() => (hop.notice = "")}>Dismiss</button>
    </section>
  {/if}

  {#if hop.transfers.length}
    <section class="stack" aria-label="Transfers">
      {#each hop.transfers as t (t.id)}
        <Transfer {t} />
      {/each}
    </section>
  {/if}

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

  <div class="columns">
    <Compose />
    <Devices onconnect={() => (sheet = "code")} ontrouble={() => (sheet = "trouble")} />
  </div>
</main>

{#if sheet === "code"}<Connect onclose={close} />{/if}
<Scanner />
{#if sheet === "settings" && hop.settings}<Settings onclose={close} />{/if}
{#if sheet === "trouble"}<Trouble onclose={close} oncode={() => (sheet = "code")} />{/if}
{#if hop.questions[0]}
  {#key hop.questions[0]}<Prompt q={hop.questions[0]} />{/key}
{/if}

<style>
  main {
    max-width: 960px; margin: 0 auto; min-height: 100vh; min-height: 100dvh;
    padding: max(16px, env(safe-area-inset-top)) max(20px, env(safe-area-inset-right))
      max(32px, env(safe-area-inset-bottom)) max(20px, env(safe-area-inset-left));
    display: grid; gap: 20px; align-content: start; grid-template-columns: minmax(0, 1fr);
  }
  .dragging { box-shadow: inset 0 0 0 3px var(--go); }
  header { display: flex; align-items: center; gap: 10px; }
  h1 { font-size: 1.375rem; font-weight: 650; letter-spacing: -0.02em; }
  nav { margin-left: auto; gap: 0; }
  nav button { padding: 0 12px; }
  .columns { display: grid; gap: 20px; grid-template-columns: minmax(0, 1fr); }
  @media (min-width: 720px) { .columns { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); } }
  .alert {
    display: flex; gap: 4px 12px; flex-wrap: wrap; align-items: center; justify-content: space-between;
    padding: 12px 16px; border-radius: var(--round); background: var(--card); border: 1px solid var(--bad);
  }
  .update { border-color: var(--go); }
</style>
