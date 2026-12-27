<script lang="ts">
  import { api } from "./api";
  import DeviceIcon from "./DeviceIcon.svelte";
  import { bytes } from "./format";
  import Icon from "./Icon.svelte";
  import { baseName, describe, isLink, summaryIcon } from "./kinds";
  import { hop, type Transfer } from "./state.svelte";

  let { t }: { t: Transfer } = $props();
  let copied = $state(false);
  const paused = $derived(t.here || t.there);
  // With several at once, a thin bar each keeps them all in view.
  const compact = $derived(hop.running > 1);

  const running = $derived(t.phase !== "done" && t.phase !== "failed");
  const done = $derived(t.phase === "done" ? 1 : t.total ? t.moved / t.total : 0);
  // The dot follows the same curve as the drawn arc.
  const dot = $derived.by(() => {
    const u = 1 - done;
    return {
      x: 3 * u * u * done * 60 + 3 * u * done * done * 260 + done ** 3 * 320,
      y: u ** 3 * 62 + 3 * u * u * done * 0 + 3 * u * done * done * 0 + done ** 3 * 62,
    };
  });
  const left = $derived(t.speed > 0 ? Math.ceil((t.total - t.moved) / t.speed) : 0);
  const from = $derived(t.sending ? hop.platform : (t.peer?.platform ?? ""));
  const to = $derived(t.sending ? (t.peer?.platform ?? "") : hop.platform);
  const title = $derived.by(() => {
    const who = t.peer?.name ?? "the other device";
    if (t.phase === "failed") return t.failure!.message;
    if (t.phase === "waiting") return `Waiting for ${who}`;
    if (t.phase === "reconnecting") return `Reconnecting to ${who}`;
    if (paused && t.phase === "active") return `Paused, ${t.sending ? "sending to" : "receiving from"} ${who}`;
    if (t.phase === "done") return t.sending ? `Sent to ${who}` : `Received from ${who}`;
    return t.sending ? `Sending to ${who}` : `Receiving from ${who}`;
  });

  async function copy(text: string) {
    await navigator.clipboard.writeText(text);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }
  const time = (s: number) => (s < 60 ? `${s} s left` : `${Math.ceil(s / 60)} min left`);
</script>

<article class={{ failed: t.phase === "failed" }}>
  <div class="head">
    <h2 aria-live="polite">{title}</h2>
    <div class="buttons">
      {#if running}
        {#if t.phase !== "waiting" && t.total}
          <button class="icon" onclick={() => api.pause(t.id, !t.here)} aria-label={t.here ? "Continue" : "Pause"}>
            <Icon name={t.here ? "play" : "pause"} size={20} />
          </button>
        {/if}
        <button class="icon" onclick={() => api.cancel(t.id)} aria-label="Cancel"><Icon name="close" size={20} /></button>
      {:else}
        <button class="plain icon" onclick={() => hop.clear(t.id)} aria-label="Clear"><Icon name="close" size={20} /></button>
      {/if}
    </div>
  </div>

  {#if t.phase === "failed"}
    <p class="soft">{t.failure!.hint} <span class="small">{t.failure!.code}</span></p>
    {#if t.again}<div class="row"><button class="go" onclick={() => hop.again(t)}>Send again</button></div>{/if}
  {:else}
    {#if running && compact}
      <div class="bar" role="progressbar" aria-label={title} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(done * 100)}>
        <span style:transform="scaleX({done})"></span>
      </div>
    {:else if running}
      <div class="hop" role="progressbar" aria-label={title} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(done * 100)}>
        <DeviceIcon platform={from} size={36} />
        <svg viewBox="-8 0 336 70" aria-hidden="true">
          <path d="M0 62C60 0 260 0 320 62" pathLength="1" class="track" />
          <path d="M0 62C60 0 260 0 320 62" pathLength="1" class="fill" stroke-dasharray="{done} 2" />
          <circle cx={dot.x} cy={dot.y} r="7" class={{ idle: t.phase !== "active" || paused }} />
        </svg>
        <DeviceIcon platform={to} size={36} />
      </div>
    {/if}
    <p class="soft numbers">
      {#if t.phase === "active" && t.there && !t.here}
        {Math.floor(done * 100)}% done. The other device put this on hold.
      {:else if t.phase === "active" && t.here}
        {Math.floor(done * 100)}% of {bytes(t.total)} done. Nothing is lost while it waits.
      {:else if t.phase === "active" && t.total}
        {Math.floor(done * 100)}% of {bytes(t.total)}, {bytes(t.speed)}/s{left ? `, ${time(left)}` : ""}
        {#if t.path?.kind === "relay"}<br />Going through a relay, still encrypted. The same Wi-Fi would be faster.{/if}
      {:else if t.phase === "done"}
        <span class="result"><Icon name={summaryIcon(t.summary)} size={20} />{describe(t.summary)}</span>
      {:else if t.phase === "reconnecting"}
        It continues where it stopped.
      {:else if t.phase === "waiting"}
        They need to accept on their device.
      {/if}
    </p>
    {#each t.texts as text}
      <div class="text"><p class={["select", { link: isLink(text) }]}>{text}</p><button onclick={() => copy(text)}>{copied ? "Copied" : "Copy"}</button></div>
    {/each}
    {#if t.paths[0]}
      <div class="row">
        <button onclick={() => hop.try(() => api.reveal(t.paths[0]!))}>{hop.openLabel(t.paths[0]!)}</button>
        <span class="soft small">{t.paths.slice(0, 3).map(baseName).join(", ")}{t.paths.length > 3 ? ` and ${t.paths.length - 3} more` : ""}</span>
      </div>
    {/if}
  {/if}
</article>

<style>
  article {
    background: var(--card); border: 1px solid var(--line); border-radius: var(--round);
    padding: 12px 20px 18px; display: grid; gap: 8px; grid-template-columns: minmax(0, 1fr);
  }
  .failed { border-color: var(--bad); }
  .failed h2 { color: var(--bad); }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .buttons { display: flex; gap: 8px; margin-right: -8px; }
  .head h2 { min-width: 0; overflow-wrap: anywhere; }
  .bar { height: 8px; border-radius: 4px; background: var(--line); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--go); transform-origin: left; transition: transform 0.12s linear; }
  .result { display: inline-flex; align-items: center; gap: 8px; }
  .link { color: var(--go); }
  .hop { display: flex; align-items: end; gap: 8px; max-width: 460px; width: 100%; margin: 0 auto; }
  .hop svg:not(:first-child):not(:last-child) { flex: 1; min-width: 0; overflow: visible; }
  path { fill: none; stroke-width: 3; stroke-linecap: round; }
  .track { stroke: var(--line); }
  .fill { stroke: var(--go); }
  circle { fill: var(--dot); }
  .idle { animation: wait 1.6s ease-in-out infinite; }
  @keyframes wait { 50% { opacity: 0.35; } }
  .numbers { font-variant-numeric: tabular-nums; }
  .text { display: flex; gap: 12px; align-items: start; background: var(--tint); border-radius: 12px; padding: 12px; }
  .text p { flex: 1; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 200px; overflow-y: auto; }
</style>
