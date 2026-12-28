<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, center = false, quiet = false, scene, children }: {
    title: string;
    /** Something stands in the middle of the arcs. */
    center?: boolean;
    quiet?: boolean;
    scene?: Snippet; children?: Snippet;
  } = $props();
</script>

<!-- The arcs of the sending screen, seen from the device they start at. -->
<header class={["hero", { quiet }]}>
  <div class="sky" aria-hidden="true">
    {#each [1, 2, 3, 4, 5] as n (n)}<i class="arc" style:--n={n}></i>{/each}
    {#if center && !quiet}<i class="pulse"></i><i class="pulse late"></i>{/if}
    {@render scene?.()}
  </div>
  <div class="words">
    <h1>{title}</h1>
    {@render children?.()}
  </div>
</header>

<style>
  .hero {
    position: relative; overflow: hidden; color: #fff; border-radius: 28px; padding: 20px 22px; min-height: 124px;
    display: grid; align-items: center; background: radial-gradient(130% 150% at 100% 100%, var(--deep), var(--deeper));
  }
  .words { position: relative; display: grid; gap: 6px; justify-items: start; padding-right: 112px; min-width: 0; overflow-wrap: anywhere; }
  .words :global(p) { color: rgb(255 255 255 / 0.86); font-size: 0.9375rem; }
  /* A point near the lower right corner; everything in the scene is placed around it. */
  .sky { position: absolute; right: 58px; bottom: 46px; width: 0; height: 0; }
  .arc, .pulse { position: absolute; border-radius: 50%; translate: -50% -50%; }
  .arc { width: calc(var(--n) * 76px + 12px); aspect-ratio: 1; border: 1.5px solid rgb(255 255 255 / calc(0.32 - var(--n) * 0.05)); }
  .pulse { width: 392px; height: 392px; border: 2px solid var(--dot); opacity: 0; animation: spread 4.8s ease-out infinite; }
  .late { animation-delay: 2.4s; }
  @keyframes spread { from { transform: scale(0.14); opacity: 0.8; } 75%, to { transform: scale(1); opacity: 0; } }
  .quiet { filter: saturate(0.45); }
</style>
