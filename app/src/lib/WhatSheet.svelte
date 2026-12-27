<script lang="ts">
  import Sheet from "./Sheet.svelte";
  import { hop } from "./state.svelte";
  import TypeTiles from "./TypeTiles.svelte";
  let { onclose }: { onclose: () => void } = $props();
</script>

<Sheet title="Send to {hop.aim?.name}" {onclose}>
  <div class="stack">
    <TypeTiles />
    <p class="soft small">It is sent as soon as you have chosen.</p>
  </div>
</Sheet>
