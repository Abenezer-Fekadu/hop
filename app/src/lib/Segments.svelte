<script lang="ts" generics="T extends string">
  let { label, options, value, onchange }: {
    label: string; options: readonly (readonly [T, string])[]; value: T; onchange: (value: T) => void;
  } = $props();
</script>

<div class="segments" role="group" aria-label={label}>
  {#each options as [key, name] (key)}
    <button aria-pressed={value === key} onclick={() => onchange(key)}>{name}</button>
  {/each}
</div>

<style>
  .segments { display: flex; padding: 4px; gap: 4px; border-radius: 14px; background: var(--tint); }
  button { flex: 1; min-height: 40px; border-radius: 10px; border-color: transparent; background: none; padding: 0 10px; }
  button[aria-pressed="true"] { background: var(--go); color: var(--on-go); }
</style>
