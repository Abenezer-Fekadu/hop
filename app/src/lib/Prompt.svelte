<script lang="ts">
  import Icon from "./Icon.svelte";
  import { describe, summaryIcon } from "./kinds";
  import { hop, type Question } from "./state.svelte";
  import Sheet from "./Sheet.svelte";
  import { api } from "./api";

  let { q }: { q: Question } = $props();
  let trust = $state(false);
  const passive = $derived(q.kind === "verify" && !q.sending);

  async function stop() {
    hop.questions = hop.questions.filter((x) => x !== q);
    await api.cancel(q.id);
  }
</script>

<Sheet title={q.kind === "offer" ? `${q.peer.name} wants to send you something` : q.sending ? "Is this the right device?" : `${q.peer.name} is connecting`}>
  <div class="stack">
    {#if q.kind === "offer"}
      <div class="what">
        <span class="picture"><Icon name={summaryIcon(q.summary)} size={28} /></span>
        <div><strong>{describe(q.summary)}</strong>{#if q.summary.names.length}<p class="soft small names">{q.summary.names.join(", ")}</p>{/if}</div>
      </div>
    {/if}
    {#if q.kind === "verify" || !q.peer.trusted}
      <p class="code" aria-label="Number {q.code}">{q.code}</p>
      <p>
        {#if q.kind === "offer"}Accept only if {q.peer.name} shows this number, or if you showed them your Hop code.
        {:else if q.sending}{q.peer.name} should show this same number. Nothing is sent until you confirm.
        {:else}Check that the sender sees this number. They continue from their device.{/if}
      </p>
      {#if !passive && !q.peer.trusted}
        <label class="row"><input type="checkbox" bind:checked={trust} /> Trust this device from now on</label>
      {/if}
    {/if}
    <div class="row">
      {#if passive}
        <button onclick={stop}>Refuse</button>
      {:else}
        <button class="go" onclick={() => hop.answer(q, trust ? "accept_and_trust" : "accept")}>{q.kind === "offer" ? "Accept" : "Numbers match, send"}</button>
        <button onclick={() => hop.answer(q, "decline")}>{q.kind === "offer" ? "Decline" : "They don't match"}</button>
      {/if}
    </div>
  </div>
</Sheet>

<style>
  .code {
    font-size: clamp(2.5rem, 12vw, 3.5rem); font-weight: 600; letter-spacing: 0.02em; line-height: 1.2;
    font-variant-numeric: tabular-nums; text-align: center; background: var(--tint); border-radius: var(--round); padding: 16px 0;
  }
  .what { display: flex; gap: 14px; align-items: center; }
  .what > div { min-width: 0; }
  .picture { width: 56px; height: 56px; border-radius: 16px; background: var(--tint); color: var(--go); display: grid; place-items: center; flex: none; }
  .names { overflow-wrap: anywhere; }
</style>
