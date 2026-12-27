<script lang="ts">
  import Sheet from "./Sheet.svelte";
  import { hop } from "./state.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let text = $state("");

  function add() {
    hop.add([{ kind: "text", text }]);
    onclose();
  }
</script>

<Sheet title="Write text" {onclose}>
  <div class="stack">
    <!-- svelte-ignore a11y_autofocus -->
    <textarea bind:value={text} rows="5" autofocus aria-label="Text to send" placeholder="A message, link or password"></textarea>
    <button class="go" onclick={add} disabled={!text.trim()}>{hop.aim ? `Send to ${hop.aim.name}` : "Add text"}</button>
  </div>
</Sheet>
