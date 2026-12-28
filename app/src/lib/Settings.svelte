<script lang="ts">
  import { api } from "./api";
  import Hero from "./Hero.svelte";
  import Icon from "./Icon.svelte";
  import SavedDevice from "./SavedDevice.svelte";
  import Segments from "./Segments.svelte";
  import { asFailure, hop } from "./state.svelte";
  import Switch from "./Switch.svelte";
  import { accents, theme } from "./theme.svelte";
  import type { Settings } from "./types";

  let { s }: { s: Settings } = $props();
  let looking = $state("");
  const phone = $derived(hop.platform === "android");

  function rename(e: Event & { currentTarget: HTMLInputElement }) {
    const name = e.currentTarget.value.trim();
    if (name) void hop.change({ device_name: name });
    else e.currentTarget.value = s.device_name;
  }
  const folder = () =>
    hop.try(async () => {
      const dir = await api.chooseFolder();
      if (dir) await hop.change({ download_dir: dir });
    });
  async function look() {
    looking = "Checking";
    try {
      looking = (await hop.checkUpdate()) ? "Ready to install, above" : "This is the newest version";
    } catch (e) {
      looking = asFailure(e).message;
    }
  }
</script>

<div class="page">
  <Hero title="Settings">
    <p>{s.device_name}, Hop {hop.version}</p>
    {#snippet scene()}<span class="stamp"><Icon name="settings" size={28} /></span>{/snippet}
  </Hero>

  {#if hop.update}
    <section class="update" aria-live="polite">
      <div class="line">
        {#if hop.update.phase === "downloading"}
          <span>Downloading Hop {hop.update.version}, {hop.update.percent}%</span>
        {:else}
          <span>Hop {hop.update.version} is ready<small class="soft">Takes a few seconds. Your settings stay.</small></span>
          <button class="go" disabled={hop.update.phase === "installing"} onclick={() => hop.installUpdate()}>
            {hop.update.phase === "installing" ? "Installing" : phone ? "Install" : "Restart to update"}
          </button>
        {/if}
      </div>
    </section>
  {/if}

  <section>
    <h2>This device</h2>
    <label for="name">Name others see</label>
    <input id="name" value={s.device_name} maxlength="60" onchange={rename} />
    <div class="line">
      <span>Address<small class="soft select">{hop.addresses.join(", ") || "Not connected"}</small></span>
      <button onclick={() => (hop.sheet = "code")}>Show my code</button>
    </div>
  </section>

  <section>
    <h2>Appearance</h2>
    <Segments label="Brightness" options={[["system", "Automatic"], ["light", "Light"], ["dark", "Dark"]]} value={theme.mode} onchange={(mode) => { theme.set({ mode }); void hop.change({ mode }); }} />
    <div class="colours" role="group" aria-label="Color">
      {#each accents as a (a)}
        <button class={["colour", a]} aria-pressed={theme.accent === a} onclick={() => { theme.set({ accent: a }); void hop.change({ accent: a }); }}><i></i>{a}</button>
      {/each}
    </div>
  </section>

  <section>
    <h2>Receiving</h2>
    <div class="line">
      <span>Save files to<small class="soft select">{s.download_dir}</small></span>
      <button onclick={folder}>Change</button>
    </div>
    <Switch label="Accept from trusted devices without asking" on={s.auto_accept_trusted} onchange={(on) => hop.change({ auto_accept_trusted: on })} />
    {#if phone}
      <Switch label="Keep receiving in the background" hint="Shows a permanent notification and uses some battery." on={s.background} onchange={(on) => hop.change({ background: on })} />
    {/if}
  </section>

  <section>
    <h2>Connection</h2>
    <Switch label="Visible to nearby devices" hint="Off, others need your Hop code." on={s.discoverable} onchange={(on) => hop.change({ discoverable: on })} />
    <Switch label="Connect beyond this network" hint="May use a relay, which can't read what you send." on={s.internet} onchange={(on) => hop.change({ internet: on })} />
    <div class="line"><span>Something not working?</span><button onclick={() => (hop.sheet = "trouble")}>Fix a problem</button></div>
  </section>

  <section>
    <h2>Saved devices</h2>
    {#if hop.known.length}
      <p class="soft small">Favorites stay at the top of the Send screen, even when they aren't nearby.</p>
      <ul>{#each hop.known as d (d.id)}<SavedDevice {d} />{/each}</ul>
    {:else}<p class="soft">Devices you share with are saved here.</p>{/if}
  </section>

  <section>
    <h2>History</h2>
    <Switch label="Keep a history" hint="Stays on this device. The words of messages are never saved." on={s.keep_history} onchange={(on) => hop.change({ keep_history: on })} />
    {#if hop.history.some((h) => !h.pinned)}
      <div class="line"><span>Clear history<small class="soft">Keeps pinned entries and all files.</small></span><button onclick={() => hop.edit(() => api.clearHistory(null))}>Clear</button></div>
    {/if}
  </section>

  <section>
    <h2>Updates</h2>
    <Switch label="Download updates automatically" hint="You choose when to install them." on={s.auto_update} onchange={(on) => hop.change({ auto_update: on })} />
    <div class="line"><span>Version {hop.version}<small class="soft" role="status">{looking}</small></span><button onclick={look}>Check now</button></div>
  </section>
</div>

<style>
  section { background: var(--card); border-radius: 22px; padding: 16px 18px; display: grid; gap: 10px; grid-template-columns: minmax(0, 1fr); }
  .update { background: var(--tint); }
  .line { display: flex; align-items: center; gap: 12px; min-height: 48px; }
  .line > span { flex: 1; min-width: 0; }
  small { display: block; font-size: 0.875rem; overflow-wrap: anywhere; }
  ul { list-style: none; margin: 0; padding: 0; }
  .colours { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 8px; }
  @media (max-width: 560px) { .colours { grid-template-columns: repeat(auto-fill, minmax(88px, 1fr)); } }
  .colour { display: grid; justify-items: center; gap: 6px; padding: 12px 4px 10px; text-transform: capitalize; }
  .colour[aria-pressed="true"] { border-color: var(--go); background: var(--tint); }
  i { width: 32px; height: 32px; border-radius: 50%; background: linear-gradient(135deg, var(--a) 50%, var(--b) 50%); }
  .forest { --a: #14734a; --b: #63d69c; }
  .ocean { --a: #14629c; --b: #6dbbf0; }
  .plum { --a: #8a3a8c; --b: #e39ee5; }
  .clay { --a: #a8481c; --b: #f5a274; }
  .teal { --a: #0b6e75; --b: #5fd3dc; }
  .indigo { --a: #4a4fc4; --b: #a9adff; }
  .rose { --a: #b32d5b; --b: #ff9dbb; }
  .cherry { --a: #b3261e; --b: #ff9f97; }
  .amber { --a: #855800; --b: #f0c04a; }
  .graphite { --a: #46505a; --b: #c2ccd6; }
</style>
