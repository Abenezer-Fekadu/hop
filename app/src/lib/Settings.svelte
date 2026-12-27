<script lang="ts">
  import { api } from "./api";
  import Sheet from "./Sheet.svelte";
  import { asFailure, hop } from "./state.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let s = $state({ ...hop.settings! });
  let busy = $state(false);
  let problem = $state("");
  let looking = $state("");
  const phone = hop.platform === "android";

  async function save() {
    busy = true;
    try {
      await api.saveSettings($state.snapshot(s));
      await hop.refresh();
      onclose();
    } catch (e) {
      problem = asFailure(e).message;
    }
    busy = false;
  }
  async function folder() {
    const [dir] = await api.pick(true);
    if (dir?.kind === "path") s.download_dir = dir.path;
  }
  async function look() {
    looking = "Checking";
    try {
      looking = (await hop.checkUpdate()) ? "Ready to install on the main screen" : "This is the newest version";
    } catch (e) {
      looking = asFailure(e).message;
    }
  }
  async function forget(id: string) {
    await api.forget(id);
    await hop.refresh();
  }
</script>

<Sheet title="Settings" {onclose}>
  <div class="stack">
    <label for="name">This device's name</label>
    <input id="name" bind:value={s.device_name} maxlength="60" />
    <div>
      <span>Save files to</span>
      <div class="folder"><span class="soft small">{s.download_dir}</span>{#if !phone}<button onclick={folder}>Change</button>{/if}</div>
    </div>
    <label class="option"><input type="checkbox" bind:checked={s.discoverable} />
      <span>Visible to nearby devices<br /><small class="soft">Off, others need your Hop code.</small></span></label>
    <label class="option"><input type="checkbox" bind:checked={s.internet} />
      <span>Connect beyond this network<br /><small class="soft">May use a relay, which can't read what you send. Off, Hop never leaves your network.</small></span></label>
    <label class="option"><input type="checkbox" bind:checked={s.auto_accept_trusted} />
      <span>Accept from trusted devices without asking</span></label>
    {#if phone}
      <label class="option"><input type="checkbox" bind:checked={s.background} />
        <span>Keep receiving in the background<br /><small class="soft">Shows a permanent notification and uses some battery. Off, Hop receives while it is open.</small></span></label>
    {/if}
    <label class="option"><input type="checkbox" bind:checked={s.auto_update} />
      <span>Download updates automatically<br /><small class="soft">You choose when to install them.</small></span></label>
    <div class="folder"><span>Version {hop.version}{looking ? `. ${looking}` : ""}</span><button onclick={look}>Check now</button></div>
    {#if hop.trusted.length}
      <h2>Trusted devices</h2>
      {#each hop.trusted as d (d.id)}
        <div class="folder"><span>{d.name}</span><button class="plain" onclick={() => forget(d.id)}>Remove</button></div>
      {/each}
    {/if}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <p class="soft small">Saving restarts the connection and stops any running transfer.</p>
    <button class="go" onclick={save} disabled={busy || !s.device_name.trim()}>Save</button>
  </div>
</Sheet>

<style>
  .folder { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .folder span { overflow-wrap: anywhere; }
  .option { display: flex; gap: 12px; align-items: start; }
  small { font-size: 0.875rem; }
  .problem { color: var(--bad); }
</style>
