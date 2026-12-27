<script lang="ts">
  import { api } from "./api";
  import { bytes } from "./format";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";
  import { asFailure, hop } from "./state.svelte";
  import type { AppInfo } from "./types";

  let { onclose }: { onclose: () => void } = $props();
  let apps = $state<AppInfo[] | null>(null);
  let problem = $state("");
  let search = $state("");
  let chosen = $state<string[]>([]);
  let busy = $state(false);
  const shown = $derived(apps?.filter((a) => a.name.toLowerCase().includes(search.trim().toLowerCase())) ?? []);
  api.apps!.list().then((list) => (apps = list)).catch((e) => (problem = asFailure(e).message));

  async function add() {
    busy = true;
    try {
      hop.add(await api.apps!.pick(chosen));
      onclose();
    } catch (e) {
      problem = asFailure(e).message;
      busy = false;
    }
  }
</script>

<Sheet title="Choose apps" {onclose}>
  <div class="stack">
    {#if problem}<p role="alert">{problem}</p>{/if}
    {#if apps}
      <input bind:value={search} placeholder="Search" aria-label="Search apps" />
      <ul>
        {#each shown as a (a.id)}
          <li>
            <label>
              {#if a.icon}<img src={a.icon} alt="" />{:else}<span class="blank"><Icon name="app" /></span>{/if}
              <span class="name">{a.name}<small class="soft">{a.version}, {bytes(a.size)}</small></span>
              <input type="checkbox" bind:group={chosen} value={a.id} />
            </label>
          </li>
        {:else}<li class="soft">No apps found</li>{/each}
      </ul>
      <p class="soft small">For other Android phones. Some apps are made for one phone model and may not install on another.</p>
      <button class="go" disabled={!chosen.length || busy} onclick={add}>
        {busy ? "Preparing" : hop.aim ? `Send to ${hop.aim.name}` : chosen.length ? `Add ${chosen.length} app${chosen.length === 1 ? "" : "s"}` : "Choose apps"}
      </button>
    {:else if !problem}<p class="soft" role="status">Looking at your apps</p>{/if}
  </div>
</Sheet>

<style>
  ul { list-style: none; margin: 0; padding: 0; max-height: 46vh; overflow-y: auto; }
  label { display: flex; align-items: center; gap: 12px; min-height: 60px; }
  img, .blank { width: 44px; height: 44px; border-radius: 10px; flex: none; }
  .blank { background: var(--tint); color: var(--go); display: grid; place-items: center; }
  .name { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  small { display: block; font-size: 0.875rem; }
</style>
