<script lang="ts">
  import { api } from "./api";
  import { baseName, hop } from "./state.svelte";

  let writing = $state(false);
  let text = $state("");
  const touch = matchMedia("(pointer: coarse)").matches;

  async function pick(folder: boolean) {
    hop.addPaths(await api.pick(folder));
  }
  function addText() {
    if (text.trim()) hop.tray.push({ kind: "text", text });
    text = "";
    writing = false;
  }
  function paste(e: ClipboardEvent) {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    const got = e.clipboardData?.getData("text");
    if (got) hop.tray.push({ kind: "text", text: got });
  }
</script>

<svelte:window onpaste={paste} />

<section aria-label="What to send">
  <h2>What to send</h2>
  {#if hop.tray.length}
    <ul>
      {#each hop.tray as item, i (item)}
        <li>
          <span class="name">{item.kind === "path" ? baseName(item.path) : item.text}</span>
          <button class="plain small" onclick={() => hop.tray.splice(i, 1)}
            aria-label="Remove {item.kind === 'path' ? baseName(item.path) : 'text'}">Remove</button>
        </li>
      {/each}
    </ul>
  {:else if !writing}
    <div class="drop">
      {#if touch}
        <p>Choose something to send</p>
      {:else}
        <p>Drop files or folders here</p>
        <p class="soft small">You can also paste text or a link.</p>
      {/if}
    </div>
  {/if}

  {#if writing}
    <!-- svelte-ignore a11y_autofocus -->
    <textarea bind:value={text} rows="4" autofocus aria-label="Text to send" placeholder="A message, link or password"></textarea>
    <div class="row">
      <button class="go" onclick={addText} disabled={!text.trim()}>Add text</button>
      <button class="plain" onclick={() => (writing = false)}>Cancel</button>
    </div>
  {:else}
    <div class="row">
      <button onclick={() => pick(false)}>Add files</button>
      <button onclick={() => pick(true)}>Add folder</button>
      <button onclick={() => (writing = true)}>Write text</button>
    </div>
  {/if}
</section>

<style>
  section { display: flex; flex-direction: column; gap: 12px; }
  .drop {
    flex: 1; min-height: 168px; border-radius: var(--round); border: 1.5px dashed var(--line);
    display: grid; place-content: center; text-align: center; gap: 2px; padding: 20px;
  }
  ul { list-style: none; margin: 0; padding: 0; max-height: 280px; overflow-y: auto; flex: 1; }
  li {
    display: flex; align-items: center; gap: 8px; padding: 2px 0 2px 2px;
    border-bottom: 1px solid var(--line);
  }
  @media (pointer: coarse) { .drop { min-height: 96px; } }
  .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
