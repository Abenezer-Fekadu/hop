<script lang="ts">
  import { icons, type IconName } from "./icons";
  let { name, size = 24, filled = false }: { name: IconName; size?: number; filled?: boolean } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} fill={filled ? "currentColor" : "none"} stroke="currentColor"
  stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={icons[name]} /></svg>

<style>
  svg { flex: none; display: block; }
</style>
