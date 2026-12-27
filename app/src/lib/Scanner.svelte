<script lang="ts" module>
  import { api } from "./api";

  let stop = $state<(() => void) | null>(null);

  /** Resolves with the code, or null if the user went back. */
  export async function scanCode(): Promise<string | null> {
    try {
      return await api.scan!(new Promise((r) => (stop = r)));
    } finally {
      stop = null;
    }
  }
</script>

{#if stop}
  <div class="scanner">
    <p>Point the camera at the other device's Hop code</p>
    <div class="frame"></div>
    <button onclick={stop}>Cancel</button>
  </div>
{/if}

<style>
  /* app.css hides everything else while the camera shows through. */
  .scanner {
    position: fixed; inset: 0; z-index: 1; padding: 24px;
    display: flex; flex-direction: column; align-items: center; justify-content: space-between; text-align: center;
  }
  p { background: var(--paper); border-radius: 12px; padding: 10px 16px; }
  .frame { width: min(70vw, 300px); aspect-ratio: 1; border: 4px solid var(--dot); border-radius: 28px; }
</style>
