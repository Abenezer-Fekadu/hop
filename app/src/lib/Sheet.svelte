<script lang="ts">
  import type { Snippet } from "svelte";
  import { fly } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { rise } from "./motion";
  let { title, onclose, children }: { title: string; onclose?: () => void; children: Snippet } = $props();
  const open = (d: Element) => (d as HTMLDialogElement).showModal();
</script>

<!-- Without onclose this is a question, and Escape must not dismiss it unanswered. -->
<dialog {@attach open} aria-label={title} transition:fly={rise(40)}
  onclose={() => onclose?.()} oncancel={(e) => { if (!onclose) e.preventDefault(); }}
  onclick={(e) => { if (e.target === e.currentTarget) onclose?.(); }}>
  <div class="body">
    <div class="head">
      <h2>{title}</h2>
      {#if onclose}<button class="plain icon" onclick={onclose} aria-label="Close"><Icon name="close" size={20} /></button>{/if}
    </div>
    {@render children()}
  </div>
</dialog>

<style>
  dialog {
    border: 1px solid var(--line); border-radius: 24px; background: var(--paper); color: inherit; padding: 0;
    width: min(480px, calc(100vw - 24px)); max-height: calc(100vh - 32px); max-height: calc(100dvh - 32px); overflow-y: auto;
  }
  .body { padding: 18px 22px 22px; }
  dialog::backdrop { background: rgb(6 12 16 / 0.5); animation: dim 0.2s ease-out; }
  @keyframes dim { from { opacity: 0; } }
  /* On phones it rises from the bottom, within reach of the thumb. */
  @media (max-width: 560px) {
    dialog { width: 100vw; max-width: 100vw; margin: auto 0 0; border-radius: 26px 26px 0 0; border-width: 1px 0 0; }
  }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; min-height: 44px; margin-bottom: 10px; }
  .head button { margin-right: -10px; }
  h2 { font-size: 1.25rem; letter-spacing: -0.01em; overflow-wrap: anywhere; min-width: 0; }
</style>
