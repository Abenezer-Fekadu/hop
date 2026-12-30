<script lang="ts">
  import { api } from "./api";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { hop } from "./state.svelte";

  const open = (name: "text" | "apps") => () => (hop.sheet = name);
  // Many TVs have nothing to choose files with.
  const tiles: { icon: IconName; label: string; act: () => void }[] = $derived([
    ...(hop.files ? [
      { icon: "photo" as const, label: "Photos", act: () => hop.pick("media") },
      { icon: "file" as const, label: "Files", act: () => hop.pick("files") },
    ] : []),
    ...(api.apps ? [{ icon: "app" as const, label: "Apps", act: open("apps") }] : []),
    ...(hop.folders ? [{ icon: "folder" as const, label: "Folder", act: () => hop.pick("folder") }] : []),
    ...(hop.files ? [{ icon: "music" as const, label: "Music", act: () => hop.pick("audio") }] : []),
    { icon: "text", label: "Text", act: open("text") },
  ]);
</script>

<div class="tiles">
  {#each tiles as t (t.label)}
    <button onclick={t.act}><span><Icon name={t.icon} size={26} /></span>{t.label}</button>
  {/each}
</div>

<style>
  .tiles { display: grid; gap: 10px; grid-template-columns: repeat(3, minmax(0, 1fr)); }
  button {
    min-height: 104px; padding: 10px 4px; border-radius: var(--round); display: grid; place-items: center; align-content: center; gap: 8px;
  }
  span { width: 50px; height: 50px; border-radius: 17px; display: grid; place-items: center; color: #fff; background: linear-gradient(150deg, var(--deep), var(--deeper)); transition: transform 0.22s cubic-bezier(0.3, 1.6, 0.6, 1); }
  @media (hover: hover) {
    button:hover { border-color: var(--go); background: var(--tint); }
    button:hover span { transform: translateY(-4px) rotate(-4deg); }
  }
</style>
