<script lang="ts">
  import { api } from "./api";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { hop } from "./state.svelte";

  const open = (name: "text" | "apps") => () => (hop.sheet = name);
  const tiles: { icon: IconName; label: string; act: () => void }[] = [
    { icon: "photo", label: "Photos", act: () => hop.pick("media") },
    { icon: "file", label: "Files", act: () => hop.pick("files") },
    ...(api.apps ? [{ icon: "app" as const, label: "Apps", act: open("apps") }] : []),
    { icon: "folder", label: "Folder", act: () => hop.pick("folder") },
    { icon: "music", label: "Music", act: () => hop.pick("audio") },
    { icon: "text", label: "Text", act: open("text") },
  ];
</script>

<div class="tiles" style:--columns={tiles.length > 5 ? 3 : tiles.length}>
  {#each tiles as t (t.label)}
    <button onclick={t.act}><span><Icon name={t.icon} size={26} /></span>{t.label}</button>
  {/each}
</div>

<style>
  .tiles { display: grid; gap: 10px; grid-template-columns: repeat(var(--columns), minmax(0, 1fr)); }
  button {
    min-height: 92px; padding: 10px 4px; border-radius: var(--round); display: grid; place-items: center; align-content: center; gap: 8px;
  }
  span { color: var(--go); transition: transform 0.22s cubic-bezier(0.3, 1.6, 0.6, 1); }
  @media (hover: hover) {
    button:hover { border-color: var(--go); background: var(--tint); }
    button:hover span { transform: translateY(-3px); }
  }
  @media (max-width: 420px) { .tiles { --columns: 3 !important; } }
</style>
