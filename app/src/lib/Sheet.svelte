<script lang="ts">
  import type { Snippet } from "svelte";
  let { title, onclose, children }: { title: string; onclose?: () => void; children: Snippet } = $props();
  const open = (d: Element) => (d as HTMLDialogElement).showModal();
</script>

<!-- Without onclose this is a question, and Escape must not dismiss it unanswered. -->
<dialog {@attach open} aria-label={title} onclose={() => onclose?.()} oncancel={(e) => { if (!onclose) e.preventDefault(); }}>
  <div class="head">
    <h2>{title}</h2>
    {#if onclose}<button class="plain" onclick={onclose}>Close</button>{/if}
  </div>
  {@render children()}
</dialog>

<style>
  dialog {
    border: 1px solid var(--line); border-radius: 22px; background: var(--paper); color: inherit;
    width: min(480px, calc(100vw - 24px)); max-height: calc(100dvh - 32px); padding: 20px 24px 24px; overflow-y: auto;
  }
  dialog::backdrop { background: rgb(6 18 13 / 0.5); }
  .head { display: flex; justify-content: space-between; align-items: center; min-height: 44px; margin-bottom: 8px; }
  .head button { margin-right: -12px; }
  h2 { font-size: 1.25rem; letter-spacing: -0.01em; }
</style>
