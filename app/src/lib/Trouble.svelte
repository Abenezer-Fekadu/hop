<script lang="ts">
  import { api } from "./api";
  import Sheet from "./Sheet.svelte";
  import { asFailure } from "./state.svelte";
  import type { Check } from "./types";

  let { onclose, oncode }: { onclose: () => void; oncode: () => void } = $props();
  let checks = $state<Check[] | null>(null);
  let report = $state("");
  let problem = $state("");
  let copied = $state(false);
  const label = { ok: "Good", warn: "Look", fail: "Broken", skipped: "Off" };

  async function run() {
    checks = null;
    problem = "";
    try {
      ({ checks, report } = await api.checks());
    } catch (e) {
      const f = asFailure(e);
      problem = `${f.message}. ${f.hint}`;
    }
  }
  async function copy() {
    await navigator.clipboard.writeText(report);
    copied = true;
  }
  void run();
</script>

<Sheet title="Fix a problem" {onclose}>
  <div class="stack">
    {#if checks}
      <ul>
        {#each checks as c (c.name)}
          <li>
            <span class="tag {c.status}">{label[c.status]}</span>
            <div><strong>{c.name}</strong><p class="soft small">{c.summary}</p>{#if c.fix}<p class="small">{c.fix}</p>{/if}</div>
          </li>
        {/each}
      </ul>
      <div class="row">
        <button onclick={run}>Check again</button>
        <button onclick={copy}>{copied ? "Report copied" : "Copy report"}</button>
      </div>
    {:else if problem}
      <p role="alert">{problem}</p><button onclick={run}>Check again</button>
    {:else}
      <p class="soft" role="status">Checking storage, network, relay and speed. This takes up to ten seconds.</p>
    {/if}
    <h2>Other ways to connect</h2>
    <ol>
      <li><button onclick={oncode}>Use a Hop code</button><p class="soft small">Works when the nearby list is empty.</p></li>
      <li><strong>Phone hotspot</strong><p class="soft small">Connect one device to the other's hotspot. It avoids Wi-Fi that blocks devices from each other, and uses no mobile data for direct transfers.</p></li>
      <li><strong>Connect beyond this network</strong><p class="soft small">Turn it on in Settings if the devices are in different places, then use a Hop code.</p></li>
    </ol>
  </div>
</Sheet>

<style>
  ul, ol { margin: 0; padding: 0; display: grid; gap: 14px; }
  ul { list-style: none; }
  ol { padding-left: 20px; }
  ul li { display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 8px; }
  .tag { font-weight: 600; }
  .ok { color: var(--go); }
  .warn { color: var(--warn); }
  .fail { color: var(--bad); }
  .skipped { color: var(--soft); }
</style>
