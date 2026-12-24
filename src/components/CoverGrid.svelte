<script lang="ts">
  import { library } from "../lib/stores/library.svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import CoverCard from "./CoverCard.svelte";
</script>

<div class="grid" data-testid="cover-grid" style:--tile="{settings.tileSize}px">
  {#each library.shown as work (work.id)}
    <CoverCard {work} onopen={() => library.open(work.id)} />
  {/each}
</div>

<style>
  .grid {
    display: grid;
    /* --tile: the filter bar's tile size slider (minimum card width). */
    grid-template-columns: repeat(auto-fill, minmax(var(--tile, 240px), 1fr));
    gap: 28px 22px;
  }
</style>
