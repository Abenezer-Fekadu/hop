<script lang="ts">
  import Icon from "./Icon.svelte";
  import { theme, type Accent } from "./theme.svelte";
  let { accent, on, onclick }: { accent: Accent; on: boolean; onclick: () => void } = $props();
</script>

<!-- A small Hop in the theme's own colors. -->
<button aria-pressed={on} {onclick} data-accent={accent} data-shade={theme.dark ? "dark" : "light"} data-black={theme.mode === "black" ? "" : undefined}>
  <svg viewBox="0 0 96 50" aria-hidden="true">
    <path d="M22 41C32 8 64 8 74 41" fill="none" stroke="#fff" stroke-opacity="0.9" stroke-width="3" stroke-linecap="round" />
    <circle cx="48" cy="16" r="8" fill="var(--dot)" />
  </svg>
  <span>{accent}{#if on}<Icon name="check" size={16} />{/if}</span>
</button>

<style>
  button { display: grid; gap: 0; padding: 5px 5px 0; border-radius: 18px; border: 2px solid var(--line); background: var(--paper); color: var(--ink); text-transform: capitalize; font-size: 0.875rem; }
  button[aria-pressed="true"] { border-color: var(--go); }
  svg:first-child { display: block; width: 100%; border-radius: 12px; background: radial-gradient(120% 150% at 100% 100%, var(--deep), var(--deeper)); }
  span { display: flex; align-items: center; justify-content: center; gap: 4px; min-height: 34px; }
</style>
