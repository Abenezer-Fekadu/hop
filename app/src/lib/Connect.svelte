<script lang="ts">
  import { api } from "./api";
  import { scanAndSend, sendToCode } from "./Scanner.svelte";
  import Sheet from "./Sheet.svelte";
  import { asFailure, hop } from "./state.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let mine = $state<{ text: string; svg: string } | null>(null);
  let failed = $state("");
  let theirs = $state("");
  let copied = $state(false);
  api.code().then((c) => (mine = c)).catch((e) => (failed = asFailure(e).message));

  function send(e: SubmitEvent) {
    e.preventDefault();
    onclose();
    sendToCode(theirs);
  }
  function scan() {
    // The dialog would cover the camera.
    void scanAndSend();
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
      {#if !hop.tv}<button onclick={copy}>{copied ? "Copied" : "Copy my code"}</button>{/if}
    {:else}<p class="soft">{failed || "Making your code"}</p>{/if}
    {#if hop.camera}
      <div class="stack to">
        <h2>To send, scan their code</h2>
        <button class="go" onclick={scan}>Scan with the camera</button>
      </div>
    {/if}
    <form class="stack to" onsubmit={send}>
      <label for="theirs"><h2>{hop.camera ? "Or paste it" : "To send, paste their code"}</h2></label>
      <input id="theirs" bind:value={theirs} placeholder="hop1…" autocomplete="off" spellcheck="false" />
      <button class={{ go: !hop.camera }} disabled={!theirs.trim()}>{hop.tray.length ? "Send" : "Choose what to send"}</button>
    </form>
  </div>
</Sheet>

<style>
  .qr { width: 220px; height: 220px; justify-self: center; border-radius: 12px; background: #fff; }
  .to { border-top: 1px solid var(--line); padding-top: 16px; margin-top: 4px; }
</style>
