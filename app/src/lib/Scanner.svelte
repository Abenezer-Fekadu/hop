<script lang="ts" module>
  import { api } from "./api";
  import { hop } from "./state.svelte";

  export const scanAndSend = () =>
    hop.try(async () => {
      try {
        const code = await api.scan(new Promise((r) => (hop.stopScan = r)));
        if (code) sendToCode(code);
      } finally {
        hop.stopScan = null;
      }
    });

  /** Sends what is ready, or asks for something to send. */
  export function sendToCode(code: string) {
    if (hop.tray.length) return void hop.send(code, null);
    hop.aim = { id: code, name: "the scanned device", platform: "", trusted: false, favorite: false, away: false };
    hop.sheet = "what";
  }
</script>

{#if hop.stopScan}
  <div class="scanner">
    <p>Point the camera at the other device's Hop code</p>
    <div class="frame"></div>
    <button onclick={() => hop.stopScan?.()}>Cancel</button>
  </div>
{/if}

<style>
  /* app.css hides everything else while the camera shows through. */
  .scanner {
    position: fixed; inset: 0; z-index: 2; padding: 24px;
    display: flex; flex-direction: column; align-items: center; justify-content: space-between; text-align: center;
  }
  /* Until the camera has started, there is nothing to look through. */
  :global(:root:not(.scanning)) .scanner { background: var(--paper); }
  p { background: var(--paper); border-radius: 12px; padding: 10px 16px; }
  .frame { width: min(70vw, 300px); aspect-ratio: 1; border: 4px solid var(--dot); border-radius: 28px; }
</style>
