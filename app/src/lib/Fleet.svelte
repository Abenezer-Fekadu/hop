<script lang="ts">
  import { flip } from "svelte/animate";
  import Controls from "./Controls.svelte";
  import DeviceIcon from "./DeviceIcon.svelte";
  import { bytes } from "./format";
  import { move } from "./motion";
  import type { Transfer } from "./state.svelte";
  import { headline, onHold, pace, saved, share } from "./transfers";

  let { list }: { list: Transfer[] } = $props();
  const percent = (t: Transfer) => Math.floor(share(t) * 100);
  const speed = $derived(list.reduce((n, t) => n + (t.phase === "active" && !onHold(t) ? t.speed : 0), 0));
  const title = $derived(list.every((t) => t.sending) ? `Sending to ${list.length} devices` : `${list.length} transfers`);
</script>

<article>
  <div class="head"><strong>{title}</strong><span>{speed ? `${bytes(speed)}/s in all` : ""}</span></div>
  <ul>
    {#each list as t (t.id)}
      <li animate:flip={move()}>
        <span class={["ring", { wait: t.phase !== "active" || onHold(t) }]} role="progressbar" aria-label={headline(t)} aria-valuemin="0" aria-valuemax="100" aria-valuenow={percent(t)}>
          <svg viewBox="0 0 64 64" aria-hidden="true">
            <circle cx="32" cy="32" r="28" class="track" />
            <circle cx="32" cy="32" r="28" class="fill" pathLength="100" stroke-dasharray="{share(t) * 100} 200" />
          </svg>
          <DeviceIcon platform={t.peer?.platform ?? ""} size={26} />
        </span>
        <span class="what"><h2>{headline(t)}</h2><span>{t.phase === "waiting" ? "" : `${percent(t)}%, `}{pace(t)}{saved(t) && `, ${saved(t)}`}</span></span>
        <Controls {t} />
      </li>
    {/each}
  </ul>
</article>

<style>
  article { color: #fff; border-radius: 28px; padding: 18px 14px 12px 20px; background: radial-gradient(120% 130% at 50% 0%, var(--deep), var(--deeper)); }
  .head { display: flex; justify-content: space-between; gap: 12px; flex-wrap: wrap; padding-right: 8px; font-variant-numeric: tabular-nums; }
  strong { font-size: 1.125rem; font-weight: 600; }
  ul { list-style: none; margin: 8px 0 0; padding: 0; }
  li { display: flex; align-items: center; gap: 14px; padding: 8px 0; }
  .ring { position: relative; width: 60px; height: 60px; flex: none; display: grid; place-items: center; }
  .ring > svg:first-child { position: absolute; inset: 0; transform: rotate(-90deg); }
  circle { fill: none; stroke-width: 5; }
  .track { stroke: rgb(255 255 255 / 0.2); }
  .fill { stroke: var(--dot); stroke-linecap: round; transition: stroke-dasharray 0.2s linear; }
  .wait .fill { opacity: 0.5; }
  .what { flex: 1; min-width: 0; font-size: 0.9375rem; font-variant-numeric: tabular-nums; }
  h2 { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
