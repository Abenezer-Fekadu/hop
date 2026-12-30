<script lang="ts">
  let { platform, size = 28 }: { platform: string; size?: number } = $props();
  const phone = $derived(platform === "android" || platform === "ios");
</script>

<svg viewBox="0 0 28 28" width={size} height={size} fill="none" stroke="currentColor" stroke-width="1.8"
  stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  {#if phone}
    <rect x="8" y="3" width="12" height="22" rx="3" /><path d="M12.5 21.5h3" />
  {:else if platform === "androidtv"}
    <rect x="3" y="5" width="22" height="14" rx="2" /><path d="M9.5 23.5h9" />
  {:else}
    <rect x="5" y="6" width="18" height="12" rx="2" /><path d="M2.5 22h23" />
  {/if}
</svg>
