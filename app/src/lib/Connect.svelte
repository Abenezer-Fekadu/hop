<script lang="ts">
  import { api } from "./api";
  import Sheet from "./Sheet.svelte";
  import { asFailure, hop } from "./state.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let mine = $state<{ text: string; svg: string } | null>(null);
  let failed = $state("");
  let theirs = $state("");
  let copied = $state(false);
  api.code().then((c) => (mine = c)).catch((e) => (failed = asFailure(e).message));

  async function send(e: SubmitEvent) {
    e.preventDefault();
    await hop.send(theirs, null);
    onclose();
  }
  async function copy() {
    await navigator.clipboard.writeText(mine!.text);
    copied = true;
  }
</script>

<Sheet title="Connect with a Hop code" {onclose}>
  <div class="stack">
    <h2>To receive, share your code</h2>
    {#if mine}
      <img class="qr" alt="Your Hop code as a QR code" src="data:image/svg+xml,{encodeURIComponent(mine.svg)}" />
      <button onclick={copy}>{copied ? "Copied" : "Copy my code"}</button>
    {:else}<p class="soft">{failed || "Making your code"}</p>{/if}
    <form class="stack" onsubmit={send}>
      <label for="theirs"><h2>To send, paste their code</h2></label>
      <input id="theirs" bind:value={theirs} placeholder="hop1…" autocomplete="off" spellcheck="false" />
      <button class="go" disabled={!theirs.trim() || !hop.tray.length}>Send</button>
      {#if !hop.tray.length}<p class="soft small">Close this and add something to send first.</p>{/if}
    </form>
  </div>
</Sheet>

<style>
  .qr { width: 220px; height: 220px; justify-self: center; border-radius: 12px; background: #fff; }
  form { border-top: 1px solid var(--line); padding-top: 16px; margin-top: 4px; }
</style>
