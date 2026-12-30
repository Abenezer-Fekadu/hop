<script lang="ts">
  import { flip } from "svelte/animate";
  import { scale } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { itemView } from "./kinds";
  import { grow, move } from "./motion";
  import { hop } from "./state.svelte";
  import TypeTiles from "./TypeTiles.svelte";

  const touch = matchMedia("(pointer: coarse)").matches;

  function paste(e: ClipboardEvent) {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    const got = e.clipboardData?.getData("text");
    if (got) hop.add([{ kind: "text", text: got }]);
  }
</script>

<svelte:window onpaste={paste} />

<section aria-label="What to send">
  <h2>What to send</h2>
  <TypeTiles />
  {#if hop.tray.length}
    <ul>
      {#each hop.tray as item, i (item)}
        {@const v = itemView(item)}
        <li in:scale={grow()} out:scale={grow()} animate:flip={move()}>
          <span class="picture">{#if v.thumb}<img src={v.thumb} alt="" />{:else}<Icon name={v.icon} />{/if}</span>
          <span class="what"><span class="name">{v.name}</span><span class="soft small label">{v.label}</span></span>
          <button class="plain icon" onclick={() => hop.tray.splice(i, 1)} aria-label="Remove {v.name}"><Icon name="close" size={18} /></button>
        </li>
      {/each}
    </ul>
    {#if hop.tray.length > 1}<button class="plain small all" onclick={() => (hop.tray = [])}>Remove all {hop.tray.length}</button>{/if}
  {:else if !touch && hop.platform !== "android"}
    <p class="soft small">Or drop files anywhere in this window, or paste text or a link.</p>
  {/if}
</section>

<style>
  section { display: grid; gap: 12px; align-content: start; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; max-height: 300px; overflow: hidden auto; }
  li {
    display: flex; align-items: center; gap: 12px; padding: 6px 4px 6px 6px;
    background: var(--card); border-radius: 14px;
  }
  .picture {
    width: 44px; height: 44px; border-radius: 10px; background: var(--tint); color: var(--go);
    display: grid; place-items: center; overflow: hidden; flex: none;
  }
  img { width: 100%; height: 100%; object-fit: cover; }
  .what { flex: 1; min-width: 0; display: grid; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .label::first-letter { text-transform: uppercase; }
  .all { justify-self: start; }
</style>
