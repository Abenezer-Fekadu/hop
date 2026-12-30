<script lang="ts">
  import { slide } from "svelte/transition";
  import { api } from "./api";
  import Hero from "./Hero.svelte";
  import Icon from "./Icon.svelte";
  import { baseName } from "./kinds";
  import SavedDevice from "./SavedDevice.svelte";
  import Segments from "./Segments.svelte";
  import DeviceIcon from "./DeviceIcon.svelte";
  import type { IconName } from "./icons";
  import { quick } from "./motion";
  import { asFailure, hop, type Section } from "./state.svelte";
  import ThemeCard from "./ThemeCard.svelte";
  import Switch from "./Switch.svelte";
  import { blends, plain, theme } from "./theme.svelte";
  import type { Settings } from "./types";

  let { s }: { s: Settings } = $props();
  let looking = $state("");
  const phone = $derived(hop.platform === "android");

  const status = $derived.by(() => {
    const u = hop.update;
    if (!u) return "";
    return u.phase === "downloading" ? `Getting ${u.version}, ${u.percent}%` : `${u.version} is ready. Your settings stay.`;
  });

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
      looking = (await hop.checkUpdate()) ? "" : "This is the newest version";
    } catch (e) {
      looking = asFailure(e).message;
    }
  }

  const titles: Record<Section, string> = {
    device: "This device", look: "Appearance", receiving: "Receiving", connection: "Connection",
    devices: "Saved devices", history: "History", updates: "Updates",
  };
  const capital = (w: string) => w[0]!.toUpperCase() + w.slice(1);
  /** What each page holds now, so most questions need no visit. */
  const groups = $derived<{ to: Section; icon: IconName | null; now: string }[][]>([
    [
      { to: "device", icon: null, now: s.device_name },
      { to: "look", icon: "palette", now: `${capital(theme.accent)}, ${{ system: "automatic", light: "light", dark: "dark", black: "black" }[theme.mode]}` },
    ],
    [
      { to: "receiving", icon: "download", now: `Into ${baseName(s.download_dir)}${s.auto_accept_trusted ? ", trusted devices without asking" : ""}` },
      { to: "connection", icon: "wifi", now: `${s.discoverable ? "Visible nearby" : "Hidden"}, ${s.internet ? "works over the internet" : "this network only"}` },
      { to: "devices", icon: "star", now: hop.known.length ? `${hop.known.length} saved` : "None yet" },
    ],
    [
      { to: "history", icon: "history", now: s.keep_history ? "Kept on this device" : "Off" },
      { to: "updates", icon: "refresh", now: status || `Version ${hop.version}` },
    ],
  ]);
</script>

{#snippet rowOf(title: string, now: string, act: () => void, icon: IconName | null)}
  <button class="go-to" onclick={act}>
    <span class="mark">{#if icon}<Icon name={icon} />{:else}<DeviceIcon platform={hop.kind} size={24} />{/if}</span>
    <span class="what"><strong>{title}</strong><small class="soft">{now}</small></span>
    <Icon name="next" size={18} />
  </button>
{/snippet}

{#if !hop.section}
  <div class="page">
    <Hero title="Settings">
      <p>{s.device_name}, Hop {hop.version}</p>
      {#snippet scene()}<span class="stamp"><Icon name="settings" size={28} /></span>{/snippet}
    </Hero>
    {#each groups as group, i (i)}
      <div class="group">
        {#each group as g (g.to)}{@render rowOf(titles[g.to], g.now, () => (hop.section = g.to), g.icon)}{/each}
        {#if i === groups.length - 1}{@render rowOf("Fix a problem", "Checks the connection and more", () => (hop.sheet = "trouble"), "help")}{/if}
      </div>
    {/each}
  </div>
{:else}
  <div class="page">
    <header><button class="plain icon" onclick={() => (hop.section = null)} aria-label="Back to settings"><Icon name="back" /></button><h1>{titles[hop.section]}</h1></header>
    <section>
      {#if hop.section === "device"}
        <label for="name">Name others see</label>
        <input id="name" value={s.device_name} maxlength="60" onchange={rename} />
        <div class="line">
          <span>Address<small class="soft select">{hop.addresses.join(", ") || "Not connected"}</small></span>
          <button onclick={() => (hop.sheet = "code")}>Show my code</button>
        </div>
      {:else if hop.section === "receiving"}
        <div class="line">
          <span>Save files to<small class="soft select">{s.download_dir}</small></span>
          {#if hop.folders}<button onclick={folder}>Change</button>{/if}
        </div>
        <Switch label="Accept from trusted devices without asking" on={s.auto_accept_trusted} onchange={(on) => hop.change({ auto_accept_trusted: on })} />
        {#if phone}
          <Switch label="Keep receiving in the background" hint={hop.tv ? "TVs show no requests, so turn on the setting above as well." : "Shows a permanent notification and uses some battery."} on={s.background} onchange={(on) => hop.change({ background: on })} />
        {/if}
      {:else if hop.section === "connection"}
        <Switch label="Visible to nearby devices" hint="Off, others need your Hop code." on={s.discoverable} onchange={(on) => hop.change({ discoverable: on })} />
        <Switch label="Connect beyond this network" hint="May use a relay, which can't read what you send." on={s.internet} onchange={(on) => hop.change({ internet: on })} />
      {:else if hop.section === "devices"}
        {#if hop.known.length}
          <p class="soft small">Favorites stay at the top of the Send screen, even when they aren't nearby.</p>
          <ul>{#each hop.known as d (d.id)}<SavedDevice {d} />{/each}</ul>
        {:else}<p class="soft">Devices you share with are saved here.</p>{/if}
      {:else if hop.section === "history"}
        <Switch label="Keep a history" hint="Stays on this device. The words of messages are never saved." on={s.keep_history} onchange={(on) => hop.change({ keep_history: on })} />
        {#if hop.history.some((h) => !h.pinned)}
          <div class="line"><span>Clear history<small class="soft">Keeps pinned entries and all files.</small></span><button onclick={() => hop.edit(() => api.clearHistory(null))}>Clear</button></div>
        {/if}
      {:else if hop.section === "updates"}
        <Switch label="Download updates automatically" hint="You choose when to install them." on={s.auto_update} onchange={(on) => hop.change({ auto_update: on })} />
        <div class="line"><span>Version {hop.version}<small class="soft" role="status">{status || looking}</small></span>
          {#if hop.update?.phase === "ready" || hop.update?.phase === "installing"}
            <button class="go" disabled={hop.update.phase === "installing"} onclick={() => hop.installUpdate()}>{hop.update.phase === "installing" ? "Updating" : "Update"}</button>
          {:else}<button disabled={!!hop.update} onclick={look}>Check now</button>{/if}
        </div>
      {:else if hop.section === "look"}
        <Segments label="Brightness" options={[["system", "Auto"], ["light", "Light"], ["dark", "Dark"], ["black", "Black"]]} value={theme.mode} onchange={(mode) => { theme.set({ mode }); void hop.change({ mode }); }} />
        {#if theme.mode === "black"}<p class="soft small" transition:slide={quick()}>Saves battery on phones with an OLED screen.</p>{/if}
        {#each [["Two colors", blends], ["One color", plain]] as const as [name, list] (name)}
          <h3>{name}</h3>
          <div class="themes" role="group" aria-label={name}>
            {#each list as accent (accent)}
              <ThemeCard {accent} on={theme.accent === accent} onclick={() => { theme.set({ accent }); void hop.change({ accent }); }} />
            {/each}
          </div>
        {/each}
      {/if}
    </section>
  </div>
{/if}

<style>
  section { background: var(--card); border-radius: 22px; padding: 16px 18px; display: grid; gap: 10px; grid-template-columns: minmax(0, 1fr); }
  .line { display: flex; align-items: center; gap: 12px; min-height: 48px; }
  .line > span { flex: 1; min-width: 0; }
  small { display: block; font-size: 0.875rem; overflow-wrap: anywhere; }
  ul { list-style: none; margin: 0; padding: 0; }
  h3 { margin: 10px 0 0; font-size: 0.9375rem; font-weight: 600; }
  .themes { display: grid; grid-template-columns: repeat(auto-fill, minmax(98px, 1fr)); gap: 10px; }
  header { display: flex; align-items: center; gap: 4px; margin-left: -8px; }
  .group { background: var(--card); border-radius: 22px; padding: 6px; display: grid; grid-template-columns: minmax(0, 1fr); }
  .go-to { display: flex; align-items: center; justify-content: flex-start; gap: 14px; min-height: 64px; padding: 8px 14px 8px 10px; border: 0; background: none; border-radius: 17px; text-align: left; color: var(--soft); white-space: normal; }
  .go-to:hover { background: var(--tint); }
  .mark { width: 44px; height: 44px; border-radius: 14px; flex: none; display: grid; place-items: center; color: #fff; background: linear-gradient(150deg, var(--deep), var(--deeper)); }
  .what { flex: 1; min-width: 0; color: var(--ink); }
  strong { font-weight: 600; }
</style>
