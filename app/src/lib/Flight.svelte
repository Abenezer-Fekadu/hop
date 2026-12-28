<script lang="ts">
  import { prefersReducedMotion, Tween } from "svelte/motion";
  import { api } from "./api";
  import Controls from "./Controls.svelte";
  import DeviceIcon from "./DeviceIcon.svelte";
  import { bytes } from "./format";
  import Icon from "./Icon.svelte";
  import { icons } from "./icons";
  import { summaryIcon } from "./kinds";
  import { hop, type Transfer } from "./state.svelte";
  import { headline, onHold, pace, saved, share } from "./transfers";

  let { t }: { t: Transfer } = $props();
  const at = Tween.of(() => share(t), { duration: () => (prefersReducedMotion.current ? 0 : 220) });
  const moving = $derived(t.phase === "active" && !onHold(t));
  const from = $derived(t.sending ? hop.platform : (t.peer?.platform ?? ""));
  const to = $derived(t.sending ? (t.peer?.platform ?? "") : hop.platform);
  const arc = "M44 118C90 14 270 14 316 118";
  // The same curve as a formula, for whatever rides on it.
  const point = (u: number) => {
    const v = 1 - u;
    return {
      x: v ** 3 * 44 + 3 * v * v * u * 90 + 3 * v * u * u * 270 + u ** 3 * 316,
      y: v ** 3 * 118 + 3 * v * v * u * 14 + 3 * v * u * u * 14 + u ** 3 * 118,
    };
  };
  // It leaves from the rim of one circle and lands on the rim of the other.
  const ride = $derived(0.13 + 0.74 * at.current);
  // The curve isn't drawn at an even pace, so the line asks for its length up to here.
  let line = $state<SVGPathElement>();
  const drawn = $derived.by(() => {
    if (!line) return 0;
    let length = 0;
    let last = point(0);
    for (let i = 1; i <= 24; i++) {
      const next = point((ride * i) / 24);
      length += Math.hypot(next.x - last.x, next.y - last.y);
      last = next;
    }
    return Math.min(1, length / line.getTotalLength());
  });
  const load = $derived(point(ride));
</script>

<article class={{ resting: !moving }}>
  <div class="head">
    <h2 aria-live="polite">{headline(t)}</h2>
    <Controls {t} />
  </div>
  <div class="scene" role="progressbar" aria-label={headline(t)} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(share(t) * 100)}>
    <svg viewBox="0 0 360 150" aria-hidden="true">
      <path d={arc} class="track" />
      {#if moving}<path d={arc} class="stream" pathLength="100" />{/if}
      <path d={arc} class="fill" bind:this={line} pathLength="1" stroke-dasharray="{t.phase === "waiting" ? 0 : drawn} 2" />
      <circle cx="44" cy="118" r="28" class="end" /><circle cx="316" cy="118" r="28" class="end" />
      <g transform="translate({load.x} {load.y})" opacity={t.phase === "waiting" ? 0 : 1}>
        <g class="load"><circle r="21" class="halo" /><circle r="17" class="chip" />
          <path d={icons[summaryIcon(t.summary)]} transform="translate(-9.6 -9.6) scale(0.8)" class="kind" /></g>
      </g>
    </svg>
    <span class="device left"><DeviceIcon platform={from} size={30} /></span>
    <span class="device right"><DeviceIcon platform={to} size={30} /></span>
    <p class="percent">
      {#if t.phase === "waiting"}<span class="dots"><i></i><i></i><i></i></span>{:else}{Math.floor(at.current * 100)}<small>%</small>{/if}
    </p>
  </div>
  <div class="foot">
    <span>{t.total ? `${bytes(t.moved)} of ${bytes(t.total)}` : ""}</span><span>{pace(t)}</span>
  </div>
  {#if saved(t)}
    <div class="saved">
      <span><Icon name="check" size={18} />{saved(t)}</span>
      <button onclick={() => hop.try(() => api.reveal([...t.ready].at(-1)!))}>{hop.platform === "android" ? "Open latest" : "Show in folder"}</button>
    </div>
  {/if}
  {#if t.path?.kind === "relay" && moving}
    <p class="relay"><Icon name="link" size={18} />Going through a relay, still encrypted. The same Wi-Fi would be faster.</p>
  {/if}
</article>

<style>
  article {
    color: #fff; border-radius: 28px; padding: 14px 14px 18px 22px; overflow: hidden; display: grid; gap: 4px;
    grid-template-columns: minmax(0, 1fr); background: radial-gradient(120% 130% at 50% 0%, var(--deep), var(--deeper));
  }
  .saved { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding-right: 8px; }
  .saved span { display: flex; align-items: center; gap: 6px; font-variant-numeric: tabular-nums; }
  .saved button { background: rgb(255 255 255 / 0.11); color: #fff; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 44px; }
  h2 { font-size: 1.125rem; overflow-wrap: anywhere; min-width: 0; }
  .scene { position: relative; width: 100%; max-width: 440px; margin: 0 auto; padding-right: 8px; box-sizing: content-box; max-width: min(440px, calc(100% - 8px)); }
  svg { width: 100%; display: block; overflow: visible; }
  path { fill: none; stroke-linecap: round; }
  .track { stroke: rgb(255 255 255 / 0.2); stroke-width: 3; }
  .fill { stroke: #fff; stroke-width: 3.5; }
  .stream { stroke: rgb(255 255 255 / 0.65); stroke-width: 3; stroke-dasharray: 0.1 7.9; animation: flow 0.7s linear infinite; }
  @keyframes flow { to { stroke-dashoffset: -8; } }
  .end { fill: var(--deeper); stroke: rgb(255 255 255 / 0.35); stroke-width: 1.5; }
  .chip { fill: var(--dot); }
  .halo { fill: var(--dot); opacity: 0.3; transform-origin: center; transform-box: fill-box; animation: glow 1.5s ease-in-out infinite; }
  @keyframes glow { 50% { transform: scale(1.35); opacity: 0.1; } }
  .kind { stroke: #2a1d00; stroke-width: 2; stroke-linejoin: round; }
  .load { transition: opacity 0.2s; }
  .resting .halo { animation: none; opacity: 0; }
  .resting .load { opacity: 0.75; }
  .device { position: absolute; top: 78.7%; transform: translate(-50%, -50%); }
  .device :global(svg) { width: 30px; }
  .left { left: calc((100% - 8px) * 0.1222); }
  .right { left: calc((100% - 8px) * 0.8778); }
  .percent {
    position: absolute; inset: auto 8px 2% 0; text-align: center; font-size: clamp(2.5rem, 12vw, 3.25rem); line-height: 1.1;
    font-weight: 650; letter-spacing: -0.04em; font-variant-numeric: tabular-nums;
  }
  small { font-size: 0.5em; margin-left: 2px; letter-spacing: 0; }
  .foot { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 2px 16px; padding: 8px 8px 0 0; font-variant-numeric: tabular-nums; }
  .relay { display: flex; gap: 8px; align-items: center; font-size: 0.875rem; padding: 6px 8px 0 0; }
  .dots { display: inline-flex; gap: 8px; }
  .dots i { width: 9px; height: 9px; border-radius: 50%; background: #fff; animation: hop 1.1s ease-in-out infinite; }
  .dots i:nth-child(2) { animation-delay: 0.14s; }
  .dots i:nth-child(3) { animation-delay: 0.28s; }
  @keyframes hop { 0%, 60%, to { transform: none; } 30% { transform: translateY(-10px); } }
</style>
